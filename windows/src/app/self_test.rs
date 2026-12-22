use std::fs;
use std::path::Path;
use std::time::Duration;

use yu_engine::engine::Engine;

use crate::app::WindowSync;
use crate::app::decompress_z;
use crate::app::handle_engine_dialogs;
use crate::app::present::HostPresenter;
use crate::app::present::save_screen_target;
use crate::app::sync_window_with_engine;
use crate::paths::HostDirs;
use crate::window::WinWindow;

pub(crate) fn warp_game_cursor_to_client(window: &WinWindow, gx: i64, gy: i64, game_w: u32, game_h: u32) {
    let (vw, vh) = window.client_size();
    let rect = yu_host::viewport::fit_viewport_rect(f64::from(vw), f64::from(vh), f64::from(game_w), f64::from(game_h));
    let nx = (gx as f64 + 0.5) / f64::from(game_w.max(1));
    let ny = (gy as f64 + 0.5) / f64::from(game_h.max(1));
    let x = (rect.x + nx * rect.width).round() as i32;
    let y = (rect.y + ny * rect.height).round() as i32;
    window.warp_cursor_client(x, y);
}

pub(crate) fn write_boot(dirs: &HostDirs, stage: &str) {
    let _ = fs::create_dir_all(&dirs.support_dir);
    let _ = fs::write(dirs.support_dir.join("boot.txt"), format!("{stage}\n"));
}

pub(crate) fn run_self_test(
    window: &mut WinWindow,
    presenter: &mut HostPresenter,
    engine: &mut Engine,
    frames: u32,
    screenshot: Option<&Path>,
) -> Result<(), String> {
    let total = if screenshot.is_some() {
        frames.saturating_add(600).max(600)
    } else {
        frames
    };
    let mut sync = WindowSync::default();
    for i in 0..total {
        handle_engine_dialogs(window, engine);
        window.pump_once();
        let last_surface = Some(
            engine
                .tick()
                .map_err(|e| format!("self-test tick {i} failed: {e}"))?
                .surface,
        );
        sync_window_with_engine(window, engine, &mut sync, None);
        if i % 5 == 0 || i + 1 == total {
            let (w, h) = window.client_size();
            presenter.resize(w, h);
            presenter.present(engine, last_surface.as_ref(), true, window.hwnd_c_void())?;
        }
        if let Some(path) = screenshot.filter(|_| i + 1 == total) {
            if let HostPresenter::Wgpu { ctx, .. } = presenter {
                save_screen_target(ctx.as_ref(), engine, path)?;
            } else {
                presenter.save_screenshot(engine, last_surface.as_ref(), path)?;
            }
        }
        std::thread::sleep(Duration::from_millis(12));
    }
    println!("self-test ok: frames={total} layers={}", engine.last_report().layers);
    Ok(())
}

pub(crate) fn decode_png_rgba(zbytes: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    let png = decompress_z(zbytes).ok()?;
    let tex = yu_render::core::png::decode_texture(&png).ok()?;
    Some((tex.width, tex.height, tex.rgba))
}
