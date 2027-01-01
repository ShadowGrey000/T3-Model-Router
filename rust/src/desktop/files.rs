//! Exporting and importing settings with the file windows of Windows.
use super::*;
use router::transfer::{self, Imported};
use windows_sys::Win32::UI::Controls::Dialogs::*;

const FILTER: &str = "Router settings (*.json)\0*.json\0\0";

/// The window in front if it is the router's. The file window must not lock another app.
fn own_window() -> windows_sys::Win32::Foundation::HWND {
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
    unsafe {
        let window = GetForegroundWindow();
        let mut process = 0;
        GetWindowThreadProcessId(window, &mut process);
        if process == std::process::id() { window } else { std::ptr::null_mut() }
    }
}

/// Ask for a file. None when the user closes the window. This blocks, so it
/// runs on a thread of its own.
fn pick(title: &str, name: Option<&str>) -> Option<PathBuf> {
    let wide = |t: &str| t.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (title, filter, extension) = (wide(title), wide(FILTER), wide("json"));
    let mut file = [0u16; 1024];
    for (to, from) in file.iter_mut().zip(name.unwrap_or_default().encode_utf16()) {
        *to = from;
    }
    let mut ask = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: own_window(),
        lpstrFilter: filter.as_ptr(),
        lpstrFile: file.as_mut_ptr(),
        nMaxFile: file.len() as u32,
        lpstrTitle: title.as_ptr(),
        lpstrDefExt: extension.as_ptr(),
        Flags: OFN_EXPLORER | OFN_NOCHANGEDIR | OFN_HIDEREADONLY | OFN_PATHMUSTEXIST
            | if name.is_some() { OFN_OVERWRITEPROMPT } else { OFN_FILEMUSTEXIST },
        ..Default::default()
    };
    let chosen = unsafe { if name.is_some() { GetSaveFileNameW(&mut ask) } else { GetOpenFileNameW(&mut ask) } };
    let length = file.iter().position(|c| *c == 0).unwrap_or(0);
    (chosen != 0 && length > 0).then(|| PathBuf::from(String::from_utf16_lossy(&file[..length])))
}

/// What to tell after an import.
fn report(done: &Imported) -> String {
    if !done.scripts.is_empty() {
        return format!("Added to Mission: {}", done.scripts.join(", "));
    }
    let mut text = "Settings imported. The earlier ones are in settings-backups.".to_owned();
    if !done.missing.is_empty() {
        text += &format!(" Not in T3 here: {}. Sign in there or remove them in Accounts.", done.missing.join(", "));
    }
    text
}

impl App {
    /// Do some work with a file the user picks, away from the window.
    fn with_file(&mut self, work: impl FnOnce(&Store) -> Option<Result<String>> + Send + 'static) {
        self.filing = true;
        let (tx, db) = (self.tx.clone(), self.db.clone());
        std::thread::spawn(move || {
            let _ = tx.send(Msg::Filed(work(&db)));
        });
    }

    pub(super) fn transfer_buttons(&mut self, ui: &mut Ui) {
        let open = !self.filing && !self.busy;
        ui.horizontal_wrapped(|ui| {
            for (label, hint, name, scripts) in [
                ("Export settings", "Save every routing setting to a file. It names your accounts but holds no sign-ins.", "router-settings.json", false),
                ("Export scripts", "Save only your Mission scripts, to share them. Accounts and models are left out.", "router-scripts.json", true),
            ] {
                if ui.add_enabled(open, Button::new(label)).on_hover_text(hint).clicked() {
                    self.with_file(move |db| {
                        let file = pick(label, Some(name))?;
                        Some(transfer::export(db, &file, scripts).map(|()| format!("Saved {}", file.display())))
                    });
                }
            }
            let response = ui
                .add_enabled(open && !self.dirty(), Button::new("Import"))
                .on_hover_text("Read exported settings or scripts. Settings replace yours after a backup. Scripts are added.")
                .on_disabled_hover_text("Save or discard your edits first.");
            if response.clicked() {
                self.with_file(|db| {
                    let file = pick("Import settings or scripts", None)?;
                    let accounts = providers::inventory().unwrap_or_default();
                    Some(transfer::import(db, &file, &accounts).map(|done| report(&done)))
                });
            }
        });
    }
}

#[test]
fn an_import_names_what_needs_attention() {
    let scripts = Imported { scripts: vec!["One".into(), "Two".into()], ..Default::default() };
    assert_eq!(report(&scripts), "Added to Mission: One, Two");
    let moved = Imported { missing: vec!["Work".into()], ..Default::default() };
    assert!(report(&moved).contains("Not in T3 here: Work."));
}
