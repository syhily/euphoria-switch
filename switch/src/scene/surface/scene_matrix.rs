use yu_gfx::layer::SizeU32;
use yu_model::value::Value;
use yu_render::wgpu::GpuContext;

use crate::scene::surface::COLOURS;
use crate::scene::surface::Checkpoint;
use crate::scene::surface::Scene;
use crate::scene::surface::layer;
use crate::scene::surface::summary;
use crate::scene::surface::text;

pub(super) fn scene_matrix(ctx: &GpuContext, checkpoint: Checkpoint<'_>) -> Result<(), String> {
    for (width, height) in [(1280u32, 720u32), (1920, 1080)] {
        let full = SizeU32 { width, height };
        for scene_name in ["dialogue", "menu", "transition", "cg-switch"] {
            let mut scene = Scene::gpu(ctx, width, height)?;
            let art: Vec<u8> = (0..width * height * 4).map(|index| (index % 251) as u8).collect();
            scene.publish(b"full", width, height);
            scene.publish(b"band", 640, 120);
            scene.publish(b"tile", 160, 90);
            scene.publish(b"thumb", 256, 144);
            let mut samples = Vec::new();
            let ticks = if scene_name == "transition" { 60 } else { 300 };
            for tick in 0..ticks {
                let frame = tick + 2;
                let sample = scene.tick(frame, |scene| match scene_name {
                    "dialogue" => {
                        if tick == 0 {
                            scene.cg(frame, "PAGE", "full", 0, None);
                            scene.cg(frame, "TEXT", "band", 1, None);
                        }
                        scene.paint(
                            frame,
                            "TEXT",
                            COLOURS[(tick % 4) as usize] + tick as i64 % 100,
                            SizeU32 {
                                width: 640,
                                height: 120,
                            },
                        );
                        if tick % 7 == 0 {
                            scene.call(
                                frame,
                                "CGACT",
                                &[
                                    ("ID", text("TEXT")),
                                    ("ID2", text("PAGE")),
                                    ("COPY2", Value::Int(1)),
                                    ("X", Value::Int(32)),
                                    ("Y", Value::Int(480)),
                                    ("X2", Value::Int(600)),
                                    ("Y2", Value::Int(560)),
                                ],
                            );
                        }
                    }
                    "menu" => {
                        if tick == 0 {
                            for index in 0..20u64 {
                                scene.cg(frame, &format!("M{index}"), "tile", index as i64, None);
                            }
                        }
                        for index in [tick % 20, (tick + 7) % 20] {
                            scene.paint(
                                frame,
                                &format!("M{index}"),
                                COLOURS[(tick % 4) as usize] + index as i64,
                                SizeU32 { width: 160, height: 90 },
                            );
                        }
                    }
                    "transition" => {
                        if tick == 0 {
                            scene.cg(frame, "FROM", "full", 0, None);
                            scene.cg(frame, "TO", "full", 1, None);
                            scene.cg(frame, "OUT", "full", 2, None);
                        }
                        scene.call(
                            frame,
                            "CGACT",
                            &[
                                ("ID", text("FROM")),
                                ("ID2", text("TO")),
                                ("ID3", text("OUT")),
                                ("TRANSITION", Value::Int(1)),
                                ("SET", Value::Int((tick % 256) as i64)),
                            ],
                        );
                    }
                    _ => {
                        if tick % 30 == 0 {
                            let id = layer("CG");
                            scene.state.borrow_mut().install_captured(&id, full, art.clone());
                            scene.cg(frame, "THUMB", "thumb", 1, None);
                        }
                        scene.call(
                            frame,
                            "CGACT",
                            &[
                                ("ID", text("CG")),
                                ("ID2", text("THUMB")),
                                ("COPY2", Value::Int(1)),
                                ("X", Value::Int(64)),
                                ("Y", Value::Int(64)),
                                ("X2", Value::Int(320)),
                                ("Y2", Value::Int(208)),
                            ],
                        );
                    }
                })?;
                samples.push(sample);
            }
            scene.check_sink("scene matrix")?;
            let first = samples[0];
            let last = samples[samples.len() - 1];
            let executed = last.executed.saturating_sub(first.executed);
            let versions = last.versions.saturating_sub(first.versions);
            checkpoint(&format!("{scene_name} {width}x{height}: {}", summary(&samples)));
            if versions == 0 {
                return Err(format!("{scene_name}: no versions were published"));
            }
            if executed == 0 && scene_name != "transition" {
                return Err(format!(
                    "{scene_name}: the sink executed nothing; every command fell back to the CPU kernel"
                ));
            }
        }
    }
    Ok(())
}
