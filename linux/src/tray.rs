use std::sync::Arc;
use std::sync::Mutex;
use std::sync::MutexGuard;
use std::sync::mpsc;

use ksni::Icon;
use ksni::MenuItem;
use ksni::Status;
use ksni::ToolTip;
use ksni::Tray;
use ksni::blocking::TrayMethods;
use ksni::menu::StandardItem;
use ksni::menu::Submenu;
use yu_gfx::MenuItemInfo;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayEvent {
    Activate,

    Command(i64),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrayMenuEntry {
    pub label: String,
    pub enabled: bool,
    pub check: bool,
    pub code: i64,
    pub is_separator: bool,
    pub children: Vec<TrayMenuEntry>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TraySnapshot {
    pub title: String,
    pub tooltip: String,
    pub icon_argb: Option<(i32, i32, Vec<u8>)>,
    pub entries: Vec<TrayMenuEntry>,
}

pub fn cp932_to_string(bytes: &[u8]) -> String {
    yu_format::codec::decode(bytes, b"menu-label").unwrap_or_else(|_| String::from_utf8_lossy(bytes).into_owned())
}

pub fn localized_menu_label(raw: &[u8], id: &[u8]) -> String {
    let text = cp932_to_string(raw);
    match text.as_str() {
        "元のサイズに戻す(&R)" => "恢复初始窗口大小(&R)".to_string(),
        "閉じる(&C)" => "关闭(&C)".to_string(),
        "終了" => "退出".to_string(),
        "終了(&X)" => "退出(&X)".to_string(),
        "バージョン情報" => "关于 Euphoria HD".to_string(),
        _ if text.trim().is_empty() => String::from_utf8_lossy(id).into_owned(),
        _ => text.replace("(&", " (").replace('&', ""),
    }
}

pub fn escape_sni_label(label: &str) -> String {
    label.replace('_', "__")
}

pub fn rgba_to_sni_argb(rgba: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(rgba.len());
    for px in rgba.chunks_exact(4) {
        out.push(px[3]);
        out.push(px[0]);
        out.push(px[1]);
        out.push(px[2]);
    }
    out
}

pub fn build_menu_entries(
    items: &[MenuItemInfo],
    depth: usize,
    children_of: &mut dyn FnMut(&[u8]) -> Vec<MenuItemInfo>,
) -> Vec<TrayMenuEntry> {
    let mut out = Vec::new();
    for entry in items {
        if entry.is_separator {
            out.push(TrayMenuEntry {
                label: String::new(),
                enabled: false,
                check: false,
                code: 0,
                is_separator: true,
                children: Vec::new(),
            });
            continue;
        }
        let label = localized_menu_label(&entry.name, &entry.id);
        let children = if entry.has_children && depth < 8 {
            let sub = children_of(&entry.id);
            build_menu_entries(&sub, depth + 1, children_of)
        } else {
            Vec::new()
        };
        out.push(TrayMenuEntry {
            label,
            enabled: entry.enabled,
            check: entry.check,
            code: entry.code,
            is_separator: false,
            children,
        });
    }
    out
}

fn build_sni_items(entries: &[TrayMenuEntry], tx: &mpsc::Sender<TrayEvent>) -> Vec<MenuItem<SniTray>> {
    let mut out = Vec::new();
    for entry in entries {
        if entry.is_separator {
            out.push(MenuItem::Separator);
            continue;
        }
        let label = escape_sni_label(&entry.label);
        if !entry.children.is_empty() {
            out.push(MenuItem::Submenu(Submenu {
                label,
                enabled: entry.enabled,
                submenu: build_sni_items(&entry.children, tx),
                ..Default::default()
            }));
        } else {
            let code = entry.code;
            let sender = tx.clone();
            out.push(MenuItem::Standard(StandardItem {
                label,
                enabled: entry.enabled,
                activate: Box::new(move |_, _| {
                    if code > 0 {
                        let _ = sender.send(TrayEvent::Command(code));
                    }
                }),
                ..Default::default()
            }));
        }
    }
    out
}

struct SniTray {
    snapshot: Arc<Mutex<TraySnapshot>>,
    events: mpsc::Sender<TrayEvent>,
}

fn lock_snapshot(m: &Arc<Mutex<TraySnapshot>>) -> MutexGuard<'_, TraySnapshot> {
    m.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl Tray for SniTray {
    fn id(&self) -> String {
        "euphoria-hd".to_string()
    }

    fn title(&self) -> String {
        lock_snapshot(&self.snapshot).title.clone()
    }

    fn status(&self) -> Status {
        Status::Active
    }

    fn icon_name(&self) -> String {
        "euphoria-hd".to_string()
    }

    fn icon_pixmap(&self) -> Vec<Icon> {
        let guard = lock_snapshot(&self.snapshot);
        match &guard.icon_argb {
            Some((w, h, data)) if *w > 0 && *h > 0 => vec![Icon {
                width: *w,
                height: *h,
                data: data.clone(),
            }],
            _ => Vec::new(),
        }
    }

    fn tool_tip(&self) -> ToolTip {
        let guard = lock_snapshot(&self.snapshot);
        ToolTip {
            icon_name: String::new(),
            icon_pixmap: Vec::new(),
            title: guard.tooltip.clone(),
            description: String::new(),
        }
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        let guard = lock_snapshot(&self.snapshot);
        build_sni_items(&guard.entries, &self.events)
    }

    fn activate(&mut self, _x: i32, _y: i32, _xdg_token: Option<String>) {
        let _ = self.events.send(TrayEvent::Activate);
    }
}

pub struct TrayController {
    snapshot: Arc<Mutex<TraySnapshot>>,
    events_tx: mpsc::Sender<TrayEvent>,
    events_rx: mpsc::Receiver<TrayEvent>,
    handle: Option<ksni::blocking::Handle<SniTray>>,
    spawn_failed: bool,
}

impl TrayController {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            snapshot: Arc::new(Mutex::new(TraySnapshot::default())),
            events_tx: tx,
            events_rx: rx,
            handle: None,
            spawn_failed: false,
        }
    }

    pub fn sync(
        &mut self,
        enabled: bool,
        title: &str,
        tooltip: &str,
        entries: Vec<TrayMenuEntry>,
        icon_rgba: Option<(u32, u32, Vec<u8>)>,
    ) {
        if !enabled {
            if let Some(handle) = self.handle.take() {
                let _ = handle.shutdown();
            }
            self.spawn_failed = false;
            let mut guard = lock_snapshot(&self.snapshot);
            *guard = TraySnapshot::default();
            return;
        }

        let icon_argb = icon_rgba.and_then(|(w, h, rgba)| {
            if w == 0 || h == 0 {
                return None;
            }
            let iw = i32::try_from(w).ok()?;
            let ih = i32::try_from(h).ok()?;
            Some((iw, ih, rgba_to_sni_argb(&rgba)))
        });
        let next = TraySnapshot {
            title: title.to_string(),
            tooltip: tooltip.to_string(),
            icon_argb,
            entries,
        };

        let changed = {
            let mut guard = lock_snapshot(&self.snapshot);
            let changed = *guard != next;
            if changed {
                *guard = next;
            }
            changed
        };

        if self.handle.is_none() && !self.spawn_failed {
            let tray = SniTray {
                snapshot: Arc::clone(&self.snapshot),
                events: self.events_tx.clone(),
            };
            match tray.spawn() {
                Ok(handle) => {
                    self.handle = Some(handle);
                    return;
                }
                Err(error) => {
                    log::warn!("StatusNotifierItem tray unavailable: {error}");
                    self.spawn_failed = true;
                }
            }
        }
        if changed && let Some(handle) = &self.handle {
            let _ = handle.update(|_| ());
        }
    }

    pub fn poll_events(&self) -> Vec<TrayEvent> {
        self.events_rx.try_iter().collect()
    }
}

impl Default for TrayController {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for TrayController {
    fn drop(&mut self) {
        if let Some(handle) = self.handle.take() {
            let _ = handle.shutdown();
        }
    }
}
