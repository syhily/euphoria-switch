use super::*;
impl GfxState {
    pub fn query_info(&self, command: &str, args: &[ArgValue]) -> Result<Value, Diag> {
        self.query_info_with(command, args, None)
    }

    pub fn query_info_with(
        &self,
        command: &str,
        args: &[ArgValue],
        sampler: Option<&mut dyn TextureSampler>,
    ) -> Result<Value, Diag> {
        match command {
            "CGINFO" => self.query_cginfo(args, sampler),
            "FONTINFO" => self.query_fontinfo(args),
            "WINDOWINFO" => self.query_windowinfo(args),
            "YMVINFO" => self.query_ymvinfo(args),
            other => Err(error::unimplemented(
                error::code::INFO_UNSUPPORTED,
                format!("unknown INFO command `{other}`"),
            )),
        }
    }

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

    pub(crate) fn query_onmouse(
        &self,
        layer: &Layer,
        flag: &str,
        set: Option<i64>,
        set2: Option<i64>,
        sampler: &mut dyn TextureSampler,
    ) -> Result<Value, Diag> {
        if matches!(layer.kind, LayerKind::Group { .. }) {
            return Err(error::unimplemented(
                error::code::INFO_UNSUPPORTED,
                "CGINFO[ONMOUSE*] queries a layer group; groups have no single surface; not evidenced",
            ));
        }

        let snapshot = match &layer.texture {
            TextureRef::Snapshot(id) => Some(*id),
            _ => None,
        };
        let snapshot_file = snapshot.and_then(|id| self.snapshot_files.get(&id));
        let asset_snapshot = snapshot_file.is_some();
        let texture = match snapshot_file {
            Some(key) => TextureRef::Asset(key.clone()),
            None => layer.texture.clone(),
        };
        let fill;
        let frozen = match &texture {
            TextureRef::Snapshot(id) => self.frozen_surface(*id),
            TextureRef::Asset(key) => {
                fill = self
                    .resident_assets
                    .freeze(key)
                    .map(crate::FrozenSurface::Asset)
                    .or_else(|| {
                        if !self.resident_assets.is_missing(key) {
                            return None;
                        }
                        crate::FrozenFill::new(
                            SizeU32 {
                                width: 1,
                                height: 1,
                            },
                            [128, 128, 128, 0],
                        )
                        .map(crate::FrozenSurface::Fill)
                    });
                fill.as_ref()
            }
            TextureRef::SolidBlack1x1 if layer.fill.is_some() => {
                fill = self.layer_surface(&layer.id);
                fill.as_ref()
            }
            _ => None,
        };
        let texture_size = frozen
            .map(crate::FrozenSurface::size)
            .or_else(|| sampler.size(&texture));

        let display = if let Some(id) = layer.display_rect {
            match self.snapshot_display_size(id) {
                Some(size) => Some(size),
                None => {
                    if self.snapshot_files.contains_key(&id) {
                        return Err(error::unimplemented(
                            error::code::INFO_ASSET_SIZE,
                            "CGINFO[ONMOUSE*/COLOR] source asset size of the COPY target snapshot was not injected",
                        ));
                    }
                    None
                }
            }
        } else {
            layer
                .image_size()
                .or_else(|| snapshot.and_then(|id| self.snapshot_sizes.get(&id).copied()))
                .or(texture_size)
                .or_else(|| match &texture {
                    TextureRef::Asset(key) => self.asset_sizes.get(key).copied(),
                    _ => None,
                })
        };
        let Some(display) = display else {
            if matches!(texture, TextureRef::Asset(_)) {
                return Err(error::unimplemented(
                    error::code::INFO_ASSET_SIZE,
                    "CGINFO[ONMOUSE*/COLOR] layer size unknown (asset header not injected)",
                ));
            }
            return Ok(Value::Int(-1));
        };
        if display.width == 0 || display.height == 0 {
            return Ok(Value::Int(-1));
        }
        let (mut mx, mut my) = self.pointer;
        if let Some(v) = set {
            mx = v;
        }
        if let Some(v) = set2 {
            my = v;
        }

        let (x0, y0) = if flag == "COLOR" {
            (0, 0)
        } else {
            let win_w = i64::from(self.config.viewport.width);
            let win_h = i64::from(self.config.viewport.height);
            if mx < 0 || my < 0 || mx >= win_w || my >= win_h {
                return Ok(Value::Int(-1));
            }
            let mut ax = layer.transform.x.floor() as i64;
            let mut ay = layer.transform.y.floor() as i64;
            let mut cur = self.nodes.get(&layer.id).and_then(|n| n.parent.as_ref());
            while let Some(pid) = cur {
                let Some(parent) = self.nodes.get(pid) else {
                    break;
                };
                if parent.parent.is_none() {
                    break;
                }
                ax += parent.layer.transform.x.floor() as i64;
                ay += parent.layer.transform.y.floor() as i64;
                cur = parent.parent.as_ref();
            }
            (ax, ay)
        };
        let lx = mx - x0;
        let ly = my - y0;
        if lx < 0 || ly < 0 || lx >= i64::from(display.width) || ly >= i64::from(display.height) {
            return Ok(Value::Int(-1));
        }

        let (tx, ty) = match (snapshot, asset_snapshot) {
            (Some(id), true) => {
                let region = self.snapshot_sizes.get(&id).copied().unwrap_or(display);
                let (ox, oy) = self.snapshot_origins.get(&id).copied().unwrap_or((0, 0));
                let tx = ox + lx * i64::from(region.width) / i64::from(display.width);
                let ty = oy + ly * i64::from(region.height) / i64::from(display.height);
                (tx, ty)
            }
            _ => match texture_size {
                Some(size) if size.width > 0 && size.height > 0 => {
                    let tx = lx * i64::from(size.width) / i64::from(display.width);
                    let ty = ly * i64::from(size.height) / i64::from(display.height);
                    (tx, ty)
                }
                _ => (lx, ly),
            },
        };
        let sampled = match frozen {
            Some(surface) => surface.pixel(tx, ty),
            None => sampler
                .sample(&texture, tx, ty)
                .or_else(|| matches!(texture, TextureRef::Asset(_)).then_some([128, 128, 128, 0])),
        };
        let Some(px) = sampled else {
            return Ok(Value::Int(-1));
        };
        let rgb = i64::from(px[2]) | (i64::from(px[1]) << 8) | (i64::from(px[0]) << 16);
        let result = match flag {
            "ONMOUSE2" => i64::from(px[3]),
            "ONMOUSE3" => i64::from((rgb as i32) | (i64::from(px[3]) as i32) << 24),

            _ => rgb,
        };
        Ok(Value::Int(result))
    }

    pub fn query_layer_size(&self, layer: &Layer, width: bool) -> Result<i64, Diag> {
        if let Some(s) = layer.group_size() {
            return Ok(i64::from(if width { s.width } else { s.height }));
        }
        if layer.is_group() {
            return Ok(0);
        }

        if let Some(id) = layer.display_rect {
            return match self.snapshot_display_size(id) {
                Some(size) => Ok(i64::from(if width { size.width } else { size.height })),
                None => {
                    if let Some(file) = self.snapshot_files.get(&id) {
                        Err(error::unimplemented(
                            error::code::INFO_ASSET_SIZE,
                            format!(
                                "source asset size of the COPY target snapshot not yet injected: {}",
                                String::from_utf8_lossy(file)
                            ),
                        ))
                    } else {
                        Ok(0)
                    }
                }
            };
        }
        if let Some(s) = layer.image_size() {
            return Ok(i64::from(if width { s.width } else { s.height }));
        }
        match &layer.texture {
            TextureRef::SolidBlack1x1 => Ok(1),

            TextureRef::None => Ok(0),

            TextureRef::Asset(key) => match self.asset_sizes.get(key) {
                Some(size) if size.width == 0 && size.height == 0 => Ok(1),
                Some(size) => Ok(i64::from(if width { size.width } else { size.height })),
                None => Err(error::unimplemented(
                    error::code::INFO_ASSET_SIZE,
                    format!(
                        "resource-map size not yet injected by the asset metadata provider (TODO DIV-GFX-024): {}",
                        String::from_utf8_lossy(key)
                    ),
                )),
            },
            TextureRef::Snapshot(id) => match self.snapshot_display_size(*id) {
                Some(size) => Ok(i64::from(if width { size.width } else { size.height })),

                None => Ok(0),
            },

            TextureRef::Movie { asset, .. } => match self.movie_metas.get(asset) {
                Some(info) => Ok(i64::from(if width { info.width } else { info.height })),
                None => Err(error::unimplemented(
                    error::code::INFO_ASSET_SIZE,
                    format!(
                        "movie metadata not yet injected (asset missing or not YSMV): {}",
                        display_key(asset)
                    ),
                )),
            },
            TextureRef::Offscreen(id) => {
                let Some(n) = self.nodes.get(id) else {
                    return Err(error::unimplemented(
                        error::code::INFO_MISSING,
                        format!("offscreen group `{}` does not exist", id.display()),
                    ));
                };
                let Some(s) = n.layer.group_size() else {
                    return Ok(0);
                };
                Ok(i64::from(if width { s.width } else { s.height }))
            }
        }
    }

    pub(crate) fn query_fontinfo(&self, args: &[ArgValue]) -> Result<Value, Diag> {
        let resolved = self.params.resolve("FONTINFO", args);
        let mut flags: BTreeMap<&str, i64> = BTreeMap::new();
        let mut no: Option<i64> = None;
        for r in resolved {
            match r.name {
                Some("LET") => {}
                Some("NO") => no = int_arg(r.value),
                Some(name) => {
                    let Some(v) = int_arg(r.value) else {
                        return Err(arg_type_diag("FONTINFO", name, "integer"));
                    };
                    if v != 0 {
                        flags.insert(name, v);
                    }
                }
                None => {
                    return Err(error::unimplemented(
                        error::code::ARG_MISSING,
                        format!("FONTINFO slot {} is not in the ysc argument table", r.slot),
                    ));
                }
            }
        }
        let Some((flag, _)) = single_flag(&flags, "FONTINFO")? else {
            return Err(error::unimplemented(
                error::code::INFO_MULTI,
                "FONTINFO given no query field",
            ));
        };
        Ok(match flag {
            "COLOR" => Value::Int(i64::from(self.style.color)),

            "COLOR2" => Value::Int(self.style.color2.map(i64::from).unwrap_or(-1)),
            "SX" => Value::Int(self.style.size_x),
            "SY" => Value::Int(self.style.size_y),

            "SIZE" => Value::Int(self.style.size_y),
            "BOLD" => Value::Int(i64::from(self.style.bold)),
            "ANTIALIASING" => Value::Int(i64::from(self.style.antialias)),
            "DRAWMODE" => Value::Int(self.style.draw_mode),

            "GRADATION" => Value::Int(self.style.gradation),
            "ROTATION" => Value::Int(self.style.rotation),
            "NAME" => {
                if let Some(n) = no {
                    let idx = if n >= 1 { (n - 1) as usize } else { usize::MAX };

                    return Ok(Value::Str(
                        self.font_families.get(idx).cloned().unwrap_or_default(),
                    ));
                }
                match &self.style.name {
                    Some(n)
                        if !n.is_empty() && !self.font_engine_families.iter().any(|f| f == n) =>
                    {
                        Value::Str(n.clone())
                    }

                    other => match &self.font_default_name {
                        Some(name) => Value::Str(name.clone()),
                        None => match other {
                            Some(n) => Value::Str(n.clone()),
                            None => {
                                return Err(error::unimplemented(
                                    error::code::INFO_UNSUPPORTED,
                                    "FONTINFO[NAME] no font name set; the system default name is not evidenced",
                                ));
                            }
                        },
                    },
                }
            }

            "NUM" => Value::Int(self.font_families.len() as i64),
            "LANG" => {
                let _ = no;
                Value::Int(0)
            }

            "PITCH" => Value::Int(0),
            other => {
                return Err(error::unimplemented(
                    error::code::INFO_UNSUPPORTED,
                    format!("FONTINFO[{other}] semantics not evidenced"),
                ));
            }
        })
    }

    pub(crate) fn query_windowinfo(&self, args: &[ArgValue]) -> Result<Value, Diag> {
        let resolved = self.params.resolve("WINDOWINFO", args);
        let mut flags: BTreeMap<&str, i64> = BTreeMap::new();
        let mut no: Option<i64> = None;
        for r in resolved {
            match r.name {
                Some("LET") => {}
                Some("NO") => no = int_arg(r.value),
                Some(name) => {
                    let Some(v) = int_arg(r.value) else {
                        return Err(arg_type_diag("WINDOWINFO", name, "integer"));
                    };
                    if v != 0 {
                        flags.insert(name, v);
                    }
                }
                None => {
                    return Err(error::unimplemented(
                        error::code::ARG_MISSING,
                        format!(
                            "WINDOWINFO slot {} is not in the ysc argument table",
                            r.slot
                        ),
                    ));
                }
            }
        }
        let Some((flag, _)) = single_flag(&flags, "WINDOWINFO")? else {
            return Err(error::unimplemented(
                error::code::INFO_MULTI,
                "WINDOWINFO given no query field",
            ));
        };

        let no = no.unwrap_or(0);

        if !(0..=3).contains(&no) {
            return Err(error::unimplemented(
                error::code::INFO_UNSUPPORTED,
                format!("WINDOWINFO[NO={no}] outside the manual's 0..3"),
            ));
        }
        let window = self.windows.get(&(no as u8));
        if flag == "EXIST" {
            return Ok(Value::Int(i64::from(window.is_some())));
        }
        let Some(window) = window else {
            return Ok(match flag {
                "CAPTION" => Value::Str(Vec::new()),
                "A" | "E" | "X" | "Y" | "SX" | "SY" | "WSX" | "WSY" | "DISPLAYNO"
                | "FULLSCREEN" | "FULLSCREEN2" | "FULLSCREENBUTTON" | "MINIMIZE" | "CLOSEMODE"
                | "MAXMODE" | "MINMODE" | "ACTIVE" => Value::Int(0),
                other => {
                    return Err(error::unimplemented(
                        error::code::INFO_UNSUPPORTED,
                        format!(
                            "WINDOWINFO[{other}] semantics not evidenced (beyond host window state)"
                        ),
                    ));
                }
            });
        };
        Ok(match flag {
            "A" => Value::Int(i64::from(window.alpha)),
            "E" => Value::Int(i64::from(window.visible)),
            "X" => Value::Int(window.x),
            "Y" => Value::Int(window.y),
            "SX" => Value::Int(i64::from(
                window.size.map_or(self.config.viewport.width, |s| s.width),
            )),
            "SY" => Value::Int(i64::from(
                window
                    .size
                    .map_or(self.config.viewport.height, |s| s.height),
            )),

            "WSX" => Value::Int(i64::from(window.outer_size.map_or(
                window.size.map_or(self.config.viewport.width, |s| s.width),
                |s| s.width,
            ))),
            "WSY" => Value::Int(i64::from(
                window.outer_size.map_or(
                    window
                        .size
                        .map_or(self.config.viewport.height, |s| s.height),
                    |s| s.height,
                ),
            )),

            "DISPLAYNO" => Value::Int(window.display_no),

            "FULLSCREEN" => Value::Int(window.fullscreen),
            "FULLSCREEN2" | "FULLSCREENBUTTON" => Value::Int(window.fullscreen_button),

            "MINIMIZE" => Value::Int(i64::from(window.minimized)),

            "CLOSEMODE" => Value::Int(window.close_mode),

            "MAXMODE" => Value::Int(window.max_mode),
            "MINMODE" => Value::Int(window.min_mode),

            "CAPTION" => Value::Str(window.caption.clone()),

            "ACTIVE" => Value::Int(1),
            other => {
                return Err(error::unimplemented(
                    error::code::INFO_UNSUPPORTED,
                    format!(
                        "WINDOWINFO[{other}] semantics not evidenced (beyond host window state)"
                    ),
                ));
            }
        })
    }
}
