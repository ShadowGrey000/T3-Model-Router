use eframe::egui::{Context, ViewportCommand};
use std::ptr::{null, null_mut};
use crate::icon;
use std::sync::{Mutex, OnceLock, atomic::{AtomicBool, AtomicIsize, AtomicUsize, Ordering}};
use windows_sys::Win32::{
    Foundation::*,
    System::LibraryLoader::GetModuleHandleW,
    UI::{Shell::*, WindowsAndMessaging::*},
};
static CTX: OnceLock<Context> = OnceLock::new();
/// The title of the app window.
pub const TITLE: &str = "T3 Model Router";
const EVENT: u32 = WM_APP + 10;
/// The hidden window that owns the tray icon, or 0 without one.
static OWNER: AtomicIsize = AtomicIsize::new(0);
/// The page to open for the notification on screen, and the page a click asked for.
static TARGET: AtomicUsize = AtomicUsize::new(usize::MAX);
static CLICKED: AtomicUsize = AtomicUsize::new(usize::MAX);

/// Plate and mark of the tray icon. The app sets them from its theme.
static COLORS: Mutex<([u8; 3], [u8; 3])> = Mutex::new((icon::PLATE, icon::INK));
/// Set while the app is told to end, not only to close its window.
static QUITTING: AtomicBool = AtomicBool::new(false);

pub fn quitting() -> bool {
    QUITTING.load(Ordering::Relaxed)
}
pub fn set_quitting(on: bool) {
    QUITTING.store(on, Ordering::Relaxed);
}
unsafe fn tray_icon() -> HICON {
    unsafe {
        let size = GetSystemMetrics(SM_CXSMICON).clamp(16, 64);
        let (plate, ink) = *COLORS.lock().unwrap_or_else(|e| e.into_inner());
        let mut color = icon::icon(size as u32, plate, ink);
        for pixel in color.as_chunks_mut::<4>().0 {
            pixel.swap(0, 2);
        }
        // Alpha in the color bitmap decides transparency, so the mask stays empty.
        let mask = vec![0u8; ((size + 15) / 16 * 2 * size) as usize];
        let handle = CreateIcon(
            null_mut(),
            size,
            size,
            1,
            32,
            mask.as_ptr(),
            color.as_ptr(),
        );
        if handle.is_null() {
            LoadIconW(null_mut(), IDI_APPLICATION)
        } else {
            handle
        }
    }
}

pub fn is_running() -> bool {
    let class = wide("T3RouterNotify");
    unsafe { !FindWindowW(class.as_ptr(), class.as_ptr()).is_null() }
}

/// Bring a running app to the front. Returns false when none is running.
pub fn show_running() -> anyhow::Result<bool> {
    let class = wide("T3RouterNotify");
    unsafe {
        let window = FindWindowW(class.as_ptr(), class.as_ptr());
        if window.is_null() {
            return Ok(false);
        }
        // Only the program the user just started may pass on the foreground.
        AllowSetForegroundWindow(ASFW_ANY);
        // Use the same restore path as a left click on the tray icon.
        if PostMessageW(window, EVENT, 1, WM_LBUTTONUP as LPARAM) == 0 {
            return Err(std::io::Error::last_os_error().into());
        }
    }
    Ok(true)
}

pub fn open_router(root: &std::path::Path) -> anyhow::Result<()> {
    if show_running()? {
        return Ok(());
    }
    let dist = root.join("rust/dist/Router.exe");
    let app = if dist.is_file() {
        dist
    } else {
        root.join("Router.exe")
    };
    std::process::Command::new(app)
        .arg("--root")
        .arg(root)
        .current_dir(root)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()?;
    Ok(())
}
fn wide(t: &str) -> Vec<u16> {
    t.encode_utf16().chain([0]).collect()
}
/// Finds this app's main window, visible or not.
unsafe extern "system" fn main_window(window: HWND, found: LPARAM) -> i32 {
    let mut process = 0;
    let mut title = [0u16; 64];
    unsafe {
        GetWindowThreadProcessId(window, &mut process);
        let length = GetWindowTextW(window, title.as_mut_ptr(), title.len() as i32);
        if process == std::process::id() && String::from_utf16_lossy(&title[..length.max(0) as usize]) == TITLE {
            *(found as *mut HWND) = window;
            return 0;
        }
    }
    1
}
fn restore() {
    // Windows sends no redraws to a hidden window, and without one the commands
    // below would wait forever. So show the window first.
    let mut window: HWND = null_mut();
    unsafe {
        EnumWindows(Some(main_window), &raw mut window as LPARAM);
        if !window.is_null() {
            ShowWindow(window, if IsIconic(window) != 0 { SW_RESTORE } else { SW_SHOW });
            SetForegroundWindow(window);
        }
    }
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
                NIN_BALLOONUSERCLICK => {
                    CLICKED.store(TARGET.load(Ordering::Relaxed), Ordering::Relaxed);
                    restore()
                }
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
                        set_quitting(true);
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
/// Show a Windows notification. A click on it opens the app on `page`. Nothing
/// shows while the user already looks at the app. Returns whether Windows took it.
pub fn notify(title: &str, text: &str, page: usize) -> bool {
    let owner = OWNER.load(Ordering::Relaxed);
    if owner == 0 || in_front() {
        return false;
    }
    TARGET.store(page, Ordering::Relaxed);
    let mut n = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: owner as HWND,
        uID: 1,
        uFlags: NIF_INFO,
        dwInfoFlags: NIIF_USER | NIIF_RESPECT_QUIET_TIME,
        ..Default::default()
    };
    fill(&mut n.szInfoTitle, title);
    fill(&mut n.szInfo, text);
    unsafe { Shell_NotifyIconW(NIM_MODIFY, &n) != 0 }
}
/// Copy text into a fixed field, cut at a whole character. The end stays zero.
fn fill(field: &mut [u16], text: &str) {
    let mut at = 0;
    for c in text.chars() {
        let end = at + c.len_utf16();
        if end >= field.len() {
            break;
        }
        c.encode_utf16(&mut field[at..end]);
        at = end;
    }
}
fn in_front() -> bool {
    let mut process = 0;
    unsafe { GetWindowThreadProcessId(GetForegroundWindow(), &mut process) };
    process == std::process::id()
}
/// The page that a clicked notification asked for.
pub fn take_click() -> Option<usize> {
    Some(CLICKED.swap(usize::MAX, Ordering::Relaxed)).filter(|page| *page != usize::MAX)
}
pub struct Tray(isize);
impl Tray {
    /// Draw the icon in other colors.
    pub fn recolor(&self, plate: [u8; 3], ink: [u8; 3]) {
        *COLORS.lock().unwrap_or_else(|e| e.into_inner()) = (plate, ink);
        unsafe {
            let handle = tray_icon();
            let n = NOTIFYICONDATAW {
                cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
                hWnd: self.0 as HWND,
                uID: 1,
                uFlags: NIF_ICON,
                hIcon: handle,
                ..Default::default()
            };
            // The shell keeps a copy.
            Shell_NotifyIconW(NIM_MODIFY, &n);
            DestroyIcon(handle);
        }
    }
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
                hIcon: tray_icon(),
                ..Default::default()
            };
            let title = wide("T3 Model Router");
            n.szTip[..title.len()].copy_from_slice(&title);
            if Shell_NotifyIconW(NIM_ADD, &n) == 0 {
                return;
            }
            OWNER.store(hwnd as isize, Ordering::Relaxed);
            if tx.send(hwnd as isize).is_ok() {
                let restart = RegisterWindowMessageW(wide("TaskbarCreated").as_ptr());
                let mut m = MSG::default();
                while GetMessageW(&mut m, null_mut(), 0, 0) > 0 {
                    if m.message == restart {
                        n.hIcon = tray_icon();
                        Shell_NotifyIconW(NIM_ADD, &n);
                    }
                    TranslateMessage(&m);
                    DispatchMessageW(&m);
                }
            }
            OWNER.store(0, Ordering::Relaxed);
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

#[test]
fn a_long_notification_is_cut_at_a_whole_character() {
    let mut field = [0u16; 4];
    fill(&mut field, "ab😀");
    assert_eq!(field, [97, 98, 0, 0]);
    fill(&mut field, "a😀b");
    assert_eq!(String::from_utf16_lossy(&field[..3]), "a😀");
    assert_eq!(field[3], 0);
}
