use objc2::AnyThread;
use objc2::rc::Retained;
use objc2_app_kit::NSBitmapImageRep;
use objc2_app_kit::NSCursor;
use objc2_app_kit::NSImage;
use objc2_foundation::NSData;
use objc2_foundation::NSPoint;
use objc2_foundation::NSSize;

use crate::window::MacWindow;

impl MacWindow {
    pub fn install_builtin_cursors(&mut self, normal_png: Option<&[u8]>, click_png: Option<&[u8]>) {
        let make_hotspot = |png: &[u8], hx: f64, hy: f64| -> Option<Retained<NSCursor>> {
            // SAFETY: NSData dataWithBytes_length copies `png.len()` bytes from a valid slice pointer.
            let data = unsafe { NSData::dataWithBytes_length(png.as_ptr() as *const std::ffi::c_void, png.len()) };
            let img = NSImage::initWithData(NSImage::alloc(), &data)?;
            let size = img.size();
            if size.width <= 0.0 || size.height <= 0.0 {
                return None;
            }
            img.setSize(NSSize::new(size.width * 0.5, size.height * 0.5));
            Some(NSCursor::initWithImage_hotSpot(
                NSCursor::alloc(),
                &img,
                NSPoint::new(hx * 0.5, hy * 0.5),
            ))
        };
        if let Some(png) = normal_png
            && let Some(cur) = make_hotspot(png, 11.0, 6.0)
        {
            self.cursor_normal = Some(cur);
        }
        if let Some(png) = click_png
            && let Some(cur) = make_hotspot(png, 24.0, 12.0)
        {
            self.cursor_click = Some(cur);
        }
    }

    pub fn update_cursor(
        &mut self,
        visible: bool,
        kind: i64,
        custom: Option<&(u32, u32, Vec<u8>, u32, u32)>,
        click_state: bool,
    ) {
        let inside = self.cursor_in_client();

        if !visible {
            crate::window_delegate::set_current_cursor(None);
            if !self.cursor_hidden {
                NSCursor::hide();
                self.cursor_hidden = true;
            }
            return;
        }
        if self.cursor_hidden {
            NSCursor::unhide();
            self.cursor_hidden = false;
        }

        let mut target: Option<Retained<NSCursor>> = None;
        if let Some((w, h, rgba, hx, hy)) = custom {
            let changed = match &self.cursor_custom {
                Some((cw, ch, cbuf)) => cw != w || ch != h || cbuf != rgba,
                None => true,
            };
            if changed {
                let img = nsimage_from_rgba(*w, *h, rgba);
                self.cursor_custom = Some((*w, *h, rgba.clone()));
                self.custom_script_cursor = img.map(|img| {
                    NSCursor::initWithImage_hotSpot(
                        NSCursor::alloc(),
                        &img,
                        NSPoint::new(f64::from(*hx), f64::from(*hy)),
                    )
                });
            }
            target.clone_from(&self.custom_script_cursor);
        } else {
            self.cursor_custom = None;
            self.custom_script_cursor = None;
        }

        if target.is_none() && click_state {
            target.clone_from(&self.cursor_click);
        }
        if target.is_none() {
            if kind == 1 {
                target = Some(NSCursor::IBeamCursor());
            } else {
                target.clone_from(&self.cursor_normal);
            }
        }

        crate::window_delegate::set_current_cursor(target.clone());
        if inside {
            if let Some(cur) = target {
                cur.set();
            } else {
                NSCursor::arrowCursor().set();
            }
        }
        self.cursor_kind = kind;
    }

    pub fn force_cursor_visible(&mut self) {
        if self.cursor_hidden {
            NSCursor::unhide();
            self.cursor_hidden = false;
        }
    }
}

fn nsimage_from_rgba(w: u32, h: u32, rgba: &[u8]) -> Option<Retained<NSImage>> {
    let surface = yu_render::core::Surface {
        width: w,
        height: h,
        rgba: rgba.to_vec(),
    };
    let png = yu_render::core::png::png_bytes(&surface).ok()?;
    // SAFETY: NSData dataWithBytes_length copies the encoded PNG bytes.
    let data = unsafe { NSData::dataWithBytes_length(png.as_ptr() as *const std::ffi::c_void, png.len()) };
    let rep = NSBitmapImageRep::imageRepWithData(&data)?;
    let img = NSImage::initWithSize(NSImage::alloc(), NSSize::new(f64::from(w), f64::from(h)));
    img.addRepresentation(&rep);
    Some(img)
}
