use std::rc::Rc;

use crate::frame::ColorSpace;
use crate::frame::CompositorFrame;
use crate::op::Op;
use crate::pass::Pass;
use crate::pass::PassTarget;
use crate::state::GfxState;
use crate::state::frame::FrameParts;
use crate::state::frame::ProbeCache;

impl GfxState {
    pub fn frame(&self) -> CompositorFrame {
        if let Some(overlay) = &self.movie_overlay {
            return self.movie_only_frame(overlay);
        }
        let mut f = CompositorFrame::new(self.frame, self.config.viewport);
        self.frame_header(&mut f);

        let mut parts = FrameParts {
            text_layout: self.text_layout_now(),
            text_draws: self.text_draws_now(),
            subtitle_layer: self.subtitle_overlay.as_ref().map(Self::subtitle_layer_arc),
            ..FrameParts::default()
        };
        self.plan_snapshots(&mut parts);
        self.plan_copies(&mut parts, &mut f);
        self.collect_readers(&mut parts);
        self.plan_image_ops(&mut parts);
        self.plan_screen_snapshot_copies(&mut parts);

        let mut passes = Vec::new();
        let mut texture_ops = std::mem::take(&mut parts.texture_ops);
        texture_ops.sort_unstable_by_key(|(seq, _)| *seq);
        for (_, op) in texture_ops {
            let target = match &op {
                Op::Copy(c) => c.dest.clone(),
                Op::Image(i) => i.target.clone().unwrap_or_else(|| i.source.clone()),
                _ => unreachable!("texture ops are copy/image"),
            };
            passes.push(Pass {
                target: PassTarget::Texture(target),
                ops: vec![op],
                clear: None,
            });
        }
        self.build_screen_passes(&mut parts, &mut passes);
        f.passes = passes;

        self.collect_active_layers(&mut parts, &f);
        self.project_layers(&mut parts, &mut f);
        self.project_text(&parts, &mut f);
        self.project_diagnostics(&mut f);

        f.frozen_pixels.extend(
            self.frozen_pixels
                .iter()
                .map(|(&id, version)| (id, version.surface.clone())),
        );
        f.screen_snapshots = self.screen_snapshots.clone();

        self.last_screen_key.set(Some(self.cached_screen_contract_key()));
        f
    }

    fn frame_header(&self, f: &mut CompositorFrame) {
        f.dx_mode = self.config.dx_mode;
        f.clear = self.config.clear;
        f.filter = self.config.filter;

        f.image_probe_order.clone_from(&self.config.image_probe_order);
        f.color_space = ColorSpace::GammaEncodedSrgb8;
        f.image_prefixes.extend(
            self.baked_images
                .borrow()
                .iter()
                .filter_map(|(id, (texture, alpha, seq))| {
                    let layer = &self.nodes.get(id)?.layer;
                    (&layer.texture == texture && layer.alpha == *alpha).then(|| (id.clone(), *seq))
                }),
        );
    }

    fn build_screen_passes<'a>(&'a self, parts: &mut FrameParts<'a>, passes: &mut Vec<Pass>) {
        let mut scratch = std::mem::take(&mut *self.tree_scratch.borrow_mut());
        {
            let tree = crate::state::frame::tree::FrameTree::build(self, &mut scratch);
            self.emit_screen_passes_with_tree(&tree, passes, &mut parts.probe, parts.subtitle_layer.clone());
        }
        *self.tree_scratch.borrow_mut() = scratch;
    }

    fn emit_screen_passes_with_tree<'a>(
        &'a self,
        tree: &crate::state::frame::tree::FrameTree<'a, '_>,
        passes: &mut Vec<Pass>,
        probe: &mut ProbeCache<'a>,
        subtitle_layer: Option<Rc<crate::layer::Layer>>,
    ) {
        let mut emitted_groups = Vec::new();
        let produced = self.surface_producers();
        tree.build_group_passes(passes, &mut emitted_groups, &produced, probe);

        let mut screen_ops = Vec::new();
        if self.windows.get(&0).is_none_or(|w| w.visible) {
            let main = self
                .windows
                .get(&0)
                .and_then(|w| w.layer_set.as_ref())
                .unwrap_or(&self.config.main_layer_set);
            if let Some(main_idx) = tree.index_of(main) {
                if tree.node_at(main_idx).layer.is_group() {
                    tree.emit_children_ops(main_idx, &mut screen_ops, &emitted_groups, &produced, probe);
                } else {
                    tree.emit_node_ops(main_idx, &mut screen_ops, &emitted_groups, &produced, probe);
                }
            }
        }

        if let Some(sub_layer) = &subtitle_layer {
            screen_ops.push(Op::Layer(Rc::clone(sub_layer)));
        }
        passes.push(Pass {
            target: PassTarget::Screen,
            ops: screen_ops,
            clear: Some(self.config.clear),
        });
    }
}
