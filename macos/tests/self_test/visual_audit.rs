use std::fs;
use std::path::Path;
use std::path::PathBuf;

use euphoria_macos::present::MetalPresenter;
use euphoria_macos::window::MacWindow;
use yu_engine::engine::Engine;
use yu_render::core::Surface;
use yu_render::wgpu::GpuContext;
use yu_render::wgpu::readback;

struct PageShot {
    name: String,
    width: u32,
    height: u32,
    non_black: usize,
    opaque_ratio: f64,
}

pub(crate) fn run_visual_audit(
    window: &mut MacWindow,
    ctx: &GpuContext,
    presenter: &mut MetalPresenter,
    engine: &mut Engine,
    out_dir: &Path,
) -> Result<(), String> {
    fs::create_dir_all(out_dir).map_err(|e| format!("create visual audit dir {} failed: {e}", out_dir.display()))?;
    let mut audit = Audit {
        window,
        ctx,
        presenter,
        engine,
        out_dir,
        shots: Vec::new(),
        script_error: None,
    };
    audit.run_scenarios()?;
    audit.write_report()
}

struct Audit<'a> {
    window: &'a mut MacWindow,
    ctx: &'a GpuContext,
    presenter: &'a mut MetalPresenter,
    engine: &'a mut Engine,
    out_dir: &'a Path,
    shots: Vec<PageShot>,
    script_error: Option<String>,
}

impl Audit<'_> {
    fn run_scenarios(&mut self) -> Result<(), String> {
        self.steps(540);
        self.shot("01-intro-warning")?;
        for _ in 0..30 {
            if self.visible("ES.TITLE.") > 0 {
                break;
            }
            self.click(820, 405, 15);
        }
        self.steps(120);
        self.require_visible("title screen", &["ES.TITLE."])?;
        self.shot("02-title-screen")?;

        self.call_any("es.IDSubTask", &[b"ES.TITLE.BTN.CONFIG.ON"], 120);
        self.require_visible("config from title", &["ES.CONFIG."])?;
        let tabs = [(240i64, 45i64), (392, 45), (548, 45), (724, 45)];
        self.shot("03-config-tab0")?;
        self.hover_at(600, 460, 30);
        self.shot("03-config-tab0-hover")?;
        for (idx, (x, y)) in tabs.iter().enumerate().skip(1) {
            self.click(*x, *y, 120);
            self.shot(&format!("03-config-tab{idx}"))?;
        }
        self.call_any("es.IDSubTask", &[b"ES.CONFIG.BTN.BACK.ON"], 90);
        self.require_hidden("config closed on title", &["ES.CONFIG."])?;
        self.require_visible("back to title after config", &["ES.TITLE."])?;

        self.click(803, 407, 120);
        self.enter_story()?;
        self.shot("04-story-start")?;

        for _ in 0..45 {
            if self.non_ui_image_layers() >= 2 {
                break;
            }
            self.click(820, 405, 8);
            self.steps(8);
        }
        self.steps(30);
        self.shot("05-story-advanced")?;

        self.call_btn(b"ES.GAMEMAIN.BTN.MENU.ON", 90);
        self.require_visible("system menu", &["ES.MENU."])?;
        self.shot("06-system-menu")?;

        self.call_btn(b"ES.MENU.BTN.SAVE.ON", 90);
        if self.visible("ES.SAVE.") == 0 {
            self.call_btn(b"ES.GAMEMAIN.BTN.SAVE.ON", 90);
        }
        self.require_visible("save page", &["ES.SAVE."])?;
        self.shot("07-save-page")?;
        self.call_btn(b"ES.SAVE.BTN.BACK.ON", 90);

        self.call_btn(b"ES.MENU.BTN.LOAD.ON", 90);
        if self.visible("ES.LOAD.") == 0 {
            self.call_btn(b"ES.GAMEMAIN.BTN.LOAD.ON", 90);
        }
        self.require_visible("load page", &["ES.LOAD."])?;
        self.shot("08-load-page")?;
        self.call_btn(b"ES.LOAD.BTN.BACK.ON", 90);

        if self.visible("ES.MENU.") > 0 {
            self.call_btn(b"ES.MENU.BTN.CONFIG.ON", 120);
            self.require_visible("config from menu", &["ES.CONFIG."])?;
            for (idx, (x, y)) in tabs.iter().enumerate() {
                self.click(*x, *y, 120);
                self.shot(&format!("09-menu-config-tab{idx}"))?;
            }
            self.call_btn(b"ES.CONFIG.BTN.BACK.ON", 90);
            self.require_hidden("config closed in game", &["ES.CONFIG."])?;
        }
        if self.visible("ES.MENU.") > 0 {
            self.call_btn(b"ES.MENU.BTN.BACK.ON", 90);
        }
        self.require_visible("back to story after menu", &["ES.GAMEMAIN."])?;
        self.shot("10-story-after-menu")?;

        self.engine.pulse_input("KEY_BS");
        self.steps(60);
        self.shot("11-backlog-page")?;
        self.engine.pulse_input("KEY_BS");
        self.steps(30);
        self.key_press("KEY_ESC", 30);

        self.engine.pulse_input("KEY_H");
        self.steps(90);
        self.shot("12-shortcut-list")?;
        self.engine.pulse_input("KEY_H");
        self.steps(60);

        self.call_btn(b"ES.GAMEMAIN.BTN.CGMODE.ON", 120);
        self.require_visible("cgmode page", &["ES.CGMODE."])?;
        self.shot("13-cgmode")?;
        self.click(130, 190, 90);
        self.shot("14-cgmode-item")?;
        self.key_press("MOUSE_R", 60);
        self.call_btn(b"ES.CGMODE.BTN.BACK.ON", 90);

        self.engine.set_input("KEY_ESC", true);
        let mut escape = yu_host::EmergencyEscape::new();
        escape.sync(self.engine);
        self.steps(1);
        self.engine.set_input("KEY_ESC", false);
        escape.sync(self.engine);
        self.steps(30);
        self.shot("15-emergency-camouflage")?;
        escape.finish(self.engine);
        self.key_press("KEY_ESC", 60);
        self.shot("16-final-story")?;
        self.require_visible("final story", &["ES.GAMEMAIN."])?;
        Ok(())
    }

    fn enter_story(&mut self) -> Result<(), String> {
        self.engine.set_cursor(820, 405);
        for _ in 0..90 {
            if self.visible("ES.GAMEMAIN.") > 0 {
                self.steps(60);
                return Ok(());
            }
            self.steps(2);
            self.engine.set_input("MOUSE_L", true);
            self.steps(1);
            self.engine.set_input("MOUSE_L", false);
            self.steps(7);
        }
        Err("story did not open (ES.GAMEMAIN. never became visible)".to_string())
    }

    fn visible(&self, key: &str) -> usize {
        self.engine.last_frame().map_or(0, |frame| {
            frame
                .layers
                .iter()
                .filter(|l| l.visible && l.alpha > 0 && l.id.display().contains(key))
                .count()
        })
    }

    fn non_ui_image_layers(&self) -> usize {
        self.engine.last_frame().map_or(0, |frame| {
            frame
                .layers
                .iter()
                .filter(|l| {
                    l.visible
                        && l.alpha > 0
                        && l.image_size().is_some_and(|s| s.width >= 200 && s.height >= 200)
                        && !l.id.display().contains("ES.")
                })
                .count()
        })
    }

    fn require_visible(&self, what: &str, keys: &[&str]) -> Result<(), String> {
        if keys.iter().any(|key| self.visible(key) > 0) {
            Ok(())
        } else {
            Err(format!("expected {what} ({keys:?}) to be visible"))
        }
    }

    fn require_hidden(&self, what: &str, keys: &[&str]) -> Result<(), String> {
        if keys.iter().all(|key| self.visible(key) == 0) {
            Ok(())
        } else {
            Err(format!("expected {what} ({keys:?}) to be hidden"))
        }
    }

    fn call_any(&mut self, task: &str, labels: &[&[u8]], frames: u32) {
        for label in labels {
            if self.engine.call_task_at_label(task, label).unwrap_or(false) {
                self.steps(frames);
                return;
            }
        }
        self.steps(frames.min(15));
    }

    fn call_btn(&mut self, label: &[u8], frames: u32) {
        self.call_any("es.IDBtnTask", &[label], frames);
    }

    fn key_press(&mut self, key: &str, wait: u32) {
        self.engine.set_input(key, true);
        self.steps(2);
        self.engine.set_input(key, false);
        self.steps(wait);
    }

    fn step_once(&mut self) -> Result<(), String> {
        self.answer_pending_dialogs();
        self.window.pump_once();
        self.engine.tick().map_err(|e| format!("tick failed: {e}"))?;
        self.answer_pending_dialogs();
        self.sync_window();
        if self.engine.script_errors().is_empty() {
            return Ok(());
        }
        let errors = self.engine.script_errors().join("; ");
        Err(format!(
            "script errors at frame {}: {errors}",
            self.engine.last_report().frame
        ))
    }

    fn sync_window(&mut self) {
        let (bw, bh) = self.window.backing_size();
        self.presenter.resize(&self.ctx.device, bw, bh);
        if !self.window.is_minimized() {
            let _ = self.presenter.present(self.ctx, self.engine);
        }
    }

    fn answer_pending_dialogs(&mut self) {
        while let Some(req) = self.engine.pending_dialogs().first().cloned() {
            let text = if req.requires_text() {
                Some(b"player" as &[u8])
            } else {
                None
            };
            let button = req.default_button.clamp(1, req.buttons.count());
            if self.engine.answer_dialog(req.id, button, text).is_err() {
                break;
            }
        }
    }

    fn steps(&mut self, n: u32) {
        for _ in 0..n {
            if self.script_error.is_some() {
                return;
            }
            if let Err(error) = self.step_once() {
                self.script_error = Some(error);
                return;
            }
        }
    }

    fn click(&mut self, x: i64, y: i64, wait: u32) {
        self.engine.set_cursor(x, y);
        self.steps(2);
        self.engine.set_input("MOUSE_L", true);
        self.steps(1);
        self.engine.set_input("MOUSE_L", false);
        self.steps(wait);
    }

    fn hover_at(&mut self, x: i64, y: i64, wait: u32) {
        self.engine.set_cursor(x, y);
        self.steps(wait);
    }

    fn shot(&mut self, name: &str) -> Result<(), String> {
        self.steps(1);
        let rgba = read_screen_rgba(self.ctx, self.engine)?;
        let (w, h) = (self.engine.viewport().width, self.engine.viewport().height);
        let total_px = (w as usize) * (h as usize);
        let non_black = rgba
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|px| px[0] > 8 || px[1] > 8 || px[2] > 8)
            .count();
        let opaque = rgba.as_chunks::<4>().0.iter().filter(|px| px[3] >= 250).count();
        let mut png_rgba = rgba;
        for px in png_rgba.as_chunks_mut::<4>().0 {
            px[3] = 255;
        }
        write_png(
            self.out_dir.join(format!("{name}.png")),
            &Surface {
                width: w,
                height: h,
                rgba: png_rgba,
            },
        )?;
        self.shots.push(PageShot {
            name: name.to_string(),
            width: w,
            height: h,
            non_black,
            opaque_ratio: opaque as f64 / total_px.max(1) as f64,
        });
        Ok(())
    }

    fn write_report(self) -> Result<(), String> {
        if let Some(error) = &self.script_error {
            let _ = fs::write(self.out_dir.join("error.txt"), error);
            return Err(error.clone());
        }
        let mut md = String::from("# macOS Visual Audit\n\n");
        md.push_str("| Page | Resolution | Non-black pixels | Opaque ratio |\n|---|---:|---:|---:|\n");
        let mut failures = Vec::new();
        for shot in &self.shots {
            let ratio = shot.non_black as f64 / f64::from(shot.width.max(1) * shot.height.max(1));
            if ratio < 0.05 {
                failures.push(format!("{} appears blank (non_black={})", shot.name, shot.non_black));
            }
            md.push_str(&format!(
                "| {} | {}×{} | {} | {:.3} |\n",
                shot.name, shot.width, shot.height, shot.non_black, shot.opaque_ratio
            ));
        }
        fs::write(self.out_dir.join("report.md"), &md).map_err(|e| format!("write report.md: {e}"))?;
        if failures.is_empty() {
            println!(
                "visual-audit PASS: {} page screenshots saved to {}",
                self.shots.len(),
                self.out_dir.display()
            );
            Ok(())
        } else {
            Err(format!("visual-audit failed: {}", failures.join("; ")))
        }
    }
}

fn read_screen_rgba(ctx: &GpuContext, engine: &Engine) -> Result<Vec<u8>, String> {
    let (_, w, h, texture) = engine
        .wgpu_renderer()
        .and_then(|r| r.screen_target())
        .ok_or_else(|| "engine has no GPU screen target".to_string())?;
    readback::dump_texture(ctx, texture, w, h).map_err(|e| format!("read screen_target: {e}"))
}

fn write_png(path: PathBuf, surface: &Surface) -> Result<(), String> {
    yu_render::core::png::write_png(&path, surface).map_err(|e| format!("write {}: {e}", path.display()))
}
