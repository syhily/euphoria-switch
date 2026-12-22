use yu_engine::engine::Engine;
use yu_format::Codec;
use yu_gfx::LayerId;
use yu_gfx::TextureRef;
use yu_gfx::WindowHostState;
use yu_render::core::Surface;

use crate::dialog::decode_dialog_text;

pub const DEFAULT_MENU_ROOT: &[u8] = b"MIN/";
const FALLBACK_TRAY_ICON: &str = "cgsys/trayicon";

pub fn config_visible(engine: &Engine) -> bool {
    engine.last_frame().is_some_and(|frame| {
        frame.layers.iter().any(|layer| {
            layer.visible
                && layer
                    .id
                    .as_bytes()
                    .windows(b"ES.CONFIG.".len())
                    .any(|part| part == b"ES.CONFIG.")
        })
    })
}

pub fn menu_root(root_id: &[u8]) -> Vec<u8> {
    if root_id.is_empty() {
        DEFAULT_MENU_ROOT.to_vec()
    } else {
        root_id.to_vec()
    }
}

pub fn restore_from_tray(engine: &mut Engine) {
    match engine.call_task_at_label("es.IDSubTask", b"es.WindowMinimumTasktray2") {
        Ok(true) => {
            engine.set_window_host_state(
                0,
                WindowHostState {
                    minimized: Some(false),
                    ..Default::default()
                },
            );
        }
        Ok(false) => {
            engine.set_menu_code(1001);
        }
        Err(error) => {
            log::warn!("call es.WindowMinimumTasktray2 failed: {error}; fallback to menu code 1001");
            engine.set_menu_code(1001);
        }
    }
}

pub fn window_title_for(engine: &Engine, default_title: &str) -> String {
    let camouflage = engine
        .gfx_state()
        .is_some_and(|g| g.layer(&LayerId::new(b":/W0/CAMOUFLAGE")).is_some());
    if !camouflage {
        return default_title.to_string();
    }
    let caption = engine
        .last_frame()
        .and_then(|f| f.windows.iter().find(|w| w.number == 0))
        .map_or_else(String::new, |w| {
            decode_dialog_text(Codec::Cp932, engine.text_tunnel().as_ref(), &w.caption, b"script-text")
        });
    if caption.is_empty() {
        default_title.to_string()
    } else {
        caption
    }
}

pub fn tray_icon_surface(engine: &Engine, icon_id: &[u8]) -> Option<Surface> {
    for candidate in tray_icon_candidates(engine, icon_id) {
        for name in [candidate.clone(), format!("{candidate}.png")] {
            let lookup_name = name.replace('/', "\\");
            if let Some(surface) = load_decoded_asset(engine, lookup_name.as_bytes()) {
                return Some(surface);
            }
        }
    }
    None
}

fn tray_icon_candidates(engine: &Engine, icon_id: &[u8]) -> Vec<String> {
    let mut candidates = Vec::new();
    if let Some(gfx) = engine.gfx_state()
        && let Some(layer) = gfx.layer(&LayerId::new(icon_id))
        && let TextureRef::Asset(key) = &layer.texture
        && let Ok(name) = Codec::Cp932.decode(key, b"tray-key")
    {
        candidates.push(name);
    }
    if icon_id == b"ICONCG" || icon_id.is_empty() {
        candidates.push(FALLBACK_TRAY_ICON.to_string());
    }
    if let Ok(name) = Codec::Cp932.decode(icon_id, b"tray-icon") {
        let trimmed = name
            .trim_start_matches(':')
            .trim_start_matches("/W0/")
            .trim_start_matches(':');
        if !trimmed.is_empty() && trimmed.is_ascii() {
            candidates.push(trimmed.to_string());
        }
    }
    candidates.push(FALLBACK_TRAY_ICON.to_string());
    candidates.dedup();
    candidates
}

fn load_decoded_asset(engine: &Engine, name: &[u8]) -> Option<Surface> {
    let source = engine.project().open_source().ok()?;
    let key = yu_vfs::LookupKey::new(name, Codec::Cp932).ok()?;
    let bytes = source.open(&key).ok()?;
    let tex = yu_render::core::texture::decode_asset(&bytes, yu_render::core::RenderTuning::default()).ok()?;
    Some(Surface {
        width: tex.width,
        height: tex.height,
        rgba: tex.rgba,
    })
}
