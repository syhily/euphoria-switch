use objc2::AnyThread;
use objc2::MainThreadMarker;
use objc2::MainThreadOnly;
use objc2::define_class;
use objc2::msg_send;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::sel;
use objc2_app_kit::NSApplication;
use objc2_app_kit::NSControlStateValueOn;
use objc2_app_kit::NSEvent;
use objc2_app_kit::NSImage;
use objc2_app_kit::NSMenu;
use objc2_app_kit::NSMenuItem;
use objc2_app_kit::NSStatusBar;
use objc2_foundation::NSData;
use objc2_foundation::NSObject;
use objc2_foundation::NSObjectProtocol;
use objc2_foundation::NSString;
use objc2_foundation::ns_string;

use crate::window::MacWindow;
use crate::window::RawInputEvent;
use crate::window::WINDOW_TITLE;
use crate::window::push_event;

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = ()]
    pub struct TrayMenuTarget;

    // SAFETY: TrayMenuTarget only handles NSMenuItem callbacks on the main thread.
    unsafe impl NSObjectProtocol for TrayMenuTarget {}

    impl TrayMenuTarget {
        #[unsafe(method(trayMenuItemClicked:))]
        fn tray_menu_item_clicked(&self, sender: &AnyObject) {
            // SAFETY: NSMenuItem tag getter takes no arguments and returns NSInteger (isize on 64-bit).
            let tag: isize = unsafe { msg_send![sender, tag] };
            if tag != 0 {
                push_event(RawInputEvent::TrayMenuCommand(tag as i64));
            }
        }
    }
);

impl TrayMenuTarget {
    pub fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(());
        // SAFETY: NSObject init selector is valid on the allocated receiver and matches the superclass ABI.
        unsafe { msg_send![super(this), init] }
    }
}

fn cp932_to_string(bytes: &[u8]) -> String {
    yu_format::Codec::Cp932
        .decode(bytes, b"menu-label")
        .unwrap_or_else(|_| String::from_utf8_lossy(bytes).into_owned())
}

fn localized_menu_label(raw: &[u8], id: &[u8]) -> String {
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

pub fn take_tray_menu_codes() -> Vec<i64> {
    crate::window::take_filtered_events(|event| matches!(event, RawInputEvent::TrayMenuCommand(_)))
        .into_iter()
        .filter_map(|event| match event {
            RawInputEvent::TrayMenuCommand(code) => Some(code),
            _ => None,
        })
        .collect()
}

fn build_menu_items(
    mtm: objc2::MainThreadMarker,
    target: &TrayMenuTarget,
    items: &[yu_gfx::MenuItemInfo],
    title: &NSString,
    children_of: &mut dyn FnMut(&[u8]) -> Vec<yu_gfx::MenuItemInfo>,
    depth: usize,
) -> Retained<NSMenu> {
    let menu = NSMenu::initWithTitle(NSMenu::alloc(mtm), title);
    menu.setAutoenablesItems(false);
    for (idx, entry) in items.iter().enumerate() {
        if entry.is_separator {
            menu.addItem(&NSMenuItem::separatorItem(mtm));
            continue;
        }
        let label = localized_menu_label(&entry.name, &entry.id);
        // SAFETY: NSMenuItem initializer selector matches AppKit Objective-C ABI.
        let mi = unsafe {
            NSMenuItem::initWithTitle_action_keyEquivalent(
                NSMenuItem::alloc(mtm),
                &NSString::from_str(&label),
                Some(sel!(trayMenuItemClicked:)),
                ns_string!(""),
            )
        };
        let tag: isize = if entry.code != 0 {
            entry.code as isize
        } else {
            -(10_000 + idx as isize)
        };
        mi.setTag(tag);
        if entry.has_children && depth < 8 {
            let sub_items = children_of(&entry.id);
            if !sub_items.is_empty() {
                let sub = build_menu_items(mtm, target, &sub_items, ns_string!("Submenu"), children_of, depth + 1);
                mi.setSubmenu(Some(&sub));
            }
        } else {
            // SAFETY: target is retained by MacWindow and implements trayMenuItemClicked:.
            unsafe { mi.setTarget(Some(target)) };
        }
        mi.setEnabled(entry.enabled);
        if entry.check {
            mi.setState(NSControlStateValueOn);
        }
        menu.addItem(&mi);
    }
    menu
}

impl MacWindow {
    pub fn show_engine_menu(
        &mut self,
        root_id: &[u8],
        items: &[yu_gfx::MenuItemInfo],
        mut children_of: impl FnMut(&[u8]) -> Vec<yu_gfx::MenuItemInfo>,
    ) -> Option<i64> {
        let _ = root_id;
        if items.is_empty() {
            return None;
        }
        let menu = build_menu_items(
            self.mtm,
            &self.tray_target,
            items,
            ns_string!("Menu"),
            &mut children_of,
            0,
        );
        menu.setAutoenablesItems(false);
        let location = NSEvent::mouseLocation();
        let shown = menu.popUpMenuPositioningItem_atLocation_inView(None, location, None);
        if !shown {
            return None;
        }
        self.take_tray_menu_codes().into_iter().next()
    }

    pub fn sync_tray(
        &mut self,
        enabled: bool,
        tooltip: &str,
        items: &[yu_gfx::MenuItemInfo],
        children_of: &dyn Fn(&[u8]) -> Vec<yu_gfx::MenuItemInfo>,
        icon_png: Option<&[u8]>,
    ) {
        if !enabled {
            if let Some(item) = self.status_item.take() {
                NSStatusBar::systemStatusBar().removeStatusItem(&item);
            }
            return;
        }

        let status_bar = NSStatusBar::systemStatusBar();
        let item = match self.status_item.clone() {
            Some(existing) => existing,
            None => {
                let created = status_bar.statusItemWithLength(-1.0);
                self.status_item = Some(created.clone());
                created
            }
        };

        if let Some(button) = item.button(self.mtm) {
            let tip = if tooltip.is_empty() { WINDOW_TITLE } else { tooltip };
            button.setToolTip(Some(&NSString::from_str(tip)));
            let image = icon_png
                .and_then(|png| {
                    // SAFETY: NSData dataWithBytes_length copies `png.len()` bytes from a valid slice pointer.
                    let data =
                        unsafe { NSData::dataWithBytes_length(png.as_ptr() as *const std::ffi::c_void, png.len()) };
                    NSImage::initWithData(NSImage::alloc(), &data)
                })
                .or_else(|| {
                    NSImage::imageWithSystemSymbolName_accessibilityDescription(
                        ns_string!("gamecontroller"),
                        Some(ns_string!("Euphoria")),
                    )
                });
            if let Some(img) = image {
                img.setSize(objc2_foundation::NSSize::new(18.0, 18.0));
                button.setImage(Some(&img));
            } else {
                button.setTitle(ns_string!("Euphoria"));
            }
        }

        let mut lookup = |id: &[u8]| children_of(id);
        let menu = build_menu_items(
            self.mtm,
            &self.tray_target,
            items,
            ns_string!("TrayMenu"),
            &mut lookup,
            0,
        );
        item.setMenu(Some(&menu));
    }
}

pub fn install_main_menu(
    mtm: objc2::MainThreadMarker,
    app: &NSApplication,
    app_title: &str,
    app_delegate: &Retained<crate::window_delegate::AppDelegate>,
) {
    unsafe fn make_item(
        mtm: objc2::MainThreadMarker,
        title: &str,
        action: Option<objc2::runtime::Sel>,
        key: &str,
    ) -> Retained<NSMenuItem> {
        // SAFETY: AppKit NSMenuItem initializer selector matches Objective-C ABI.
        unsafe {
            NSMenuItem::initWithTitle_action_keyEquivalent(
                NSMenuItem::alloc(mtm),
                &NSString::from_str(title),
                action,
                &NSString::from_str(key),
            )
        }
    }

    let main_menu = NSMenu::initWithTitle(NSMenu::alloc(mtm), ns_string!("MainMenu"));

    let app_menu = NSMenu::initWithTitle(NSMenu::alloc(mtm), &NSString::from_str(app_title));
    // SAFETY: NSMenuItem and NSMenu selector calls use valid main-thread objects.
    unsafe {
        app_menu.addItem(&make_item(mtm, "Hide", Some(sel!(hide:)), "h"));
        let hide_others = make_item(mtm, "Hide Others", Some(sel!(hideOtherApplications:)), "h");
        hide_others.setKeyEquivalentModifierMask(
            objc2_app_kit::NSEventModifierFlags::Command | objc2_app_kit::NSEventModifierFlags::Option,
        );
        app_menu.addItem(&hide_others);
        app_menu.addItem(&NSMenuItem::separatorItem(mtm));
        let quit_item = make_item(mtm, &format!("Quit {app_title}"), Some(sel!(quitRequested:)), "q");
        quit_item.setTarget(Some(app_delegate));
        app_menu.addItem(&quit_item);
    }
    // SAFETY: NSMenuItem initializer selector matches AppKit ABI.
    let app_item = unsafe { make_item(mtm, "", None, "") };
    app_item.setSubmenu(Some(&app_menu));
    main_menu.addItem(&app_item);

    let edit_menu = NSMenu::initWithTitle(NSMenu::alloc(mtm), ns_string!("Edit"));
    // SAFETY: NSMenuItem initializer selector matches AppKit ABI.
    unsafe {
        edit_menu.addItem(&make_item(mtm, "Undo", Some(sel!(undo:)), "z"));
        edit_menu.addItem(&make_item(mtm, "Redo", Some(sel!(redo:)), "Z"));
        edit_menu.addItem(&NSMenuItem::separatorItem(mtm));
        edit_menu.addItem(&make_item(mtm, "Cut", Some(sel!(cut:)), "x"));
        edit_menu.addItem(&make_item(mtm, "Copy", Some(sel!(copy:)), "c"));
        edit_menu.addItem(&make_item(mtm, "Paste", Some(sel!(paste:)), "v"));
        edit_menu.addItem(&make_item(mtm, "Select All", Some(sel!(selectAll:)), "a"));
    }
    // SAFETY: NSMenuItem initializer selector matches AppKit ABI.
    let edit_item = unsafe { make_item(mtm, "", None, "") };
    edit_item.setSubmenu(Some(&edit_menu));
    main_menu.addItem(&edit_item);

    let window_menu = NSMenu::initWithTitle(NSMenu::alloc(mtm), ns_string!("Window"));
    // SAFETY: NSMenuItem initializer selector matches AppKit ABI.
    unsafe {
        window_menu.addItem(&make_item(mtm, "Minimize", Some(sel!(performMiniaturize:)), "m"));
        window_menu.addItem(&make_item(mtm, "Zoom", Some(sel!(performZoom:)), ""));
        window_menu.addItem(&NSMenuItem::separatorItem(mtm));
    }
    // SAFETY: NSMenuItem initializer selector matches AppKit ABI.
    let window_item = unsafe { make_item(mtm, "", None, "") };
    window_item.setSubmenu(Some(&window_menu));
    main_menu.addItem(&window_item);

    app.setMainMenu(Some(&main_menu));
    app.setWindowsMenu(Some(&window_menu));
}
