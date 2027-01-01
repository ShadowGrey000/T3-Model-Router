//! Whether GitHub has a newer release. The request names no user, account or project.
use anyhow::{Context, Result, ensure};
use std::{os::windows::process::CommandExt, process::{Command, Stdio}};

pub const PAGE: &str = "https://github.com/ShadowGrey000/T3-Model-Router/releases/latest";

/// The newest release when it is newer than this app, such as "1.17.0".
pub fn newer() -> Result<Option<String>> {
    let system = std::env::var_os("SystemRoot").context("No Windows folder")?;
    // GitHub answers with the address of the newest release. Nothing is downloaded.
    let out = Command::new(std::path::Path::new(&system).join("System32").join("curl.exe"))
        .args(["--silent", "--head", "--proto", "=https", "--max-time", "15", "--output", "NUL", "--write-out", "%{redirect_url}", PAGE])
        .creation_flags(0x08000000)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()?;
    ensure!(out.status.success(), "GitHub did not answer");
    let found = tag(&String::from_utf8_lossy(&out.stdout)).context("No release found")?;
    Ok((version(&found) > version(env!("CARGO_PKG_VERSION"))).then_some(found))
}

fn tag(address: &str) -> Option<String> {
    let base = PAGE.strip_suffix("latest")?;
    let tag = address.trim().strip_prefix(base)?.strip_prefix("tag/v")?;
    version(tag).is_some().then(|| tag.to_owned())
}

/// Only plain releases count. A test release such as 2.0.0-beta does not.
fn version(text: &str) -> Option<[u32; 3]> {
    let parts: Vec<u32> = text.split('.').map(|n| n.parse().ok()).collect::<Option<_>>()?;
    parts.try_into().ok()
}

#[test]
fn a_release_address_gives_its_version() {
    let at = |name: &str| tag(&PAGE.replace("latest", &format!("tag/{name}")));
    assert_eq!(at("v1.17.0\n").as_deref(), Some("1.17.0"));
    for other in ["v2.0.0-beta", "nightly", "v1.2"] {
        assert_eq!(at(other), None);
    }
    assert_eq!(tag("https://example.com/releases/tag/v9.0.0"), None);
    assert!(version("1.10.0") > version("1.9.9"));
}
