use eframe::egui::{Context, ViewportCommand};
use std::ptr::{null, null_mut};
use std::sync::OnceLock;
use windows_sys::Win32::{
    Foundation::*,
    System::LibraryLoader::GetModuleHandleW,
    UI::{Shell::*, WindowsAndMessaging::*},
};
static CTX: OnceLock<Context> = OnceLock::new();
const EVENT: u32 = WM_APP + 10;
fn wide(t: &str) -> Vec<u16> {
    t.encode_utf16().chain([0]).collect()
}
fn restore() {
    if let Some(ctx) = CTX.get() {
        for c in [
            ViewportCommand::Visible(true),
            ViewportCommand::Minimized(false),
            ViewportCommand::Focus,
        ] {
            ctx.send_viewport_cmd(c)
        }
        ctx.request_repaint();
    }
}
unsafe extern "system" fn callback(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        if msg == EVENT {
            match l as u32 {
                WM_LBUTTONUP => restore(),
                WM_RBUTTONUP => {
                    let menu = CreatePopupMenu();
                    AppendMenuW(menu, MF_STRING, 1, wide("Open T3 Model Router").as_ptr());
                    AppendMenuW(menu, MF_STRING, 2, wide("Quit").as_ptr());
                    let mut pos = POINT::default();
                    GetCursorPos(&mut pos);
                    SetForegroundWindow(hwnd);
                    let selected = TrackPopupMenu(
                        menu,
                        TPM_RETURNCMD | TPM_RIGHTBUTTON,
                        pos.x,
                        pos.y,
                        0,
                        hwnd,
                        null(),
                    );
                    DestroyMenu(menu);
                    if selected == 1 {
                        restore()
                    }
                    if selected == 2 {
                        restore();
                        if let Some(c) = CTX.get() {
                            c.send_viewport_cmd(ViewportCommand::Close);
                        }
                    }
                }
                _ => (),
            }
            return 0;
        }
        if msg == WM_DESTROY {
            PostQuitMessage(0);
            return 0;
        }
        DefWindowProcW(hwnd, msg, w, l)
    }
}
pub struct Tray(isize);
impl Tray {
    pub fn start(ctx: Context) -> Option<Self> {
        CTX.set(ctx).ok()?;
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || unsafe {
            let class = wide("T3RouterNotify");
            let h = GetModuleHandleW(null());
            let wc = WNDCLASSW {
                lpfnWndProc: Some(callback),
                hInstance: h,
                lpszClassName: class.as_ptr(),
                ..Default::default()
            };
            if RegisterClassW(&wc) == 0 {
                return;
            }
            let hwnd = CreateWindowExW(
                0,
                class.as_ptr(),
                class.as_ptr(),
                0,
                0,
                0,
                0,
                0,
                null_mut(),
                null_mut(),
                h,
                null(),
            );
            if hwnd.is_null() {
                return;
            }
            let mut n = NOTIFYICONDATAW {
                cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
                hWnd: hwnd,
                uID: 1,
                uFlags: NIF_MESSAGE | NIF_TIP | NIF_ICON,
                uCallbackMessage: EVENT,
                hIcon: LoadIconW(null_mut(), IDI_APPLICATION),
                ..Default::default()
            };
            let title = wide("T3 Model Router");
            n.szTip[..title.len()].copy_from_slice(&title);
            if Shell_NotifyIconW(NIM_ADD, &n) == 0 {
                return;
            }
            if tx.send(hwnd as isize).is_ok() {
                let restart = RegisterWindowMessageW(wide("TaskbarCreated").as_ptr());
                let mut m = MSG::default();
                while GetMessageW(&mut m, null_mut(), 0, 0) > 0 {
                    if m.message == restart {
                        Shell_NotifyIconW(NIM_ADD, &n);
                    }
                    TranslateMessage(&m);
                    DispatchMessageW(&m);
                }
            }
            Shell_NotifyIconW(NIM_DELETE, &n);
        });
        rx.recv_timeout(std::time::Duration::from_secs(2))
            .ok()
            .map(Self)
    }
}
impl Drop for Tray {
    fn drop(&mut self) {
        unsafe {
            let hwnd = self.0 as HWND;
            let n = NOTIFYICONDATAW {
                cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
                hWnd: hwnd,
                uID: 1,
                ..Default::default()
            };
            Shell_NotifyIconW(NIM_DELETE, &n);
            PostMessageW(hwnd, WM_CLOSE, 0, 0);
        }
    }
}
