use super::*;

impl SaveState {
    #[must_use]
    pub fn container_version(&self) -> Option<u32> {
        self.container_version.or(self.learned_version)
    }

    #[must_use]
    pub fn container_layout(&self) -> yu_format::yssd::YssdLayout {
        self.container_layout
            .or(self.learned_layout)
            .unwrap_or(yu_format::yssd::YssdLayout::Modern)
    }

    #[must_use]
    pub fn dno_limit(&self) -> u32 {
        match self.container_layout() {
            yu_format::yssd::YssdLayout::Modern => 1024,
            yu_format::yssd::YssdLayout::Legacy => u32::MAX,
        }
    }

    pub fn set_container_layout(&mut self, layout: yu_format::yssd::YssdLayout) {
        self.container_layout = Some(layout);
    }

    #[must_use]
    pub fn effective_image_layout(&self, version: u32) -> Option<crate::image_block::Layout> {
        self.image_layout_override
            .or(self.learned_image_layout)
            .or_else(|| crate::image_block::layout_for_container_version(version))
    }

    pub fn set_container_version(&mut self, version: u32) {
        self.container_version = Some(version);
    }

    #[must_use]
    pub fn block_codec(&self) -> Option<yu_format::yssd::BlockCodec> {
        self.block_codec
    }

    pub fn set_block_codec(&mut self, codec: yu_format::yssd::BlockCodec) {
        self.block_codec = Some(codec);
    }

    pub fn set_image_layout_override(&mut self, layout: Option<crate::image_block::Layout>) {
        self.image_layout_override = layout;
    }

    pub fn set_duplicate_dno_error(&mut self, reject: bool) {
        self.duplicate_dno_error = reject;
    }

    pub(super) fn is_player_save_name(file: &str) -> bool {
        let stem = file.strip_suffix(".sd").unwrap_or(file);
        stem.to_ascii_lowercase().starts_with("save")
    }

    pub(super) fn build_container(
        &mut self,
        target_layout: Option<yu_format::yssd::YssdLayout>,
        target_version: Option<u32>,
        source: &str,
        diags: &mut Vec<Diag>,
        preserved: BTreeMap<u32, PreservedBlock>,
        mem_pack_block: Option<Vec<u8>>,
    ) -> Result<Vec<u8>, Diag> {
        let codec = self.block_codec.unwrap_or_default();
        let version = match self
            .container_version
            .or(self.learned_version)
            .or(target_version)
        {
            Some(version) => version,
            None => {
                let version = codec.default_container_version();
                self.push_diag(error::verbose(
                    code::CONTAINER,
                    format!(
                        "{source}: no reference .sd and no official exe constant; container version falls back to \
                         the {} compression layer falls back to {version:#x}",
                        codec.as_str()
                    ),
                ));
                version
            }
        };
        let layout = self
            .container_layout
            .or(target_layout)
            .or(self.learned_layout)
            .unwrap_or(yu_format::yssd::YssdLayout::Modern);
        if layout == yu_format::yssd::YssdLayout::Legacy {
            return self.build_legacy_container(version, source, diags, preserved, mem_pack_block);
        }
        let mut writer = yu_format::yssd::YssdWriter::new(version);

        let save_profile = crate::profile::profile_for(version);

        let image_layout = self.effective_image_layout(version);
        let btype0_var_id = self
            .learned_btype0_var_id
            .or_else(|| save_profile.map(|p| p.btype0_var_id));

        for (dno, block) in preserved {
            match block {
                PreservedBlock::Modern(body) => writer.set_block(dno, body),
                PreservedBlock::Legacy { .. } => diags.push(error::verbose(
                    code::CONTAINER,
                    format!(
                        "{source} DNO={dno}: the existing file is a legacy record container but this write uses the modern block table; skipping the block"
                    ),
                )),
            }
        }
        for fact in self.reservations.values() {
            match fact.btype {
                0 => {
                    let Some(snap) = &fact.snap else { continue };
                    let payload = snapshot_payload(snap)?;

                    let var_id = match btype0_var_id {
                        Some(crate::profile::Btype0VarId::Zero) => 0,
                        _ => fact.var_id,
                    };
                    writer.set_block(
                        fact.dno,
                        yu_format::yssd::encode_block_body_with(
                            codec,
                            0,
                            1,
                            var_id,
                            &payload.to_bytes(),
                        ),
                    );
                }
                2 => {
                    let mut raws = Vec::with_capacity(fact.subs.len());
                    for (var_id, snap) in &fact.subs {
                        let payload = snapshot_payload(snap)?;
                        raws.push((*var_id, payload.to_bytes()));
                    }
                    let subs: Vec<yu_format::yssd::YssdSubBlockRaw<'_>> = raws
                        .iter()
                        .map(|(var_id, raw)| yu_format::yssd::YssdSubBlockRaw {
                            var_id: *var_id,
                            raw,
                        })
                        .collect();
                    writer.set_block(
                        fact.dno,
                        yu_format::yssd::encode_multi_body_with(codec, &subs),
                    );
                }
                1 => {
                    let Some(image) = &fact.image else { continue };
                    let Some(layout) = image_layout else {
                        diags.push(error::recoverable(
                            code::IMAGE_LAYOUT,
                            format!(
                                "{source} DNO={}: image block of container version {version:#x} \
                                 descriptor layout is not evidenced; skipping the thumbnail block (variable blocks still write)",
                                fact.dno
                            ),
                        ));
                        continue;
                    };
                    let raw = crate::image_block::encode(image, layout);

                    let body = if layout.is_v555() {
                        yu_format::yssd::encode_block_body_zlib9(1, 1, 0, &raw)
                    } else {
                        yu_format::yssd::encode_block_body_with(codec, 1, 1, 0, &raw)
                    };
                    writer.set_block(fact.dno, body);
                }
                other => {
                    return Err(error::recoverable(
                        code::INTERNAL,
                        format!("unknown reserved block type {other}"),
                    ));
                }
            }
        }
        if let Some(body) = mem_pack_block {
            writer.set_block(1024, body);
        }
        Ok(writer.build())
    }

    pub(super) fn build_legacy_container(
        &mut self,
        version: u32,
        source: &str,
        diags: &mut Vec<Diag>,
        preserved: BTreeMap<u32, PreservedBlock>,
        mem_pack_block: Option<Vec<u8>>,
    ) -> Result<Vec<u8>, Diag> {
        let mut writer = yu_format::yssd::YssdLegacyWriter::new(version);
        for (dno, block) in preserved {
            match block {
                PreservedBlock::Legacy {
                    btype,
                    strict,
                    var_id,
                    raw,
                } => writer.set_block(dno, btype, strict, var_id, raw),
                PreservedBlock::Modern(_) => diags.push(error::verbose(
                    code::CONTAINER,
                    format!(
                        "{source} DNO={dno}: the existing file is a modern block table but this write uses legacy records; skipping the block"
                    ),
                )),
            }
        }
        for fact in self.reservations.values() {
            match fact.btype {
                0 => {
                    let Some(snap) = &fact.snap else { continue };
                    let payload = snapshot_payload(snap)?;
                    writer.set_block(fact.dno, 0, 0, 0, payload.to_bytes());
                }
                1 => {
                    let Some(image) = &fact.image else { continue };
                    let Some(layout) = self.effective_image_layout(version) else {
                        diags.push(error::recoverable(
                            code::IMAGE_LAYOUT,
                            format!(
                                "{source} DNO={}: legacy container (0.263) container version {version:#x} \
                                 image block layout is not evidenced; skipping the thumbnail block (variable blocks still write)",
                                fact.dno
                            ),
                        ));
                        continue;
                    };

                    writer.set_block(fact.dno, 1, 0, 0, crate::image_block::encode(image, layout));
                }
                2 => diags.push(error::recoverable(
                    code::CONTAINER,
                    format!(
                        "{source} DNO={}: the legacy (0.263) multi-variable block (btype 2) layout is not evidenced;\
                         skipping the block",
                        fact.dno
                    ),
                )),
                other => {
                    return Err(error::recoverable(
                        code::INTERNAL,
                        format!("unknown reserved block type {other}"),
                    ));
                }
            }
        }
        if mem_pack_block.is_some() {
            diags.push(error::verbose(
                code::CONTAINER,
                format!(
                    "{source}: the legacy container (0.263) has no SAVE[MEM=99999] memory pack; ignoring the block"
                ),
            ));
        }
        Ok(writer.build())
    }
}
