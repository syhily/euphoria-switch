use super::*;

impl TextComposer {
    pub fn compose_layer_layout_owned(
        &mut self,
        base: Texture,
        layout: &TextLayoutFrame,
    ) -> (Texture, TextPaintStats) {
        let mut out = base;
        let stats = self.paint_layout(&mut out.rgba, out.width, out.height, layout);
        (out, stats)
    }

    pub fn compose_layer(
        &mut self,
        base: &Texture,
        draws: &[TextDraw],
        layout: Option<&TextLayoutFrame>,
    ) -> (Option<Texture>, TextPaintStats) {
        self.compose_layer_assets(base, draws, layout, &BTreeMap::new())
    }

    pub fn compose_layer_assets(
        &mut self,
        base: &Texture,
        draws: &[TextDraw],
        layout: Option<&TextLayoutFrame>,
        images: &BTreeMap<Vec<u8>, Rc<Texture>>,
    ) -> (Option<Texture>, TextPaintStats) {
        let refs: Vec<&TextDraw> = draws.iter().collect();
        self.compose_layer_refs_assets(base, &refs, layout, images)
    }
}
