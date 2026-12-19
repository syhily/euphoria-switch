use yu_format::Codec;
use yu_gfx::GfxState;
use yu_gfx::ParamTable;
use yu_model::value::Value;
use yu_render::core::RenderReport;
use yu_render::soft::TextureStore;
use yu_vfs::MemSource;

use crate::arg;
use crate::call;
use crate::matrix::Model;
use crate::matrix::Step;
use crate::matrix::Step::AffinePicture;
use crate::matrix::Step::Child;
use crate::matrix::Step::GroupAlpha;
use crate::matrix::Step::GroupCopy;
use crate::matrix::Step::GroupTransition;
use crate::matrix::Step::Mode;
use crate::matrix::Step::NestedImage;
use crate::matrix::Step::Picture;
use crate::matrix::Step::PlaceGroup;
use crate::matrix::Step::Transition;
use crate::matrix::step_event::event;

pub(super) fn ensure_group(
    gfx: &mut GfxState,
    table: &ParamTable,
    frame: u64,
    name: &[u8],
    size: (usize, usize),
) -> bool {
    let path = yu_gfx::path::normalize(name, None, true).path;
    if gfx.layer(&path).is_some() {
        return false;
    }
    gfx.on_event(
        &(call(
            frame,
            "CG",
            vec![
                arg(table, "CG", "ID", Value::Str(name.to_vec())),
                arg(table, "CG", "Z", Value::Int(0)),
                arg(table, "CG", "SX", Value::Int(size.0 as i64)),
                arg(table, "CG", "SY", Value::Int(size.1 as i64)),
            ],
        )),
    );
    true
}

pub(super) fn prepare_step(
    gfx: &mut GfxState,
    table: &ParamTable,
    frame: u64,
    size: (usize, usize),
    step: Step,
    model: Option<&mut Model>,
) {
    let mut created = false;
    match step {
        Child(..) | Picture { screen: false, .. } => {
            created |= ensure_group(gfx, table, frame, b"panel/", size);
        }
        NestedImage(false, ..) => {
            created |= ensure_group(gfx, table, frame, b"panel/", size);
            created |= ensure_group(gfx, table, frame, b"panel/sub/", (2, 2));
        }
        NestedImage(true, ..) | PlaceGroup(true, ..) => {
            created |= ensure_group(gfx, table, frame, b"sub/", (2, 2));
        }
        PlaceGroup(false, ..) | GroupCopy(..) => {
            created |= ensure_group(gfx, table, frame, b"panel/", size);
        }
        Mode(false, ..) | AffinePicture(false, ..) | GroupAlpha(false, ..) | GroupTransition(false, ..) => {
            created |= ensure_group(gfx, table, frame, b"panel/", size);
            created |= ensure_group(gfx, table, frame, b"panel/sub/", (2, 2));
        }
        Mode(true, ..) | AffinePicture(true, ..) | GroupAlpha(true, ..) => {
            created |= ensure_group(gfx, table, frame, b"sub/", (2, 2));
        }
        Transition(false, ..) => {
            created |= ensure_group(gfx, table, frame, b"panel/", size);
        }
        _ => {}
    }
    if created && let Some(model) = model {
        model.flush_ea();
    }
}

pub(super) fn send_step(gfx: &mut GfxState, table: &ParamTable, frame: u64, size: (usize, usize), step: Step) {
    prepare_step(gfx, table, frame, size, step, None);
    gfx.on_event(&(event(table, frame, step)));
}

pub(super) fn send_step_model(
    gfx: &mut GfxState,
    table: &ParamTable,
    frame: u64,
    size: (usize, usize),
    model: &mut Model,
    step: Step,
) {
    prepare_step(gfx, table, frame, size, step, Some(model));
    gfx.on_event(&(event(table, frame, step)));
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Failure {
    Unsupported(u32),
    Skipped(u32),
    History(usize),
    Missing(usize),
    Dimensions(usize, (usize, usize), (usize, usize)),
    Visibility(usize),
    MaskBinding(usize),
    Pixel {
        layer: usize,
        offset: usize,
        got: Option<u8>,
        expected: Option<u8>,
    },
    StaticFrame,
    RenderError,
}

pub(super) fn compare(layer: usize, got: &[u8], expected: &[u8]) -> Result<(), Failure> {
    if got != expected {
        let offset = got
            .iter()
            .zip(expected)
            .position(|(a, b)| a != b)
            .unwrap_or_else(|| got.len().min(expected.len()));
        return Err(Failure::Pixel {
            layer,
            offset,
            got: got.get(offset).copied(),
            expected: expected.get(offset).copied(),
        });
    }
    Ok(())
}

pub(super) fn check_state(gfx: &GfxState) -> Result<(), Failure> {
    let unsupported = gfx
        .diagnostics()
        .iter()
        .filter(|d| !matches!(d.severity, "Info" | "Verbose"))
        .map(|d| d.count)
        .sum();
    if unsupported != 0 {
        return Err(Failure::Unsupported(unsupported));
    }
    check_history(gfx.images().len() + gfx.copies().len() + gfx.screen_snapshot_requests() as usize)
}

pub(super) fn check_history(history: usize) -> Result<(), Failure> {
    if history != 0 {
        return Err(Failure::History(history));
    }
    Ok(())
}

pub(super) fn check_report(report: &RenderReport) -> Result<(), Failure> {
    let skipped = report.skipped_ops_total + report.skipped_text as u32;
    if skipped > 0 {
        return Err(Failure::Skipped(skipped));
    }
    if !report.failed_targets.is_empty()
        || !report.missing_assets.is_empty()
        || report.text_missing > 0
        || !report.text_diags.is_empty()
    {
        return Err(Failure::RenderError);
    }
    Ok(())
}

pub(super) fn empty_store() -> TextureStore {
    TextureStore::new(Box::new(MemSource::new(Codec::Cp932)), Codec::Cp932, Vec::new())
}
