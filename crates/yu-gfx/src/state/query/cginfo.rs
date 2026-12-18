use super::*;
impl GfxState {
    pub(crate) fn query_cginfo(
        &self,
        args: &[ArgValue],
        sampler: Option<&mut dyn TextureSampler>,
    ) -> Result<Value, Diag> {
        let resolved = self.params.resolve("CGINFO", args);

        let mut id: Option<&[u8]> = None;
        let mut idno: Option<i64> = None;

        let mut flags: u64 = 0;

        let mut set: Option<i64> = None;
        let mut set2: Option<i64> = None;
        for r in resolved {
            match r.name {
                Some("ID") => match r.value {
                    Value::Str(b) => id = Some(b.as_slice()),
                    _ => return Err(arg_type_diag("CGINFO", "ID", "string")),
                },
                Some("IDNO") => match int_arg(r.value) {
                    Some(n) => idno = Some(n),
                    None => return Err(arg_type_diag("CGINFO", "IDNO", "integer")),
                },

                Some("NO") if self.idno_alias => match int_arg(r.value) {
                    Some(n) => idno = Some(n),
                    None => return Err(arg_type_diag("CGINFO", "NO", "integer")),
                },
                Some("LET") => {}
                Some("SET") => {
                    set = Some(
                        int_arg(r.value)
                            .ok_or_else(|| arg_type_diag("CGINFO", "SET", "integer"))?,
                    );
                }
                Some("SET2") => {
                    set2 = Some(
                        int_arg(r.value)
                            .ok_or_else(|| arg_type_diag("CGINFO", "SET2", "integer"))?,
                    );
                }
                Some(name) => {
                    let Some(v) = int_arg(r.value) else {
                        return Err(arg_type_diag("CGINFO", name, "integer"));
                    };
                    if v != 0 || matches!(name, "ONMOUSE" | "ONMOUSE2" | "ONMOUSE3") {
                        if let Some(pos) = CGINFO_FLAG_ORDER.iter().position(|f| *f == name) {
                            flags |= 1u64 << pos;
                        }
                    }
                }
                None => {
                    return Err(error::unimplemented(
                        error::code::ARG_MISSING,
                        format!("CGINFO slot {} is not in the ysc argument table", r.slot),
                    ));
                }
            }
        }

        let Some(flag) = CGINFO_FLAG_ORDER
            .iter()
            .enumerate()
            .find(|(i, _)| flags & (1u64 << i) != 0)
            .map(|(_, f)| *f)
        else {
            return Err(error::unimplemented(
                error::code::INFO_MULTI,
                "CGINFO given no query field",
            ));
        };
        let Some(id) = id else {
            return Err(error::recoverable(
                error::code::ARG_MISSING,
                "CGINFO missing ID",
            ));
        };
        let mut path_buf = smallvec::SmallVec::<[u8; 64]>::new();
        path::normalize_into(id, idno, id.ends_with(b"/"), &mut path_buf);
        if flag == "EXIST" {
            return Ok(Value::Int(i64::from(
                self.nodes.contains_key(path_buf.as_slice()),
            )));
        }
        let Some(node) = self.nodes.get(path_buf.as_slice()) else {
            return Ok(Value::Int(0));
        };
        let layer = &node.layer;
        Ok(match flag {
            "E" => Value::Int(i64::from(layer.visible)),
            "A" => Value::Int(i64::from(layer.alpha)),

            "X" => Value::Int(layer.transform.x.round() as i64),
            "Y" => Value::Int(layer.transform.y.round() as i64),

            "FX" => Value::Int((layer.transform.x * 100.0).round() as i64),
            "FY" => Value::Int((layer.transform.y * 100.0).round() as i64),

            "FBX" => Value::Int(layer.transform.affine.bx.round() as i64),
            "FBY" => Value::Int(layer.transform.affine.by.round() as i64),
            "FEX" => Value::Int(layer.transform.affine.ex.round() as i64),
            "FEY" => Value::Int(layer.transform.affine.ey.round() as i64),
            "FEZ" => Value::Int(layer.transform.affine.ez.round() as i64),
            "Z" => Value::Int(layer.z),
            "MODE" => Value::Int(i64::from(layer.blend.code())),

            "LINT" | "LINT2" if self.config.button_number_info => Value::Int(
                layer
                    .extra
                    .get(flag)
                    .and_then(EngineValue::as_int)
                    .unwrap_or(0),
            ),
            "T" => Value::Int(i64::from(layer.transition.as_ref().map_or(256, |t| t.t))),
            "TA" => Value::Int(i64::from(layer.transition.as_ref().map_or(0, |t| t.ta))),
            "TID" => Value::Str(
                layer
                    .transition
                    .as_ref()
                    .and_then(|t| t.tid_raw.clone())
                    .unwrap_or_default(),
            ),
            "MFILE" => Value::Str(match &layer.texture {
                TextureRef::Asset(key) => key.clone(),
                TextureRef::Snapshot(id) => match self.frozen_surface(*id) {
                    Some(surface) => surface
                        .source_file()
                        .map_or_else(Vec::new, |file| file.to_vec()),
                    None => self.snapshot_files.get(id).cloned().unwrap_or_default(),
                },
                _ => Vec::new(),
            }),
            "SX" | "SY" => Value::Int(self.query_layer_size(layer, flag == "SX")?),

            "TEX" => Value::Int(match layer.kind {
                LayerKind::Image { .. } => 1,
                LayerKind::Group { .. } => 2,
            }),

            "ONMOUSE" | "ONMOUSE2" | "ONMOUSE3" | "COLOR" => {
                let sampler = sampler.ok_or_else(|| {
                    error::unimplemented(
                        error::code::INFO_UNSUPPORTED,
                        format!(
                            "CGINFO[{flag}] needs a texture sampler (not injected by the host)"
                        ),
                    )
                })?;

                let (sx, sy) = if flag == "COLOR" {
                    let sx = set.unwrap_or(0);

                    let sy = set2.unwrap_or(0);

                    (Some(sx), Some(sy))
                } else {
                    (set, set2)
                };
                let out = self.query_onmouse(layer, flag, sx, sy, sampler);
                out?
            }
            other => {
                return Err(error::unimplemented(
                    error::code::INFO_UNSUPPORTED,
                    format!("CGINFO[{other}] needs pixel/unclassified semantics; not evidenced"),
                ));
            }
        })
    }
}
