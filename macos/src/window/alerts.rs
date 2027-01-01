use objc2_app_kit::NSAlert;
use objc2_app_kit::NSAlertFirstButtonReturn;
use objc2_app_kit::NSAlertStyle;
use objc2_app_kit::NSApplication;
use objc2_app_kit::NSModalResponse;
use objc2_app_kit::NSOpenPanel;
use objc2_app_kit::NSTextField;
use objc2_foundation::NSPoint;
use objc2_foundation::NSRect;
use objc2_foundation::NSSize;
use objc2_foundation::NSString;
use objc2_foundation::NSURL;
pub(super) use yu_host::dialog::DialogAnswer;

use crate::paths;
use crate::window::MacWindow;

impl MacWindow {
    pub(crate) fn pick_game_data_dir(&self, texts: &crate::locale::StartupPromptTexts) -> Option<std::path::PathBuf> {
        loop {
            let panel = NSOpenPanel::openPanel(self.mtm);
            panel.setTitle(Some(&NSString::from_str(texts.picker_title)));
            panel.setPrompt(Some(&NSString::from_str(texts.picker_prompt)));
            panel.setMessage(Some(&NSString::from_str(texts.picker_message)));
            panel.setCanChooseDirectories(true);
            panel.setCanChooseFiles(false);
            panel.setAllowsMultipleSelection(false);
            let initial_dir = paths::saved_game_data_dir(&paths::application_support_dir())
                .or_else(|| std::env::var_os("HOME").map(std::path::PathBuf::from));
            if let Some(dir) = initial_dir {
                let url = NSURL::fileURLWithPath(&NSString::from_str(&dir.to_string_lossy()));
                panel.setDirectoryURL(Some(&url));
            }
            if panel.runModal() != 1 {
                return None;
            }
            let urls = panel.URLs();
            let path_str = urls.firstObject().and_then(|url| url.path())?;
            let picked = std::path::PathBuf::from(path_str.to_string());
            if let Some(normalized) = paths::resolve_picked_game_dir(&picked) {
                return Some(normalized);
            }
            self.present_alert(
                texts.invalid_title,
                &format!(
                    "{}{}{}",
                    texts.invalid_message_prefix,
                    picked.display(),
                    texts.invalid_message_suffix
                ),
            );
        }
    }

    pub(crate) fn present_alert(&self, title: &str, message: &str) {
        self.run_alert(title, message, &[]);
    }

    pub(crate) fn confirm_alert(&self, title: &str, message: &str, buttons: &[&str]) -> bool {
        self.run_alert(title, message, buttons)
    }

    fn run_alert(&self, title: &str, message: &str, buttons: &[&str]) -> bool {
        if self.is_minimized() {
            self.window.orderFrontRegardless();
        }
        self.window.makeKeyAndOrderFront(None);
        let app = NSApplication::sharedApplication(self.mtm);
        #[allow(deprecated)]
        app.activateIgnoringOtherApps(true);
        let alert = NSAlert::new(self.mtm);
        alert.setAlertStyle(NSAlertStyle::Warning);
        alert.setMessageText(&NSString::from_str(title));
        alert.setInformativeText(&NSString::from_str(message));
        for label in buttons {
            alert.addButtonWithTitle(&NSString::from_str(label));
        }
        let response = alert.runModal();
        buttons.is_empty() || response == NSAlertFirstButtonReturn
    }

    pub(crate) fn dismiss(&self) {
        self.window.orderOut(None);
        self.window.close();
        crate::window_delegate::drain_all_events();
    }

    pub fn present_dialog_with_tunnel(
        &self,
        request: &yu_vm::dialog::DialogRequest,
        tunnel: Option<&yu_format::text::TunnelTable>,
    ) -> DialogAnswer {
        let mtm = self.mtm;
        let texts =
            yu_host::dialog::decode_dialog_texts(tunnel, &request.caption, &request.text, &request.default_input);
        let caption = texts.caption;
        let text = texts.text;
        let hidden = self.is_minimized();
        if hidden {
            self.window.orderFrontRegardless();
            let app = NSApplication::sharedApplication(mtm);
            #[allow(deprecated)]
            app.activateIgnoringOtherApps(true);
        }

        let alert = NSAlert::new(mtm);
        alert.setAlertStyle(match request.icon {
            yu_vm::dialog::DialogIcon::Error => NSAlertStyle::Critical,
            yu_vm::dialog::DialogIcon::Warning => NSAlertStyle::Warning,
            _ => NSAlertStyle::Informational,
        });
        alert.setMessageText(&NSString::from_str(&caption));
        alert.setInformativeText(&NSString::from_str(&text));

        let labels: [&str; 3] = match request.buttons {
            yu_vm::dialog::DialogButtons::Ok => ["OK", "", ""],
            yu_vm::dialog::DialogButtons::OkCancel => ["OK", "Cancel", ""],
            yu_vm::dialog::DialogButtons::YesNo => ["Yes", "No", ""],
            yu_vm::dialog::DialogButtons::YesNoCancel => ["Yes", "No", "Cancel"],
        };
        for label in labels {
            if !label.is_empty() {
                alert.addButtonWithTitle(&NSString::from_str(label));
            }
        }

        let field = if request.input {
            let default_text = texts.default_input;
            let field = NSTextField::textFieldWithString(&NSString::from_str(&default_text), mtm);
            field.setFrame(NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(280.0, 24.0)));
            alert.setAccessoryView(Some(&field));
            Some(field)
        } else {
            None
        };

        let response: NSModalResponse = alert.runModal();
        let button = if response < NSAlertFirstButtonReturn {
            request.default_button.max(1).min(request.buttons.count())
        } else {
            let index = (response - NSAlertFirstButtonReturn).max(0) as u8;
            index.saturating_add(1).min(request.buttons.count().max(1))
        };
        let text = field.map(|f| f.stringValue().to_string());
        DialogAnswer { button, text }
    }
}
