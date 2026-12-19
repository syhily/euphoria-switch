use std::collections::BTreeMap;
use std::sync::Arc;

use yu_diag::Diag;
use yu_model::event::ArgValue;
use yu_model::value::Value;

use crate::error;
use crate::layer::LayerId;
use crate::layer::MovieState;
use crate::layer::TextureRef;
use crate::path;
use crate::state::GfxState;
use crate::state::dispatch::arg_type_diag;
use crate::state::query::clamp_frame;
use crate::state::query::int_arg;
impl GfxState {
    pub(crate) fn query_ymvinfo(&self, args: &[ArgValue]) -> Result<Value, Diag> {
        let resolved = self.params.resolve("YMVINFO", args);
        let mut id: Option<Vec<u8>> = None;
        let mut idno: Option<i64> = None;
        let mut flags: BTreeMap<&str, i64> = BTreeMap::new();
        for r in resolved {
            match r.name {
                Some("ID") => match r.value {
                    Value::Str(b) => id = Some(b.clone()),
                    _ => return Err(arg_type_diag("YMVINFO", "ID", "string")),
                },
                Some("IDNO") => match int_arg(r.value) {
                    Some(n) => idno = Some(n),
                    None => return Err(arg_type_diag("YMVINFO", "IDNO", "integer")),
                },

                Some("LET") => {}
                Some(name) => {
                    let Some(v) = int_arg(r.value) else {
                        return Err(arg_type_diag("YMVINFO", name, "integer"));
                    };
                    if v != 0 {
                        flags.insert(name, v);
                    }
                }
                None => {
                    return Err(error::unimplemented(
                        error::code::ARG_MISSING,
                        format!("YMVINFO slot {} is not in the ysc argument table", r.slot),
                    ));
                }
            }
        }

        let flag = ["NUM", "SX", "SY", "FPS"]
            .into_iter()
            .find(|name| flags.contains_key(name));
        let Some(flag) = flag else {
            return Err(error::unimplemented(
                error::code::INFO_MULTI,
                "YMVINFO given no query field",
            ));
        };
        let Some(id) = id else {
            return Err(error::recoverable(error::code::ARG_MISSING, "YMVINFO missing ID"));
        };

        let value = self
            .nodes
            .get(&path::normalize(&id, idno, false).path)
            .and_then(|n| n.layer.movie.as_ref())
            .map_or(0i64, |m| match flag {
                "NUM" => i64::from(m.info.frames),
                "SX" => i64::from(m.info.width),
                "SY" => i64::from(m.info.height),
                _ => i64::from(m.info.fps),
            });
        Ok(Value::Int(value))
    }

    pub(crate) fn movie_layer(&mut self, command: &str, args: &[ArgValue]) -> Option<(LayerId, Vec<(String, Value)>)> {
        let mut id: Option<Vec<u8>> = None;
        let mut idno: Option<i64> = None;
        let mut rest: Vec<(String, Value)> = Vec::new();
        for r in self.resolved_owned(command, args) {
            match r.name.as_deref() {
                Some("ID") => match &r.value {
                    Value::Str(b) => id = Some(b.clone()),
                    _ => self.arg_type(command, "ID", "string", &r.value),
                },
                Some("IDNO") => match int_arg(&r.value) {
                    Some(n) => idno = Some(n),
                    None => self.arg_type(command, "IDNO", "integer", &r.value),
                },
                Some(name) => rest.push((name.to_string(), r.value.clone())),
                None => self.arg_slot_missing(command, r.slot),
            }
        }
        let Some(id) = id else {
            self.push_diag(
                command,
                error::recoverable(
                    error::code::ARG_MISSING,
                    format!("{command} missing ID (cannot locate the layer)"),
                ),
            );
            return None;
        };
        Some((path::normalize(&id, idno, false).path, rest))
    }

    pub(crate) fn movie_value(
        &mut self,
        command: &str,
        rest: &[(String, Value)],
        name: &str,
        want_str: bool,
    ) -> Option<Value> {
        let Some((_, value)) = rest.iter().find(|(n, _)| n == name) else {
            return None;
        };
        if want_str && !matches!(value, Value::Str(_)) {
            self.arg_type(command, name, "string", value);
            return None;
        }
        if !want_str && int_arg(value).is_none() {
            self.arg_type(command, name, "integer", value);
            return None;
        }
        Some(value.clone())
    }

    pub(crate) fn reset_movie_surface(&mut self, path: &LayerId) {
        self.prune_copy_log(|c| c.dest == *path);
        self.image_log
            .retain(|i| i.source != *path && i.target.as_ref() != Some(path));
        self.baked_images.borrow_mut().remove(path);
        self.clear_layer_texts(path);
        self.invalidate_frame();
    }

    pub(crate) fn apply_ymv(&mut self, args: &[ArgValue]) {
        let Some((path, rest)) = self.movie_layer("YMV", args) else {
            return;
        };

        let file = match self.movie_value("YMV", &rest, "FILE", true) {
            Some(Value::Str(b)) if !b.is_empty() => Some(b),
            _ => None,
        };
        let frame = self
            .movie_value("YMV", &rest, "FRAME", false)
            .as_ref()
            .and_then(int_arg);
        if !self.nodes.contains_key(&path) {
            self.push_diag(
                "YMV",
                error::recoverable(
                    error::code::LAYER_MISSING,
                    format!("YMV target layer `{}` does not exist", path.display()),
                ),
            );
            return;
        }

        if let Some(asset) = file {
            let Some(info) = self.movie_metas.get(&asset).copied() else {
                self.push_diag(
                    "YMV",
                    error::recoverable(
                        error::code::TEXTURE_MISSING,
                        format!(
                            "YMV movie `{}` metadata not injected (asset missing or not YSMV)",
                            LayerId::new(asset.clone()).display()
                        ),
                    ),
                );
                return;
            };

            let frame_idx = clamp_frame(frame.unwrap_or(0), info.frames);

            let node = self.nodes.get_mut(&path).expect("layer checked above");
            let layer = Arc::make_mut(&mut node.layer);
            layer.movie = Some(MovieState {
                asset: asset.clone(),
                info,
                frame: frame_idx,
            });
            layer.texture = TextureRef::Movie {
                asset,
                frame: frame_idx,
            };
            layer.fill = None;

            layer.display_rect = None;
            layer.alpha_aware = info.has_alpha;
            layer.reset_status();
            self.reset_movie_surface(&path);
            return;
        }

        let Some(frame) = frame else {
            return;
        };
        let Some(node) = self.nodes.get_mut(&path) else {
            return;
        };

        if node.layer.movie.is_none() {
            return;
        }
        let (idx, asset, has_alpha) = {
            let layer = Arc::make_mut(&mut node.layer);
            let Some(movie) = layer.movie.as_mut() else {
                return;
            };
            let idx = clamp_frame(frame, movie.info.frames);
            movie.frame = idx;
            (idx, movie.asset.clone(), movie.info.has_alpha)
        };
        let layer = Arc::make_mut(&mut node.layer);
        layer.texture = TextureRef::Movie { asset, frame: idx };
        layer.fill = None;
        layer.display_rect = None;
        layer.alpha_aware = has_alpha;
        self.reset_movie_surface(&path);
    }

    pub(crate) fn apply_ymvend(&mut self, args: &[ArgValue]) {
        let Some((path, _rest)) = self.movie_layer("YMVEND", args) else {
            return;
        };
        let Some(node) = self.nodes.get_mut(&path) else {
            self.push_diag(
                "YMVEND",
                error::recoverable(
                    error::code::LAYER_MISSING,
                    format!("YMVEND target layer `{}` does not exist", path.display()),
                ),
            );
            return;
        };
        if node.layer.movie.is_none() {
            return;
        }

        let layer = Arc::make_mut(&mut node.layer);
        layer.movie.take();
        layer.texture = TextureRef::None;
        layer.fill = None;
        layer.display_rect = None;
        layer.reset_status();
        self.reset_movie_surface(&path);
    }
}
