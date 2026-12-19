use std::collections::BTreeMap;
use std::rc::Rc;

use crate::core::Texture;
use crate::core::TextureStore;
use crate::wgpu::plan::fnv_bytes;
use crate::wgpu::plan::fnv_mix;

pub(crate) fn text_signature(
    draws: &[&yu_gfx::TextDraw],
    layout: Option<&yu_gfx::TextLayoutFrame>,
    dims: (u32, u32),
) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    fnv_mix(&mut hash, u64::from(dims.0));
    fnv_mix(&mut hash, u64::from(dims.1));
    for draw in draws {
        fnv_bytes(&mut hash, &draw.bytes);
        fnv_mix(&mut hash, draw.x as u64);
        fnv_mix(&mut hash, draw.y as u64);
        fnv_mix(&mut hash, draw.set as u64);
        fnv_mix(&mut hash, draw.bno.map_or(u64::MAX, |v| v as u64));
        fnv_mix(&mut hash, u64::from(draw.style.color));
        fnv_mix(&mut hash, draw.style.size_x as u64);
        fnv_mix(&mut hash, draw.style.size_y as u64);
        fnv_mix(&mut hash, u64::from(draw.style.bold));
        fnv_mix(&mut hash, u64::from(draw.style.antialias));
        fnv_mix(&mut hash, draw.style.draw_mode as u64);
        fnv_mix(&mut hash, draw.style.gradation as u64);
        if let Some(name) = &draw.style.name {
            fnv_bytes(&mut hash, name);
        }
        fnv_mix(&mut hash, draw.style.font_no.map_or(u64::MAX, |v| v as u64));
        if let Some(image) = &draw.image {
            fnv_bytes(&mut hash, &image.asset);
            fnv_mix(&mut hash, u64::from(image.width));
            fnv_mix(&mut hash, u64::from(image.height));
            fnv_mix(&mut hash, image.tint.map_or(u64::MAX, u64::from));

            if let Some((cx, cy, cw, ch)) = image.cell {
                fnv_mix(&mut hash, u64::from(cx));
                fnv_mix(&mut hash, u64::from(cy));
                fnv_mix(&mut hash, u64::from(cw));
                fnv_mix(&mut hash, u64::from(ch));
            } else {
                fnv_mix(&mut hash, u64::MAX);
            }
        }
    }
    if let Some(layout) = layout {
        fnv_mix(&mut hash, layout.glyphs.len() as u64);
        fnv_mix(&mut hash, layout.origin.0 as u64);
        fnv_mix(&mut hash, layout.origin.1 as u64);
        for glyph in &layout.glyphs {
            fnv_bytes(&mut hash, &glyph.bytes);
            fnv_mix(&mut hash, u64::from(glyph.width as u16));
            fnv_mix(&mut hash, u64::from(glyph.height as u16));
            fnv_mix(&mut hash, u64::from(glyph.style.fg));
            fnv_mix(&mut hash, u64::from(glyph.style.bg));
            fnv_mix(&mut hash, u64::from(glyph.style.antialias as u8));
            fnv_mix(&mut hash, u64::from(glyph.style.gradation));
            fnv_mix(&mut hash, u64::from(glyph.style.bold as u8));
            fnv_mix(&mut hash, u64::from(glyph.draw_mode));
            fnv_mix(&mut hash, u64::from(glyph.bno));
            fnv_mix(&mut hash, glyph.x as u64);
            fnv_mix(&mut hash, glyph.y as u64);
            fnv_mix(&mut hash, u64::from(glyph.full));
        }
        fnv_mix(&mut hash, layout.style.size_x as u64);
        fnv_mix(&mut hash, layout.style.size_y as u64);
        fnv_mix(&mut hash, u64::from(layout.style.color));
        fnv_mix(&mut hash, layout.style.draw_mode as u64);
    }
    hash
}

pub(crate) fn text_images_for_draws(
    textures: &mut TextureStore,
    draws: &[&yu_gfx::TextDraw],
) -> BTreeMap<Vec<u8>, Rc<Texture>> {
    let mut images = BTreeMap::new();
    for draw in draws {
        let Some(image) = &draw.image else {
            continue;
        };
        if images.contains_key(&image.asset) {
            continue;
        }

        if let Ok(texture) = textures.resolve_shared(&image.asset) {
            images.insert(image.asset.clone(), texture);
        }
    }
    images
}
