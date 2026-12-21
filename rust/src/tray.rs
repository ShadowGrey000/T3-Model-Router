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

/// The app mark as straight RGBA, shared by the window and the tray.
pub fn icon(size: u32) -> Vec<u8> {
    const MINT: [f32; 3] = [100., 224., 193.];
    const INK: [f32; 3] = [11., 38., 35.];
    let scale = 34. / size as f32;
    let dot = |x: f32, y: f32, cx: f32, cy: f32| (x - cx).hypot(y - cy);
    let line = |x: f32, y: f32, (ax, ay): (f32, f32), (bx, by): (f32, f32)| {
        let (dx, dy) = (bx - ax, by - ay);
        let t = (((x - ax) * dx + (y - ay) * dy) / (dx * dx + dy * dy)).clamp(0., 1.);
        dot(x, y, ax + t * dx, ay + t * dy)
    };
    // One pixel of smoothing around each edge.
    let cover = |distance: f32| (0.5 - distance / scale).clamp(0., 1.);
    let mut pixels = Vec::with_capacity((size * size * 4) as usize);
    for row in 0..size {
        for col in 0..size {
            let x = (col as f32 + 0.5) * scale;
            let y = (row as f32 + 0.5) * scale;
            let (qx, qy) = ((x - 17.).abs() - 8., (y - 17.).abs() - 8.);
            let plate = qx.max(0.).hypot(qy.max(0.)) + qx.max(qy).min(0.) - 9.;
            let mark = (dot(x, y, 10., 17.) - 3.8)
                .min(dot(x, y, 24., 10.) - 3.2)
                .min(dot(x, y, 24., 24.) - 3.2)
                .min(line(x, y, (10., 17.), (24., 10.)) - 1.1)
                .min(line(x, y, (10., 17.), (24., 24.)) - 1.1);
            let ink = cover(mark);
            for i in 0..3 {
                pixels.push((MINT[i] + (INK[i] - MINT[i]) * ink) as u8);
            }
            pixels.push((cover(plate) * 255.) as u8);
        }
    }
    pixels
}
unsafe fn tray_icon() -> HICON {
    unsafe {
        let size = GetSystemMetrics(SM_CXSMICON).clamp(16, 64);
        let mut color = icon(size as u32);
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

#[test]
fn icon_has_transparent_corners_and_a_solid_center() {
    let pixels = icon(32);
    assert_eq!(pixels.len(), 32 * 32 * 4);
    assert_eq!(pixels[3], 0);
    assert_eq!(pixels[(16 * 32 + 16) * 4 + 3], 255);
}

pub fn open_router(root: &std::path::Path) -> anyhow::Result<()> {
    let class = wide("T3RouterNotify");
    unsafe {
        let window = FindWindowW(class.as_ptr(), class.as_ptr());
        if !window.is_null() {
            // Use the same restore path as a left click on the tray icon.
            if PostMessageW(window, EVENT, 1, WM_LBUTTONUP as LPARAM) == 0 {
                return Err(std::io::Error::last_os_error().into());
            }
            return Ok(());
        }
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
                hIcon: tray_icon(),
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
