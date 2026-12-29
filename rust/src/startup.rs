//! Starting the app with Windows, through the user's own Run key.
use std::path::Path;
use windows_sys::Win32::{Foundation::ERROR_FILE_NOT_FOUND, System::Registry::*};

const KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const NAME: &str = "T3 Model Router";
const HIDDEN: &str = " --hidden";

fn wide(t: &str) -> Vec<u16> {
    t.encode_utf16().chain([0]).collect()
}

/// Whether this copy starts with Windows, and if so whether it starts hidden.
pub fn state() -> Option<bool> {
    let mut buffer = [0u16; 2048];
    let mut size = std::mem::size_of_val(&buffer) as u32;
    let code = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, wide(KEY).as_ptr(), wide(NAME).as_ptr(), RRF_RT_REG_SZ,
            std::ptr::null_mut(), buffer.as_mut_ptr().cast(), &mut size)
    };
    let text = String::from_utf16_lossy(&buffer[..(size as usize / 2).saturating_sub(1).min(buffer.len())]);
    parse(&text, &std::env::current_exe().ok()?).filter(|_| code == 0)
}

fn parse(command: &str, exe: &Path) -> Option<bool> {
    let ours = format!("\"{}\"", exe.display()).to_lowercase();
    command.to_lowercase().starts_with(&ours).then(|| command.ends_with(HIDDEN))
}

fn command(exe: &Path, root: &Path, hidden: bool) -> String {
    // A closing backslash would escape the quote after it.
    let root = root.display().to_string();
    let root = root.trim_end_matches('\\');
    format!("\"{}\" --root \"{root}\"{}", exe.display(), if hidden { HIDDEN } else { "" })
}

/// Start with Windows from now on, hidden or not, or stop doing so.
pub fn set(root: &Path, start: Option<bool>) -> std::io::Result<()> {
    let (key, name) = (wide(KEY), wide(NAME));
    let code = match start {
        Some(hidden) => {
            let value = wide(&command(&std::env::current_exe()?, root, hidden));
            unsafe {
                RegSetKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), REG_SZ,
                    value.as_ptr().cast(), std::mem::size_of_val(&value[..]) as u32)
            }
        }
        None => match unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr()) } {
            ERROR_FILE_NOT_FOUND => 0,
            code => code,
        },
    };
    if code == 0 { Ok(()) } else { Err(std::io::Error::from_raw_os_error(code as i32)) }
}

#[test]
fn only_this_copy_counts_as_started_with_windows() {
    let exe = Path::new(r"C:\My Apps\Router.exe");
    for hidden in [true, false] {
        assert_eq!(parse(&command(exe, Path::new(r"C:\My Apps\"), hidden), exe), Some(hidden));
    }
    assert_eq!(command(exe, Path::new(r"C:\My Apps\"), true), r#""C:\My Apps\Router.exe" --root "C:\My Apps" --hidden"#);
    assert_eq!(parse(r#""D:\Other\Router.exe" --hidden"#, exe), None);
    assert_eq!(parse("", exe), None);
}
