use std::collections::BTreeMap;

use yu_gfx::CompositorFrame;
use yu_gfx::Op;
use yu_gfx::PassTarget;
use yu_gfx::json;
use yu_render::core::RenderReport;

use crate::engine::Engine;
use crate::engine::FrameOpSummary;
use crate::engine::Renderer;
use crate::engine::vm_store_text;
impl Engine {
    pub(crate) fn write_vm_digest(&mut self, frame: u64) {
        if self.vm_digest.is_none() && self.vm_dump_dir.is_none() {
            return;
        }
        let dump_selected = self.vm_dump_dir.is_some()
            && (self.frame_dump_all || self.frame_dump_frames.as_ref().is_some_and(|set| set.contains(&frame)));
        if self.vm_digest.is_none() && !dump_selected {
            return;
        }
        let Some(vm) = self.vm.as_ref() else {
            return;
        };
        let store = vm.store();
        let slots = store.len();
        let text = vm_store_text(store);
        let tasks = self.task_positions();
        let mut tasks_json = String::from("[");
        for (index, (name, script, pc)) in tasks.iter().enumerate() {
            if index > 0 {
                tasks_json.push(',');
            }
            tasks_json.push('[');
            yu_vm::json::esc_str(&mut tasks_json, name);
            tasks_json.push_str(&format!(",{script},{pc}]"));
        }
        tasks_json.push(']');
        if let Some(file) = self.vm_digest.as_mut() {
            use std::io::Write;
            let digest = crate::sha::sha256_hex(text.as_bytes());
            let _ = writeln!(
                file,
                "{{\"frame\":{frame},\"slots\":{slots},\"digest\":\"{digest}\",\"tasks\":{tasks_json}}}"
            );
            let _ = file.flush();
        }
        if dump_selected {
            if let Some(dir) = &self.vm_dump_dir {
                let _ = std::fs::create_dir_all(dir);
                let _ = std::fs::write(dir.join(format!("vm_{frame:06}.tsv")), &text);
            }
        }
    }

    pub fn display_json(&self) -> Option<String> {
        self.last_frame.as_ref().map(json::to_display_json)
    }

    pub fn last_frame(&self) -> Option<&CompositorFrame> {
        self.last_frame.as_ref()
    }

    pub fn render_report(&self) -> Option<&RenderReport> {
        self.last_render.as_deref()
    }

    pub fn capture_ms(&self) -> f64 {
        self.last_capture_ms
    }

    pub fn gpu_resource_counts(&self) -> Option<(usize, usize, usize)> {
        match &self.renderer {
            Renderer::Wgpu { renderer, .. } => Some(renderer.resource_counts()),
            Renderer::Soft(_) => None,
        }
    }

    pub fn target_bytes(&self) -> Option<usize> {
        match &self.renderer {
            Renderer::Wgpu { renderer, .. } => Some(renderer.target_bytes()),
            Renderer::Soft(_) => None,
        }
    }

    pub fn frame_build_ms(&self) -> f64 {
        self.last_frame_build_ms
    }

    pub fn preload_ms(&self) -> f64 {
        self.last_preload_ms
    }

    pub fn preload_counts(&self) -> (u64, u64) {
        (self.last_preload_assets, self.last_preload_errors)
    }

    pub fn frame_op_summary(&self, top: usize) -> Option<FrameOpSummary> {
        let frame = self.last_frame.as_ref()?;
        let mut summary = FrameOpSummary::default();
        let mut targets: BTreeMap<String, usize> = BTreeMap::new();
        let mut screen_layers: Vec<String> = Vec::new();
        let mut image_chain: Vec<String> = Vec::new();
        let mut copy_chain: Vec<String> = Vec::new();
        let mut image_actions: BTreeMap<String, usize> = BTreeMap::new();

        let mut sprite_layers: Vec<String> = Vec::new();
        for layer in &frame.layers {
            let name = layer.id.display();
            if !name.contains("SPL") {
                continue;
            }
            let tex = match &layer.texture {
                yu_gfx::TextureRef::Asset(key) => format!("asset:{}", String::from_utf8_lossy(key)),
                yu_gfx::TextureRef::Snapshot(id) => format!("snap:{}", id.0),
                yu_gfx::TextureRef::SolidBlack1x1 => "solid1x1".to_string(),
                yu_gfx::TextureRef::Offscreen(id) => format!("off:{}", id.display()),
                yu_gfx::TextureRef::Movie { frame, .. } => format!("movie:{frame}"),
                yu_gfx::TextureRef::None => "none".to_string(),
            };
            sprite_layers.push(format!(
                "{name} a={} vis={} xy=({:.1},{:.1}) tex={} fill={:?} size={:?}",
                layer.alpha,
                layer.visible,
                layer.transform.x,
                layer.transform.y,
                tex,
                layer.fill.map(|p| (p[0], p[1], p[2], p[3])),
                layer.image_size().map(|s| (s.width, s.height)),
            ));
        }
        for pass in &frame.passes {
            let on_screen = matches!(&pass.target, PassTarget::Screen);
            match &pass.target {
                PassTarget::Screen => summary.screen_passes += 1,
                PassTarget::Offscreen(_) => summary.offscreen_passes += 1,
                PassTarget::Texture(_) => summary.texture_passes += 1,
            }
            for op in &pass.ops {
                let target = match op {
                    Op::Layer(layer) => {
                        summary.layer_ops += 1;
                        if on_screen {
                            let tex = match &layer.texture {
                                yu_gfx::TextureRef::Asset(key) => {
                                    format!("asset:{}", String::from_utf8_lossy(key))
                                }
                                yu_gfx::TextureRef::Snapshot(id) => format!("snap:{}", id.0),
                                yu_gfx::TextureRef::SolidBlack1x1 => "solid1x1".to_string(),
                                yu_gfx::TextureRef::Offscreen(id) => {
                                    format!("off:{}", id.display())
                                }
                                yu_gfx::TextureRef::Movie { frame, .. } => {
                                    format!("movie:{frame}")
                                }
                                yu_gfx::TextureRef::None => "none".to_string(),
                            };
                            screen_layers.push(format!(
                                "{}@{}[{}]{} xy=({:.1},{:.1}) size={:?}",
                                layer.id.display(),
                                layer.alpha,
                                tex,
                                if layer.fill.is_some() { "+fill" } else { "" },
                                layer.transform.x,
                                layer.transform.y,
                                layer.image_size().map(|s| (s.width, s.height))
                            ));
                        }
                        layer.id.display()
                    }
                    Op::Group(group) => {
                        summary.group_ops += 1;
                        group.layer.id.display()
                    }
                    Op::Transition(transition) => {
                        summary.transition_ops += 1;
                        summary.transition_chain.push(format!(
                            "{} from={:?} to={:?} fade={:.1} t={} ta={} tid={} from_layer={:?} to_layer={:?}",
                            transition.layer.id.display(),
                            transition.from,
                            transition.to,
                            transition.fade,
                            transition.t,
                            transition.ta,
                            transition
                                .tid
                                .as_ref()
                                .map(|t| t.display())
                                .unwrap_or_else(|| "<none>".into()),
                            transition.from_layer.as_ref().map(|l| l.display()),
                            transition.to_layer.as_ref().map(|l| l.display()),
                        ));
                        transition.layer.id.display()
                    }
                    Op::Mask(mask) => {
                        summary.mask_ops += 1;
                        mask.layer.id.display()
                    }
                    Op::Copy(copy) => {
                        summary.copy_ops += 1;
                        copy_chain.push(format!("{:?}→{} {:?}", copy.source, copy.dest.display(), copy.kind));
                        copy.dest.display()
                    }
                    Op::Image(image) => {
                        summary.image_ops += 1;
                        *image_actions.entry(image.action.name().to_string()).or_insert(0) += 1;
                        image_chain.push(format!(
                            "{}→{}{}{}{}{}",
                            image.source.display(),
                            image
                                .target
                                .as_ref()
                                .map(|t| t.display())
                                .unwrap_or_else(|| "(in-place)".to_string()),
                            image.action.name(),
                            image
                                .source2
                                .as_ref()
                                .map(|t| format!(" ID2={}", t.display()))
                                .unwrap_or_default(),
                            image
                                .set
                                .as_ref()
                                .and_then(|v| v.as_int())
                                .map(|v| format!(" set={v}"))
                                .unwrap_or_default(),
                            match (image.sx, image.sy) {
                                (Some(w), Some(h)) => format!(" sx={w:.0} sy={h:.0}"),
                                (Some(w), None) => format!(" sx={w:.0}"),
                                (None, Some(h)) => format!(" sy={h:.0}"),
                                (None, None) => String::new(),
                            }
                            .to_string()
                                + &match (image.x, image.y, image.x2, image.y2) {
                                    (Some(x), Some(y), Some(x2), Some(y2)) => {
                                        format!(" x={x:.1} y={y:.1} x2={x2:.1} y2={y2:.1}")
                                    }
                                    _ => String::new(),
                                }
                        ));
                        image.target.as_ref().unwrap_or(&image.source).display()
                    }
                };
                *targets.entry(target).or_insert(0) += 1;
            }
        }
        let mut rows: Vec<(String, usize)> = targets.into_iter().collect();
        rows.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        rows.truncate(top);
        summary.top_targets = rows;
        summary.screen_layers = screen_layers;
        summary.image_chain = image_chain;
        summary.copy_chain = copy_chain;
        summary.sprite_layers = sprite_layers;
        let mut actions: Vec<(String, usize)> = image_actions.into_iter().collect();
        actions.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        summary.image_actions = actions;
        if let Some(state) = &self.state {
            let state = state.borrow();
            summary.image_log_len = state.images().len();
            summary.copy_log_len = state.copies().len();
            summary.layer_nodes = state.logical_layer_count();
        }
        summary.image_log_all = self
            .state
            .as_ref()
            .map(|state| {
                state
                    .borrow()
                    .images()
                    .iter()
                    .map(|op| {
                        format!(
                            "seq={} {}→{} {} set={:?} set2={:?} sx={:?} sy={:?} region=({:?},{:?},{:?},{:?}) status={:?}",
                            op.seq,
                            op.source.display(),
                            op.target
                                .as_ref()
                                .map(|t| t.display())
                                .unwrap_or_else(|| "(in-place)".into()),
                            op.action.name(),
                            op.set.as_ref().and_then(|v| v.as_int()),
                            op.set2.as_ref().and_then(|v| v.as_int()),
                            op.sx,
                            op.sy,
                            op.x,
                            op.y,
                            op.x2,
                            op.y2,
                            op.status
                        )
                    })
                    .collect()
            })
            .unwrap_or_default();
        Some(summary)
    }
}
