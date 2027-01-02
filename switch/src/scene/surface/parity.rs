use std::cell::RefCell;
use std::rc::Rc;

use yu_gfx::layer::SizeU32;
use yu_model::event::VmEvent;
use yu_model::value::Value;
use yu_render::core::TextComposer;
use yu_render::wgpu::GpuContext;

use crate::scene::surface::COLOURS;
use crate::scene::surface::Checkpoint;
use crate::scene::surface::Scene;
use crate::scene::surface::same_pixels;
use crate::scene::surface::switch_tuning;
use crate::scene::surface::text;

pub(super) fn parity(ctx: &GpuContext, checkpoint: Checkpoint<'_>) -> Result<(), String> {
    let mut cpu = Scene::cpu(ctx, 64, 64)?;
    let mut gpu = Scene::gpu(ctx, 64, 64)?;
    for scene in [&mut cpu, &mut gpu] {
        scene.publish(b"a", 64, 64);
        scene.publish(b"b", 64, 64);
        scene.publish(b"out", 64, 64);
        scene.event(&VmEvent::FrameStart { frame: 1 });
        scene.cg(1, "A", "a", 0, None);
        scene.cg(1, "B", "b", 1, None);
        scene.cg(1, "OUT", "out", 2, None);
        scene.cg(1, "C", "", 3, Some(SizeU32 { width: 64, height: 64 }));
        scene.cg(1, "D", "", 4, Some(SizeU32 { width: 32, height: 32 }));
        scene.cg(1, "E", "", 5, Some(SizeU32 { width: 32, height: 32 }));
        scene.cg(1, "F", "", 6, Some(SizeU32 { width: 32, height: 32 }));
        scene.cg(1, "H", "", 8, Some(SizeU32 { width: 64, height: 64 }));
        scene.cg(1, "S", "", 9, None);
        scene.paint(1, "C", COLOURS[1], SizeU32 { width: 64, height: 64 });
        scene.call(
            1,
            "CGACT",
            &[("ID", text("C")), ("TRIM", Value::Int(1)), ("SET", Value::Int(15))],
        );
        scene.call(
            1,
            "CGACT",
            &[("ID", text("A")), ("ID2", text("B")), ("MERGE", Value::Int(1))],
        );
        scene.call(1, "CGACT", &[("ID", text("B")), ("REVERSE", Value::Int(1))]);
        scene.call(
            1,
            "CGACT",
            &[
                ("ID", text("A")),
                ("ID2", text("D")),
                ("SIZE", Value::Int(1)),
                ("SX", Value::Int(32)),
                ("SY", Value::Int(32)),
            ],
        );
        scene.call(
            1,
            "CGACT",
            &[
                ("ID", text("A")),
                ("ID2", text("E")),
                ("RESIZE", Value::Int(1)),
                ("X", Value::Int(8)),
                ("Y", Value::Int(8)),
                ("X2", Value::Int(39)),
                ("Y2", Value::Int(39)),
            ],
        );
        scene.call(
            1,
            "CGACT",
            &[
                ("ID", text("A")),
                ("ID2", text("F")),
                ("COPY2", Value::Int(1)),
                ("X", Value::Int(4)),
                ("Y", Value::Int(4)),
                ("X2", Value::Int(35)),
                ("Y2", Value::Int(35)),
            ],
        );
        scene.call(
            1,
            "CGACT",
            &[
                ("ID", text("A")),
                ("ID2", text("B")),
                ("ID3", text("H")),
                ("TRANSITION", Value::Int(1)),
                ("SET", Value::Int(100)),
            ],
        );
        scene.call(
            1,
            "CGACT",
            &[("ID", text(":/W0/")), ("ID2", text("S")), ("COPY2", Value::Int(1))],
        );
        scene.event(&VmEvent::FrameEnd { frame: 1 });
    }
    let sink = gpu.sink_stats();
    checkpoint(&format!(
        "sink executed={} flushes={} readbacks={} upload_bytes={} readback_us={}",
        sink.executed, sink.flushes, sink.readbacks, sink.upload_bytes, sink.readback_us
    ));
    gpu.check_sink("parity")?;
    if sink.executed == 0 {
        return Err("the sink executed nothing on this device".into());
    }
    for (name, label) in [
        ("C", "RECTPAINT3+TRIM"),
        ("B", "MERGE+REVERSE"),
        ("D", "SIZE"),
        ("E", "RESIZE"),
        ("F", "COPY2 region"),
        ("H", "TRANSITION"),
        ("S", "COPY2 :/W0/"),
    ] {
        same_pixels(&mut cpu, &mut gpu, name, label, checkpoint)?;
    }
    cpu.state.borrow_mut().pointer_state.set_pointer(10, 10);
    gpu.state.borrow_mut().pointer_state.set_pointer(10, 10);
    let cpu_colour = cpu.on_mouse("D")?;
    let gpu_colour = gpu.on_mouse("D")?;
    checkpoint(&format!("CGINFO ONMOUSE cpu={cpu_colour:?} gpu={gpu_colour:?}"));
    if cpu_colour != gpu_colour {
        return Err("CGINFO ONMOUSE read a different pixel through the sink".into());
    }
    Ok(())
}

pub(super) fn text_parity(ctx: &GpuContext, checkpoint: Checkpoint<'_>) -> Result<(), String> {
    let font = crate::host_fonts().into_iter().next().ok_or("the host ships no font")?;
    let family = yu_font::FontSource::from_bytes((*font).clone())
        .map_err(|diag| diag.to_string())?
        .catalog()[0]
        .name
        .clone();
    let composer = Rc::new(RefCell::new(TextComposer::with_tuning(switch_tuning())));
    {
        let mut composer = composer.borrow_mut();
        composer.add_font_bytes(&[font]);
        composer.set_default_font(Some(family));
    }
    let mut cpu = Scene::cpu_with_text(ctx, 64, 64, Rc::clone(&composer))?;
    let mut gpu = Scene::gpu_with_text(ctx, 64, 64, Rc::clone(&composer))?;
    for scene in [&mut cpu, &mut gpu] {
        scene.event(&VmEvent::FrameStart { frame: 1 });
        scene.cg(1, "T", "", 0, Some(SizeU32 { width: 64, height: 64 }));
        scene.paint(1, "T", COLOURS[2], SizeU32 { width: 64, height: 64 });
    }
    let before = gpu.sink_stats().executed;
    for scene in [&mut cpu, &mut gpu] {
        scene.call(
            1,
            "CGACT",
            &[
                ("ID", text("T")),
                ("TEXT", Value::Int(1)),
                ("SETSTR", Value::Str(b"AB".to_vec())),
                ("X", Value::Int(8)),
                ("Y", Value::Int(8)),
            ],
        );
    }
    let executed = gpu.sink_stats().executed.saturating_sub(before);
    gpu.check_sink("text parity")?;
    checkpoint(&format!("CGACT[TEXT]: sink executed {executed} for the command"));
    if executed != 1 {
        return Err("CGACT[TEXT] did not run on the gpu sink".into());
    }
    same_pixels(&mut cpu, &mut gpu, "T", "CGACT[TEXT]", checkpoint)
}
