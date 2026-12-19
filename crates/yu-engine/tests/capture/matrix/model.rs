use super::fixtures::PanelChild;
use super::fixtures::bitmap_fixture;
use super::fixtures::clamp_region;
use super::fixtures::decoded_bitmap_fixture;
use super::fixtures::fixture;
use super::fixtures::reference_scale;
use super::fixtures::reference_size4;
use super::fixtures::reference_tint;
use super::*;

impl Model {
    pub(super) fn new((w, h): (usize, usize), seed: u64) -> Self {
        Self {
            w,
            h,
            asset_seeds: [seed; 4],
            layers: Default::default(),
            sizes: [(w, h); 4],
            scale_bases: Default::default(),
            visible: [true; 4],
            pending_visible: [false; 4],
            pending_visible_dirty: [false; 4],
            alpha: [256; 4],
            pending_alpha: [0; 4],
            pending_alpha_dirty: [false; 4],
            children: [None; 2],
            tile: None,
            nested: None,
            scale: (1, 1),
            linear: false,
            group_alpha: 256,
            mode: 0,
            cropped: false,
            transition: None,
            mask: None,
            screen_group: None,
            z: [0; 4],
            created: [0; 4],
            pos: [(0, 0); 4],
            alpha_aware: [false; 4],
            asset_alpha: [None; 4],
            clock: 0,
            group_created: 0,
            bitmap: None,
            pending_bitmap: None,
            tinted: false,
        }
    }

    pub(super) fn flush_ea(&mut self) {
        for i in 0..4 {
            if self.pending_visible_dirty[i] {
                self.visible[i] = self.pending_visible[i];
                self.pending_visible_dirty[i] = false;
            }
            if self.pending_alpha_dirty[i] {
                self.alpha[i] = self.pending_alpha[i];
                self.pending_alpha_dirty[i] = false;
            }
        }
    }

    pub(super) fn execute(&mut self, step: Step) -> Option<()> {
        let (w, h) = (self.w, self.h);
        if matches!(step, GroupCopy(..) | ScreenCopy(_) | ScreenCopyRegion(..)) {
            self.flush_ea();
        }
        match step {
            ColdBitmapAtlas(rgb) => {
                self.pending_bitmap = Some(rgb);
                self.bitmap = None;
                self.tinted = false;
            }
            ColdFullCopy(i, attrs) => self.execute(ColdCellCopy(i, attrs, [0, 0, 1, 1]))?,
            ColdCellCopy(i, attrs, rect) => {
                self.born(i);
                self.alpha_aware[i] = true;
                let sheet = decoded_bitmap_fixture(self.pending_bitmap.take()?);
                let [left, top, right, bottom] = clamp_region(rect, 2, 2);
                let size = ((right - left + 1).max(0) as usize, (bottom - top + 1).max(0) as usize);
                let mut out = vec![[0; 4]; size.0 * size.1];
                for (index, pixel) in sheet.into_iter().enumerate() {
                    let (x, y) = ((index % 2) as i64, (index / 2) as i64);
                    if (left..=right).contains(&x) && (top..=bottom).contains(&y) {
                        out[(y - top) as usize * size.0 + (x - left) as usize] = pixel;
                    }
                }
                self.bitmap = Some(sheet);
                if attrs || self.layers[i].is_none() {
                    self.alpha[i] = 256;
                    self.visible[i] = true;
                }
                self.layers[i] = Some(out.concat());
                self.sizes[i] = size;
            }
            BitmapAtlas(rgb) => {
                self.pending_bitmap = None;
                self.bitmap = Some(bitmap_fixture(rgb));
                self.tinted = false;
            }
            BitmapTint(gain) => {
                if self.tinted {
                    return None;
                }
                if let Some(rgb) = self.pending_bitmap.take() {
                    self.bitmap = Some(decoded_bitmap_fixture(rgb));
                }
                reference_tint(self.bitmap.as_mut()?.as_flattened_mut(), gain);
                self.tinted = true;
            }
            CellTint(i, gain) => {
                if self.layers[0].is_none() {
                    self.asset_seeds[0] = !u64::from(gain);
                }
                reference_tint(self.layers[i].as_mut()?, gain);
            }
            CellDraw(src, dst, second, x, y) if self.alpha[src] < 256 || self.alpha[dst] < 256 => {
                self.merge(src, dst, second, x, y)?;
            }
            BitmapDraw(i, x, y, _) | CellDraw(_, i, _, x, y) => {
                if self.alpha[i] != 256 {
                    return None;
                }
                let (pixels, stride, dst) = match step {
                    CellDraw(src, ..) if src != i && self.alpha[src] == 256 => {
                        let [input, output] = self.layers.get_disjoint_mut([src, i]).ok()?;
                        (input.as_deref()?, self.sizes[src].0, output.as_mut()?)
                    }
                    BitmapDraw(..) if self.tinted => {
                        (self.bitmap.as_ref()?.as_flattened(), 2, self.layers[i].as_mut()?)
                    }
                    _ => return None,
                };
                let (width, height) = self.sizes[i];
                let source_height = pixels.len() / (stride * 4);
                if x + stride as i64 <= width as i64 && y + source_height as i64 <= height as i64 {
                    for (n, pixel) in pixels.chunks_exact(4).enumerate() {
                        let (dx, dy) = (x + (n % stride) as i64, y + (n / stride) as i64);
                        if !(0..width as i64).contains(&dx) || !(0..height as i64).contains(&dy) {
                            continue;
                        }
                        let offset = (dy as usize * width + dx as usize) * 4;
                        let alpha = f64::from(pixel[3]) / 255.0;
                        for c in 0..3 {
                            let old = f64::from(dst[offset + c]);
                            dst[offset + c] = (old + (f64::from(pixel[c]) - old) * alpha).round() as u8;
                        }
                        dst[offset + 3] =
                            pixel[3] + (u16::from(dst[offset + 3]) * u16::from(255 - pixel[3]) / 255) as u8;
                    }
                }
            }
            BitmapEnd => {
                if self.pending_bitmap.take().is_none() {
                    self.bitmap.take()?;
                }
                self.tinted = false;
            }
            Picture { screen, rgb, x, y, z } => {
                self.cropped = false;
                let pixels = bitmap_fixture(rgb);
                if screen {
                    self.born(1);
                    self.z[1] = z;
                    self.pos[1] = (x, y);
                    self.alpha_aware[1] = true;
                    self.asset_alpha[1] = Some(true);
                    self.tile = Some((x, y));
                    self.layers[1] = Some(pixels.concat());
                    self.sizes[1] = (2, 2);
                    self.visible[1] = true;
                    self.alpha[1] = 256;
                } else {
                    self.children[1] = Some(PanelChild {
                        x,
                        y,
                        z,
                        nested: false,
                        alpha_aware: true,
                        visible: true,
                        size: (2, 2),
                        pixels: Some(pixels),
                    });
                }
            }
            FreezePicture(screen, rect) => {
                if screen {
                    self.cropped = true;
                    self.execute(Copy(1, 1, false, rect))?;
                } else {
                    let child = self.children[1].as_mut()?;
                    let input = child.pixels?;
                    let old_size = child.size;
                    let [left, top, right, bottom] = clamp_region(
                        rect.unwrap_or([0, 0, old_size.0 as i64 - 1, old_size.1 as i64 - 1]),
                        old_size.0,
                        old_size.1,
                    );
                    let size = ((right - left + 1).max(0) as usize, (bottom - top + 1).max(0) as usize);
                    let mut pixels = [[0; 4]; 4];
                    for y in top..=bottom {
                        for x in left..=right {
                            let source = (y as usize * old_size.0 + x as usize) as usize;
                            let dest = (y - top) as usize * size.0 + (x - left) as usize;
                            pixels[dest] = input[source];
                        }
                    }
                    child.size = size;
                    child.pixels = Some(pixels);
                }
            }
            ShowPicture(screen, show) => {
                if screen {
                    self.execute(Show(1, show))?;
                } else {
                    self.children[1].as_mut()?.visible = show;
                }
            }
            TintPicture(screen, gain) => {
                if screen {
                    self.execute(CellTint(1, gain))?;
                } else {
                    let child = self.children[1].as_mut()?;
                    reference_tint(child.pixels.as_mut()?.as_flattened_mut(), gain);
                }
            }
            NestedImage(screen, rgb, x, y) => {
                let mut pixels = [[0; 4]; 4];
                let image = bitmap_fixture(rgb);
                let mut mm3 = [0; 4];
                for j in 0..2i64 {
                    let row = y + j;
                    if !(0..2).contains(&row) {
                        continue;
                    }
                    let columns: Vec<usize> = (0..2i64)
                        .filter(|i| (0..2).contains(&(x + *i)))
                        .map(|i| i as usize)
                        .collect();
                    let Some(&first) = columns.first() else {
                        continue;
                    };
                    let left = (x + first as i64) as usize;
                    let mut job =
                        blend::Job::new(0, 256, true, (row as usize * 2 + left) * 4, columns.len()).with_mm3(mm3);
                    for (n, &i) in columns.iter().enumerate() {
                        let at = row as usize * 2 + left + n;
                        pixels[at] = job.blend(pixels[at], image[(j * 2 + i as i64) as usize]);
                    }
                    mm3 = job.mm3();
                }
                self.nested = Some((screen, pixels));
            }
            Mode(screen, mode) => {
                if screen {
                    self.layers[1].as_ref()?;
                } else if self.nested?.0 {
                    return None;
                }
                self.mode = mode;
            }
            AffinePicture(screen, x, y) => {
                self.scale = (x, y);
                if screen {
                    self.layers[1].as_ref()?;
                } else if self.nested?.0 {
                    return None;
                }
            }
            GroupAlpha(screen, alpha) => {
                if self.nested?.0 != screen {
                    return None;
                }
                self.group_alpha = alpha;
            }
            PlaceGroup(screen, x, y, z, visible) => {
                if screen && self.screen_group.is_none() {
                    self.group_created = self.clock;
                    self.clock += 1;
                }
                self.group_alpha = 256;
                let (target, pixels) = self.nested?;
                if target != screen {
                    return None;
                }
                let child = Some(PanelChild {
                    x,
                    y,
                    z,
                    nested: true,
                    alpha_aware: false,
                    visible,
                    size: (2, 2),
                    pixels: Some(pixels),
                });
                if screen {
                    self.screen_group = child;
                } else {
                    self.children[1] = child;
                }
            }
            DropNested => {
                self.screen_group.take()?;
                self.nested = None;
            }
            TransitionMask(rgb) => {
                self.born(2);
                self.asset_alpha[2] = Some(false);
                self.layers[2] = Some(bitmap_fixture(rgb).concat());
                self.sizes[2] = (2, 2);
                self.visible[2] = true;
                self.pending_visible[2] = false;
                self.pending_visible_dirty[2] = true;
                self.alpha[2] = 256;
                self.mask = Some(bitmap_fixture(rgb));
            }
            Transition(_, t, ta) | GroupTransition(_, t, ta) => self.transition = Some((t, ta)),
            ScreenTile(x, y) => {
                self.born(1);
                self.z[1] = 1;
                self.pos[1] = (x, y);
                self.alpha_aware[1] = false;
                self.cropped = false;
                self.tile = Some((x, y));
                let mut pixels = [0, 0, 0, 255].repeat(4);
                pixels[..4].copy_from_slice(&[128, 128, 128, 0]);
                self.layers[1] = Some(pixels);
                self.sizes[1] = (2, 2);
                self.visible[1] = true;
                self.alpha[1] = 256;
            }
            ScreenCopy(_) | ScreenCopyRegion(..) => {
                self.born_by_cgact(3);
                self.alpha_aware[3] = false;
                self.asset_alpha[3] = None;
                let mut pixels = self.compose_screen()?;
                if let ScreenCopyRegion(_, rect) = step {
                    let [left, top, right, bottom] = clamp_region(rect, w, h);
                    let width = (right - left + 1) as usize;
                    let height = (bottom - top + 1) as usize;
                    let mut cropped = Vec::with_capacity(width * height * 4);
                    for y in top..=bottom {
                        let start = ((y as usize * w) + left as usize) * 4;
                        cropped.extend_from_slice(&pixels[start..start + width * 4]);
                    }
                    pixels = cropped;
                    self.sizes[3] = (width, height);
                } else {
                    self.sizes[3] = (w, h);
                }
                self.layers[3] = Some(pixels);
                self.visible[3] = true;
                self.alpha[3] = 256;
            }
            Text(i, glyph, x, y) => {
                let pixels = self.layers[i].as_mut()?;
                let (width, height) = self.sizes[i];
                let x = x.clamp(0, width as i64 - 1);
                let y = y.clamp(0, height as i64 - 1);
                if x + 2 <= width as i64 && y + 2 <= height as i64 {
                    for (n, dst) in pixels.chunks_exact_mut(4).enumerate() {
                        let dx = (n % width) as i64 - x;
                        let dy = (n / width) as i64 - y;
                        let color = match (dx, dy) {
                            (0, 0) | (1, 1) => [glyph, 85, 170, 128],
                            (1, 0) => [0; 4],
                            (0, 1) => [32, 64, 96, 255],
                            _ => continue,
                        };
                        dst.copy_from_slice(&color);
                    }
                }
                debug_assert_eq!(pixels.len(), width * height * 4);
            }
            PageClear(i) => {
                self.scale_bases[i] = None;
                self.layers[i].as_mut()?.fill(0);
            }
            GroupText(glyph) => {
                let pixels = self.children[1].as_mut()?.pixels.as_mut()?.as_flattened_mut();
                for (n, dst) in pixels.chunks_exact_mut(4).enumerate() {
                    let color = match n {
                        0 | 3 => [glyph, 85, 170, 128],
                        1 => [0; 4],
                        2 => [32, 64, 96, 255],
                        _ => unreachable!(),
                    };
                    dst.copy_from_slice(&color);
                }
            }
            GroupBitmap => {
                if !self.tinted {
                    return None;
                }
                let source = self.bitmap.as_ref()?.as_flattened();
                let target = self.children[1].as_mut()?.pixels.as_mut()?.as_flattened_mut();
                for (dst, pixel) in target.chunks_exact_mut(4).zip(source.chunks_exact(4)) {
                    let alpha = f64::from(pixel[3]) / 255.0;
                    for c in 0..3 {
                        let old = f64::from(dst[c]);
                        dst[c] = (old + (f64::from(pixel[c]) - old) * alpha).round() as u8;
                    }
                    dst[3] = pixel[3] + (u16::from(dst[3]) * u16::from(255 - pixel[3]) / 255) as u8;
                }
            }
            Child(i, x, y, z, visible) => {
                if self.children[i].is_some() {
                    return None;
                }
                self.children[i] = Some(PanelChild {
                    x,
                    y,
                    z,
                    nested: false,
                    alpha_aware: false,
                    visible,
                    size: (2, 2),
                    pixels: None,
                });
            }
            Tint(i, rgb) => {
                let [_, r, g, b] = rgb.to_be_bytes();
                self.children[i].as_mut()?.pixels = Some([[r, g, b, 255]; 4]);
            }
            GroupCopy(dst, attrs, region) => {
                let [left, top, right, bottom] =
                    region
                        .map(|region| clamp_region(region, w, h))
                        .unwrap_or([0, 0, w as i64 - 1, h as i64 - 1]);
                let [Some(a), Some(b)] = self.children else {
                    return None;
                };
                let first = (a, 256, 0, (1, 1), false);
                let second = (
                    b,
                    if b.nested { self.group_alpha } else { 256 },
                    self.mode,
                    if b.nested { self.scale } else { (1, 1) },
                    true,
                );
                let mut ordered = if a.z <= b.z { [first, second] } else { [second, first] };
                if a.nested {
                    ordered.swap(0, 1);
                }
                let (width, height) = ((right - left + 1) as usize, (bottom - top + 1) as usize);
                let mut buffer = vec![[0u8; 4]; width * height];
                for (child, alpha, mode, scale, flip) in ordered {
                    if !child.visible {
                        continue;
                    }
                    let extent = if child.nested || mode != 0 { scale } else { (1, 1) };
                    let mut mm3 = [0; 4];
                    for y in top..=bottom {
                        let Some(x0) = (left..=right)
                            .find(|&x| affine::contains_sized(child.x, child.y, x, y, child.size, extent))
                        else {
                            continue;
                        };
                        let x1 = (x0..=right)
                            .find(|&x| !affine::contains_sized(child.x, child.y, x, y, child.size, extent))
                            .unwrap_or(right + 1);
                        let mut job = None;
                        for x in x0..x1 {
                            let source = affine::sample_sized(
                                child.pixels.as_ref()?,
                                child.size,
                                child.x,
                                child.y,
                                x,
                                y,
                                if flip { scale } else { (1, 1) },
                                self.linear,
                            );
                            let at = ((y - top) as usize * width + (x - left) as usize) * 4;
                            let dst: [u8; 4] = buffer[at / 4];
                            if let (Some((t, ta)), Some(mask), true) =
                                (self.transition.filter(|(t, _)| *t < 256), self.mask, flip)
                            {
                                let mask = affine::sample(
                                    &mask,
                                    child.x,
                                    child.y,
                                    x,
                                    y,
                                    if flip { scale } else { (1, 1) },
                                    self.linear,
                                );
                                let mut pixel = dst;
                                transition::reference(&mut pixel, &source, &mask, t, ta, alpha, child.alpha_aware);
                                buffer[at / 4] = pixel;
                            } else {
                                let job = job.get_or_insert_with(|| {
                                    blend::Job::new(mode, alpha, child.alpha_aware, at, (x1 - x0) as usize)
                                        .with_mm3(mm3)
                                });
                                buffer[at / 4] = job.blend(dst, source);
                            }
                        }
                        if let Some(job) = job {
                            mm3 = job.mm3();
                        }
                    }
                }
                let pixels: Vec<u8> = buffer.iter().flat_map(|px| px.iter().copied()).collect();
                self.born_by_cgact(dst);
                if attrs || self.layers[dst].is_none() {
                    self.visible[dst] = true;
                    self.alpha[dst] = 256;
                }
                self.sizes[dst] = ((right - left + 1) as usize, (bottom - top + 1) as usize);
                self.layers[dst] = Some(pixels);
            }
            DropGroup => {
                self.mode = 0;
                if self.children.iter().all(Option::is_none) {
                    return None;
                }
                self.children = [None; 2];
                self.nested = None;
                self.scale = (1, 1);
            }
            Create(i) => {
                self.born(i);
                self.asset_alpha[i] = Some(false);
                self.cropped = false;
                self.scale_bases[i] = None;
                self.sizes[i] = (w, h);
                self.layers[i] = Some(fixture(w, h, self.asset_seeds[i], i));
                self.visible[i] = true;
                self.alpha[i] = 256;
            }
            Scale4(src, size, region) => {
                if self.scale_bases[src].is_none() {
                    self.scale_bases[src] = Some((self.layers[src].clone()?, self.sizes[src]));
                }
                let (old, old_size) = self.scale_bases[src].clone().unwrap();
                if let Some(next) = reference_size4(&old, old_size, size, region) {
                    self.layers[src] = Some(next);
                    self.sizes[src] = size;
                }
                self.scale_bases[src] = None;
            }
            Scale(src, size, linear, region) | ScaleTo(src, _, size, linear, region) => {
                let dst = match step {
                    ScaleTo(_, dst, ..) => dst,
                    _ => src,
                };
                let (old, old_size) = self.scale_bases[src]
                    .take()
                    .unwrap_or((self.layers[src].clone()?, self.sizes[src]));
                self.born_by_cgact(dst);
                if let Some(flag) = self.asset_alpha[src] {
                    self.alpha_aware[src] = flag;
                }
                self.alpha_aware[dst] = self.alpha_aware[src];
                self.asset_alpha[dst] = None;
                if self.layers[dst].is_none() {
                    self.visible[dst] = true;
                    self.alpha[dst] = 256;
                }
                self.layers[dst] = Some(reference_scale(&old, old_size, size, linear, region));
                self.sizes[dst] = size;
                self.scale_bases[dst] = None;
            }
            Canvas(i, size) => {
                self.born(i);
                self.alpha_aware[i] = false;
                self.scale_bases[i] = None;
                self.sizes[i] = size;
                let mut pixels = [0, 0, 0, 255].repeat(size.0 * size.1);
                pixels[..4].copy_from_slice(&[128, 128, 128, 0]);
                self.layers[i] = Some(pixels);
                self.visible[i] = true;
                self.alpha[i] = 256;
            }
            End(i) => {
                self.scale_bases[i] = None;
                if i == 1 {
                    self.mode = 0;
                }
                self.layers[i].take()?;
                self.visible[i] = true;
                self.pending_visible[i] = false;
                self.pending_visible_dirty[i] = false;
                self.alpha[i] = 256;
                self.pending_alpha[i] = 0;
                self.pending_alpha_dirty[i] = false;
            }
            Mask(src, dst) => {
                if self.sizes[src] != self.sizes[dst] {
                    return None;
                }
                self.alpha_aware[dst] = true;
                let blues: Vec<_> = self.layers[src].as_ref()?.iter().skip(2).step_by(4).copied().collect();
                for (alpha, blue) in self.layers[dst].as_mut()?.iter_mut().skip(3).step_by(4).zip(blues) {
                    *alpha = blue;
                }
            }
            Merge(src, dst, second, dx, dy) => self.merge(src, dst, second, dx, dy)?,
            Alpha(i, a) => {
                if self.layers[i].is_some() {
                    self.pending_alpha[i] = a.clamp(0, 256);
                    self.pending_alpha_dirty[i] = true;
                }
            }
            Show(i, v) => {
                if self.layers[i].is_some() {
                    self.pending_visible[i] = v;
                    self.pending_visible_dirty[i] = true;
                }
            }
            Copy(src, dst, attrs, rect) => {
                self.born_by_cgact(dst);
                self.copy_flag(src, dst);
                let input = self.layers[src].as_ref()?;
                let (w, h) = self.sizes[src];
                if attrs {
                    self.visible[dst] = self.visible[src];
                    self.alpha[dst] = self.alpha[src];
                    self.pending_alpha[dst] = self.pending_alpha[src];
                    self.pending_alpha_dirty[dst] = self.pending_alpha_dirty[src];
                    if self.layers[dst].is_none() {
                        self.pending_visible[dst] = false;
                        self.pending_visible_dirty[dst] = false;
                    }
                } else if self.layers[dst].is_none() {
                    self.visible[dst] = true;
                    self.pending_visible[dst] = false;
                    self.pending_visible_dirty[dst] = false;
                    self.alpha[dst] = 256;
                    self.pending_alpha[dst] = 0;
                    self.pending_alpha_dirty[dst] = false;
                }
                let [x0, y0, x1, y1] =
                    rect.map(|rect| clamp_region(rect, w, h))
                        .unwrap_or([0, 0, w as i64 - 1, h as i64 - 1]);
                let out_w = (x1 - x0 + 1).max(0) as usize;
                let out_h = (y1 - y0 + 1).max(0) as usize;
                self.sizes[dst] = (out_w, out_h);
                let mut out = vec![0; out_w * out_h * 4];
                for y in y0..=y1 {
                    for x in x0..=x1 {
                        let a = (y as usize * w + x as usize) * 4;
                        let b = ((y - y0) as usize * out_w + (x - x0) as usize) * 4;
                        out[b..b + 4].copy_from_slice(&input[a..a + 4]);
                    }
                }
                self.layers[dst] = Some(out);
                self.scale_bases[dst] = self.scale_bases[src].clone();
            }
            Swap(a, b) => {
                self.layers[a].as_ref()?;
                self.layers[b].as_ref()?;
                self.layers.swap(a, b);
                self.sizes.swap(a, b);
                self.visible.swap(a, b);
                self.alpha.swap(a, b);
                self.pos.swap(a, b);
                self.alpha_aware.swap(a, b);
                self.asset_alpha.swap(a, b);
            }
            Rotate(i, 0) => {
                if self.layers[i].is_some() {
                    self.alpha_aware[i] = false;
                    self.asset_alpha[i] = None;
                }
            }
            Rotate(i, 180) => {
                self.alpha_aware[i] = false;
                self.asset_alpha[i] = None;
                let (w, h) = self.sizes[i];
                let old = self.layers[i].clone()?;
                let mut rotated = Vec::with_capacity(old.len());
                for y in (0..h).rev() {
                    for x in (0..w).rev() {
                        let at = (y * w + x) * 4;
                        rotated.extend_from_slice(&old[at..at + 4]);
                    }
                }
                self.layers[i] = Some(rotated);
            }
            Rotate(i, _) => {
                self.alpha_aware[i] = true;
                self.asset_alpha[i] = None;
                self.layers[i] = Some(vec![204; self.sizes[i].0 * self.sizes[i].1 * 4]);
            }
            Priority(i, 0) => self.execute(Scale(i, (4, 4), false, None))?,
            Priority(i, 1) => self.execute(Modify(i, Invert))?,
            Priority(..) => return None,
            Modify(i, op) => {
                self.asset_alpha[i] = None;
                self.scale_bases[i] = None;
                let (w, h) = self.sizes[i];
                let bytes = self.layers[i].as_mut()?;
                let old = bytes.clone();
                for (n, px) in bytes.chunks_exact_mut(4).enumerate() {
                    let (x, y) = (n % w, n / w);
                    match op {
                        H | V => {
                            let pos = if matches!(op, H) {
                                y * w + (w - 1 - x)
                            } else {
                                (h - 1 - y) * w + x
                            };
                            px.copy_from_slice(&old[4 * pos..4 * pos + 4]);
                        }
                        Invert => {
                            for c in &mut px[..3] {
                                *c = 255 - *c;
                            }
                        }
                        Paint(mode, v, rect) => {
                            if let Some([l, t, r, b]) = rect.map(|rect| clamp_region(rect, w, h)) {
                                if !(l..=r).contains(&(x as i64)) || !(t..=b).contains(&(y as i64)) {
                                    continue;
                                }
                            }
                            if mode == 2 {
                                px[3] = v as u8;
                            } else {
                                px.copy_from_slice(&[
                                    (v >> 16) as u8,
                                    (v >> 8) as u8,
                                    v as u8,
                                    if mode == 1 { 255 } else { (v >> 24) as u8 },
                                ]);
                            }
                        }
                    }
                }
                if let Paint(mode, value, rect) = op {
                    let whole_layer = rect.is_none_or(|rect| {
                        let [l, t, r, b] = clamp_region(rect, w, h);
                        l == 0 && t == 0 && r == w as i64 - 1 && b == h as i64 - 1
                    });
                    self.alpha_aware[i] = match mode {
                        3 => ((value as u32 >> 24) & 0xff) != 0xff,
                        2 if (value & 0xff) == 255 => !whole_layer,
                        2 => true,
                        _ => self.alpha_aware[i],
                    };
                }
                if i == 2 && self.mask.is_some() {
                    self.mask = Some(std::array::from_fn(|n| bytes[n * 4..n * 4 + 4].try_into().unwrap()));
                }
            }
            Render => self.flush_ea(),
        }
        Some(())
    }

    pub(super) fn born(&mut self, i: usize) {
        if self.layers[i].is_none() {
            self.created[i] = self.clock;
            self.clock += 1;
            self.z[i] = 0;
            self.pos[i] = (0, 0);
            self.alpha_aware[i] = false;
            self.asset_alpha[i] = None;
        }
    }

    pub(super) fn born_by_cgact(&mut self, i: usize) {
        if self.layers[i].is_none() {
            self.born(i);
            self.z[i] = 1;
        }
    }

    pub(super) fn copy_flag(&mut self, src: usize, dst: usize) {
        if let Some(flag) = self.asset_alpha[src] {
            self.alpha_aware[src] = flag;
        }
        self.alpha_aware[dst] = self.alpha_aware[src];
        self.asset_alpha[dst] = None;
    }

    pub(super) fn compose_screen(&self) -> Option<Vec<u8>> {
        let (w, h) = (self.w, self.h);
        let mut screen = [0u8, 0, 0, 255].repeat(w * h);
        let mut order: Vec<(i64, u64, usize)> = (0..4)
            .filter(|&i| self.layers[i].is_some())
            .map(|i| (self.z[i], self.created[i], i))
            .collect();
        let group = self.screen_group.map(|group| {
            let created = self.group_created;
            order.push((group.z, created, 4));
            group
        });
        order.sort();
        for &(_, _, i) in &order {
            if i == 4 {
                screen = self.compose_screen_group(screen, group?)?;
                continue;
            }
            if !self.visible[i] || self.alpha[i] <= 0 {
                continue;
            }
            let pixels = self.layers[i].as_ref()?;
            screen = self.compose_layer(screen, pixels, i)?;
        }
        Some(screen)
    }

    pub(super) fn compose_layer(&self, mut screen: Vec<u8>, pixels: &[u8], i: usize) -> Option<Vec<u8>> {
        let (w, h) = (self.w, self.h);
        let (x, y) = self.pos[i];
        let covered = self.sizes[i];
        let scale = if i == 1 { self.scale } else { (1, 1) };
        let linear = self.linear && scale != (1, 1);
        let mode = if i == 1 { self.mode } else { 0 };
        let transition = if i == 1 && self.transition.is_some_and(|(t, _)| t < 256) {
            (self.transition, self.mask)
        } else {
            (None, None)
        };
        if covered.0 == 0 || covered.1 == 0 {
            return Some(screen);
        }
        let mut grid = Vec::with_capacity(covered.0 * covered.1);
        for src in pixels.chunks_exact(4) {
            grid.push(src.try_into().unwrap());
        }
        let mut mm3 = [0; 4];
        for row in 0..h {
            let Some(left) = (0..w as i64).find(|&px| affine::contains_sized(x, y, px, row as i64, covered, scale))
            else {
                continue;
            };
            let right = (left..w as i64)
                .find(|&px| !affine::contains_sized(x, y, px, row as i64, covered, scale))
                .unwrap_or(w as i64);
            let mut job = None;
            for px in left..right {
                let at = (row * w + px as usize) * 4;
                let source = affine::sample_sized(&grid, covered, x, y, px, row as i64, scale, linear);
                let dst: [u8; 4] = screen[at..at + 4].try_into().unwrap();
                if let (Some((t, ta)), Some(mask)) = (transition.0, transition.1) {
                    let mask = affine::sample(&mask, x, y, px, row as i64, scale, linear);
                    transition::reference(
                        &mut screen[at..at + 4],
                        &source,
                        &mask,
                        t,
                        ta,
                        self.alpha[i],
                        self.alpha_aware[i],
                    );
                } else {
                    let job = job.get_or_insert_with(|| {
                        blend::Job::new(mode, self.alpha[i], self.alpha_aware[i], at, (right - left) as usize)
                            .with_mm3(mm3)
                    });
                    screen[at..at + 4].copy_from_slice(&job.blend(dst, source));
                }
            }
            if let Some(job) = job {
                mm3 = job.mm3();
            }
        }
        Some(screen)
    }

    pub(super) fn compose_screen_group(&self, mut pixels: Vec<u8>, group: PanelChild) -> Option<Vec<u8>> {
        let (w, h) = (self.w, self.h);
        if group.visible {
            if let (Some((t, ta)), Some(mask)) = (self.transition.filter(|(t, _)| *t < 256), self.mask) {
                for (n, dst) in pixels.chunks_exact_mut(4).enumerate() {
                    let (x, y) = ((n % w) as i64 - group.x, (n / w) as i64 - group.y);
                    if (0..2).contains(&x) && (0..2).contains(&y) {
                        transition::reference(
                            dst,
                            &group.pixels?[(y * 2 + x) as usize],
                            &mask[(y * 2 + x) as usize],
                            t,
                            ta,
                            self.group_alpha,
                            false,
                        );
                    }
                }
            } else {
                let (left, right) = (group.x.max(0), (group.x + 2).min(w as i64));
                if left < right {
                    let mut mm3 = [0; 4];
                    for row in 0..2i64 {
                        let y = group.y + row;
                        if y < 0 || y >= h as i64 {
                            continue;
                        }
                        let mut job = blend::Job::new(
                            0,
                            self.group_alpha,
                            false,
                            (y as usize * w + left as usize) * 4,
                            (right - left) as usize,
                        )
                        .with_mm3(mm3);
                        for x in left..right {
                            let at = (y as usize * w + x as usize) * 4;
                            let dst: [u8; 4] = pixels[at..at + 4].try_into().unwrap();
                            pixels[at..at + 4]
                                .copy_from_slice(&job.blend(dst, group.pixels?[(row * 2 + x - group.x) as usize]));
                        }
                        mm3 = job.mm3();
                    }
                }
            }
        }
        Some(pixels)
    }
}
