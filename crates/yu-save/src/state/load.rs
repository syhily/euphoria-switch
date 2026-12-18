use super::*;
impl SaveState {
    pub fn load_mem_pack(&mut self, file: &str) -> Result<(), Diag> {
        self.load_calls += 1;
        let path = self.confined_path(file)?;
        let bytes = self.read_save_file(file, &path)?;
        let save = yu_format::yssd::YssdSave::parse(&bytes, file.as_bytes())
            .map_err(|d| error::recoverable(code::CONTAINER, format!("LOAD[FILE={file}] {d}")))?;
        let Some(entry) = save.entry(1024) else {
            return Err(error::recoverable(
                code::FILE_MISSING,
                format!("LOAD[FILE={file} DNO=1024] not in the container"),
            ));
        };
        if entry.btype != 0 || entry.strict != 1 || entry.var_id != 0 {
            return Err(error::recoverable(
                code::CONTAINER,
                format!(
                    "LOAD[FILE={file} DNO=1024] block header is not 0/1/0: btype={} strict={} var={}",
                    entry.btype, entry.strict, entry.var_id
                ),
            ));
        }
        let payload = entry.compressed.as_slice();
        let mut off = 0usize;
        let mut packed_total = 0u64;
        let mut unpacked_total = 0u64;
        let mut slots = BTreeMap::new();
        for slot in 0..500u32 {
            let Some(head) = payload.get(off..off + 8) else {
                return Err(error::recoverable(
                    code::CONTAINER,
                    format!(
                        "LOAD[FILE={file} DNO=1024] slot {slot} header out of bounds (off={off})"
                    ),
                ));
            };
            let raw_len = u32::from_le_bytes([head[0], head[1], head[2], head[3]]);
            let comp_len = u32::from_le_bytes([head[4], head[5], head[6], head[7]]);
            off += 8;
            packed_total += 8 + u64::from(comp_len);
            unpacked_total += 8 + u64::from(raw_len);
            if raw_len == 0 {
                if comp_len != 0 {
                    return Err(error::recoverable(
                        code::CONTAINER,
                        format!("LOAD[FILE={file} DNO=1024] slot {slot} raw_len=0 but comp_len={comp_len}"),
                    ));
                }
                continue;
            }
            if raw_len > MAX_MEM_SLOT_BYTES {
                return Err(error::recoverable(
                    code::CONTAINER,
                    format!(
                        "LOAD[FILE={file} DNO=1024] slot {slot} raw_len={raw_len} exceeds the cap \
                         {MAX_MEM_SLOT_BYTES}"
                    ),
                ));
            }
            let comp_len = usize::try_from(comp_len).map_err(|_| {
                error::recoverable(
                    code::CONTAINER,
                    format!(
                        "LOAD[FILE={file} DNO=1024] slot {slot} compressed length exceeds usize"
                    ),
                )
            })?;
            let Some(comp) = payload.get(off..off + comp_len) else {
                return Err(error::recoverable(
                    code::CONTAINER,
                    format!(
                        "LOAD[FILE={file} DNO=1024] slot {slot} compressed data out of bounds (off={off}, len={comp_len})"
                    ),
                ));
            };
            off += comp_len;
            let raw = yu_format::yssd::zlib_decompress(comp, raw_len, file.as_bytes(), 1024)
                .map_err(|d| {
                    error::recoverable(
                        code::CONTAINER,
                        format!("LOAD[FILE={file} DNO=1024] slot {slot}: {d}"),
                    )
                })?;
            slots.insert(slot, raw);
        }
        if off != payload.len() || packed_total != payload.len() as u64 {
            return Err(error::recoverable(
                code::CONTAINER,
                format!(
                    "LOAD[FILE={file} DNO=1024] slot region length mismatch: consumed {off}/{}",
                    payload.len()
                ),
            ));
        }
        if u64::from(entry.ulen) != unpacked_total {
            return Err(error::recoverable(
                code::CONTAINER,
                format!(
                    "LOAD[FILE={file} DNO=1024] block header ulen={} disagrees with the slot-header total {unpacked_total}",
                    entry.ulen
                ),
            ));
        }

        self.mem_slots.retain(|slot, _| *slot >= 500);
        self.mem_slots.extend(slots);
        Ok(())
    }

    pub(crate) fn existing_blocks(
        &self,
        path: &Path,
    ) -> Result<
        (
            Option<yu_format::yssd::YssdLayout>,
            BTreeMap<u32, PreservedBlock>,
        ),
        Diag,
    > {
        let bytes = match self.fs.read(path) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return Ok((None, BTreeMap::new()))
            }
            Err(e) => {
                return Err(error::recoverable(
                    code::FILE_READ,
                    format!(
                        "SAVE[FILE] failed to read the existing container; refusing to overwrite (target {}): {e}",
                        path.display()
                    ),
                ));
            }
        };
        let save = yu_format::yssd::YssdSave::parse(&bytes, b"existing").map_err(|d| {
            error::recoverable(
                code::CONTAINER,
                format!(
                    "SAVE[FILE] existing container parse failed; refusing to overwrite (target {}): {d}",
                    path.display()
                ),
            )
        })?;
        let blocks = save
            .entries
            .iter()
            .map(|entry| {
                let block = match &entry.raw {
                    Some(raw) => PreservedBlock::Legacy {
                        btype: entry.btype,
                        strict: entry.strict,
                        var_id: entry.var_id,
                        raw: raw.clone(),
                    },
                    None => {
                        let mut body = Vec::with_capacity(12 + entry.compressed.len());
                        body.push(entry.btype);
                        body.push(entry.strict);
                        body.extend_from_slice(&entry.var_id.to_le_bytes());
                        body.extend_from_slice(
                            &u32::try_from(entry.compressed.len())
                                .unwrap_or(u32::MAX)
                                .to_le_bytes(),
                        );
                        body.extend_from_slice(&entry.ulen.to_le_bytes());
                        body.extend_from_slice(&entry.compressed);
                        PreservedBlock::Modern(body)
                    }
                };
                (entry.dno, block)
            })
            .collect();
        Ok((Some(save.layout), blocks))
    }

    pub fn load_block(&mut self, file: &str, dno: u32) -> Result<LoadedBlock, Diag> {
        self.load_calls += 1;
        let path = self.confined_path(file)?;
        let bytes = self.read_save_file(file, &path)?;
        self.decode_block(&bytes, file.as_bytes(), &format!("LOAD[FILE={file}"), dno)
    }

    pub fn load_block_mem(&mut self, slot: u32, dno: u32) -> Result<LoadedBlock, Diag> {
        self.load_calls += 1;
        let bytes = self.mem_slots.get(&slot).ok_or_else(|| {
            error::recoverable(
                code::MEM_MISSING,
                format!("LOAD[MEM={slot}] memory slot does not exist (SAVE[MEM={slot}] first)"),
            )
        })?;
        let origin = format!("mem[{slot}]");
        self.decode_block(bytes, origin.as_bytes(), &format!("LOAD[MEM={slot}"), dno)
    }

    pub(crate) fn read_save_file(&self, file: &str, path: &Path) -> Result<Vec<u8>, Diag> {
        match self.fs.read(path) {
            Ok(bytes) => Ok(bytes),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Err(error::recoverable(
                code::FILE_MISSING,
                format!("LOAD target does not exist: {file}"),
            )),
            Err(e) => Err(error::recoverable(
                code::FILE_READ,
                format!("LOAD read failed: {file}: {e}"),
            )),
        }
    }

    pub(crate) fn decode_block(
        &self,
        bytes: &[u8],
        origin: &[u8],
        source: &str,
        dno: u32,
    ) -> Result<LoadedBlock, Diag> {
        let save = yu_format::yssd::YssdSave::parse(bytes, origin)
            .map_err(|d| error::recoverable(code::CONTAINER, format!("{source}] {d}")))?;
        let Some(entry) = save.entry(dno) else {
            return Err(error::recoverable(
                code::FILE_MISSING,
                format!(
                    "{source}] DNO={dno} not in the container ({} blocks)",
                    save.entries.len()
                ),
            ));
        };
        match entry.btype {
            0 => {
                let raw = entry
                    .decompress(origin)
                    .map_err(|d| error::recoverable(code::CONTAINER, format!("{d}")))?;
                let value = yu_format::yssd::YssdValue::parse(&raw, origin, dno)
                    .map_err(|d| error::recoverable(code::CONTAINER, format!("{d}")))?;
                Ok(LoadedBlock {
                    vars: vec![LoadedVar {
                        var: None,
                        snap: payload_to_snapshot(&value, origin, dno)?,
                    }],
                })
            }
            2 => {
                let subs = yu_format::yssd::parse_multi_payload(&entry.compressed, origin, dno)
                    .map_err(|d| error::recoverable(code::CONTAINER, format!("{d}")))?;
                let mut vars = Vec::with_capacity(subs.len());
                for sub in &subs {
                    let sraw = sub
                        .decompress(origin, dno)
                        .map_err(|d| error::recoverable(code::CONTAINER, format!("{d}")))?;
                    let value = yu_format::yssd::YssdValue::parse(&sraw, origin, dno)
                        .map_err(|d| error::recoverable(code::CONTAINER, format!("{d}")))?;
                    vars.push(LoadedVar {
                        var: Some(VarRef::new(space_for(value.ty), sub.var_id)),
                        snap: payload_to_snapshot(&value, origin, dno)?,
                    });
                }
                Ok(LoadedBlock { vars })
            }
            1 => Err(error::recoverable(
                code::COMMAND_UNIMPLEMENTED,
                format!("{source} DNO={dno}] config block (btype 1) is not interpreted (DIV-RT-012/B13)"),
            )),
            other => Err(error::recoverable(
                code::CONTAINER,
                format!("{source} DNO={dno}] unknown block type {other}"),
            )),
        }
    }

    pub fn load_image(
        &mut self,
        file: &str,
        dno: u32,
    ) -> Result<yu_vm::event::CapturedImage, Diag> {
        self.load_calls += 1;
        let path = self.confined_path(file)?;
        let bytes = self.read_save_file(file, &path)?;
        self.decode_image(&bytes, file.as_bytes(), &format!("LOAD[FILE={file}"), dno)
    }

    pub fn load_image_mem(
        &mut self,
        slot: u32,
        dno: u32,
    ) -> Result<yu_vm::event::CapturedImage, Diag> {
        self.load_calls += 1;
        let bytes = self.mem_slots.get(&slot).ok_or_else(|| {
            error::recoverable(
                code::MEM_MISSING,
                format!("LOAD[MEM={slot}] memory slot does not exist (SAVE[MEM={slot}] first)"),
            )
        })?;
        let origin = format!("mem[{slot}]");
        self.decode_image(bytes, origin.as_bytes(), &format!("LOAD[MEM={slot}"), dno)
    }

    pub(crate) fn decode_image(
        &self,
        bytes: &[u8],
        origin: &[u8],
        source: &str,
        dno: u32,
    ) -> Result<yu_vm::event::CapturedImage, Diag> {
        let save = yu_format::yssd::YssdSave::parse(bytes, origin)
            .map_err(|d| error::recoverable(code::CONTAINER, format!("{source}] {d}")))?;
        let Some(entry) = save.entry(dno) else {
            return Err(error::recoverable(
                code::FILE_MISSING,
                format!("{source}] DNO={dno} not in the container"),
            ));
        };
        if entry.btype != 1 {
            return Err(error::recoverable(
                code::CONTAINER,
                format!(
                    "{source} DNO={dno}] is not an image block (btype={})",
                    entry.btype
                ),
            ));
        }
        let raw = entry
            .decompress(origin)
            .map_err(|d| error::recoverable(code::CONTAINER, format!("{d}")))?;
        crate::image_block::decode(&raw).map_err(|detail| {
            error::recoverable(
                code::IMAGE_SHAPE,
                format!("{source} DNO={dno}] image block parse failed: {detail}"),
            )
        })
    }
}
