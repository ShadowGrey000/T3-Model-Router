//! The theme T3 Code uses, so the desktop app can match it. Reads two of T3's
//! files and changes neither.
use crate::store::s;
use serde_json::Value;
use std::{fs, path::Path};

/// How frames, labels and corners are drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Style {
    /// Strong frames with small labels.
    System24,
    /// The SHADOW variant of system24: thin frames, labels in brackets, monospace.
    Shadow,
    /// The look before 1.14: rounded cards without labels.
    Classic,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Theme {
    pub canvas: [u8; 3],
    pub accent: [u8; 3],
    pub style: Style,
}

impl Default for Theme {
    fn default() -> Self {
        Self { canvas: [0x14, 0x14, 0x14], accent: [0xbd, 0x8c, 0xda], style: Style::System24 }
    }
}

/// A theme to choose by name: system24's two, the router's own from before
/// 1.14, and the ones built into T3 Code
/// with an accent that is readable on their canvas.
pub struct Named {
    pub id: &'static str,
    pub name: &'static str,
    dark: [[u8; 3]; 2],
    light: [[u8; 3]; 2],
}

const fn named_theme(id: &'static str, name: &'static str, colors: [u32; 4]) -> Named {
    const fn rgb(c: u32) -> [u8; 3] {
        [(c >> 16) as u8, (c >> 8) as u8, c as u8]
    }
    Named { id, name, dark: [rgb(colors[0]), rgb(colors[1])], light: [rgb(colors[2]), rgb(colors[3])] }
}

pub const THEMES: [Named; 8] = [
    named_theme("shadow", "SHADOW", [0x0c0c0c, 0x79c7d6, 0xf2f4f5, 0x1f7488]),
    named_theme("system24", "system24", [0x141414, 0xbd8cda, 0xf4f4f4, 0x8046a6]),
    named_theme("classic", "Classic", [0x0d0f13, 0x62e0bf, 0xf4f6f9, 0x147a61]),
    named_theme("t3-chat", "T3 Chat", [0x1f1a24, 0xdb2777, 0xfdf7fd, 0xdb2777]),
    named_theme("grove", "Grove", [0x1b2821, 0x69d69a, 0xf3f7f4, 0x1b7d50]),
    named_theme("ocean", "Ocean", [0x17212b, 0x70b9ee, 0xf5f7f8, 0x2672af]),
    named_theme("ember", "Ember", [0x291e1a, 0xf09a64, 0xf9f7f5, 0xae552a]),
    named_theme("iris", "Iris", [0x1d1929, 0x9d7df2, 0xf8f7f9, 0x7253b9]),
];

impl Named {
    pub fn colors(&self, light: bool) -> Theme {
        let [canvas, accent] = if light { self.light } else { self.dark };
        let style = match self.id {
            "shadow" => Style::Shadow,
            "classic" => Style::Classic,
            _ => Style::System24,
        };
        Theme { canvas, accent, style }
    }
}

pub fn named(id: &str, light: bool) -> Option<Theme> {
    THEMES.iter().find(|t| t.id == id).map(|t| t.colors(light))
}

/// The active theme, or the system24 defaults when T3 names none or it cannot be read.
pub fn theme() -> Theme {
    crate::providers::data().map(|data| theme_in(&data)).unwrap_or_default()
}

fn theme_in(data: &Path) -> Theme {
    let load = |path: &Path| -> Option<Value> {
        let text = fs::read_to_string(path).ok()?;
        serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()
    };
    let settings = load(&data.join("settings.json")).unwrap_or_default();
    let id = s(&settings["defaultTheme"]);
    let safe = !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b));
    let Some(file) = safe.then(|| load(&data.join("themes").join(format!("{id}.json")))).flatten() else {
        let id = id.strip_prefix("t3-").filter(|v| *v != "chat").unwrap_or(id);
        return named(id, false).unwrap_or_default();
    };
    let usual = Theme::default();
    let color = |role: &str, usual| {
        [&file["variants"]["dark"][role], &file["variants"]["dark"]["colors"][role], &file["colors"][role], &file[role]]
            .into_iter()
            .find_map(|v| hex(s(v)))
            .unwrap_or(usual)
    };
    Theme {
        canvas: color("canvas", usual.canvas),
        accent: color("accent", usual.accent),
        style: if s(&file["css"]).contains("--hud-font") { Style::Shadow } else { Style::System24 },
    }
}

fn hex(text: &str) -> Option<[u8; 3]> {
    let digits = text.strip_prefix('#')?;
    let wide = match digits.len() {
        3 => digits.chars().flat_map(|c| [c, c]).collect(),
        6 | 8 => digits[..].to_owned(),
        _ => return None,
    };
    let part = |i: usize| u8::from_str_radix(wide.get(i..i + 2)?, 16).ok();
    Some([part(0)?, part(2)?, part(4)?])
}

#[test]
fn the_active_t3_theme_sets_the_colors() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path();
    assert_eq!(theme_in(data), Theme::default());
    fs::create_dir(data.join("themes")).unwrap();
    let choose = |id: &str| fs::write(data.join("settings.json"), serde_json::json!({"defaultTheme":id}).to_string()).unwrap();
    let write = |id: &str, v: Value| fs::write(data.join("themes").join(format!("{id}.json")), v.to_string()).unwrap();
    choose("shadow");
    write("shadow", serde_json::json!({"canvas":"#0c0c0c","accent":"#79c7d6","css":":root { --hud-font: x; }"}));
    assert_eq!(theme_in(data), Theme { canvas: [12; 3], accent: [0x79, 0xc7, 0xd6], style: Style::Shadow });
    write("mine", serde_json::json!({"canvas":"#fff","accent":"not a color","colors":{"canvas":"#eeeeee"}}));
    choose("mine");
    assert_eq!(theme_in(data), Theme { canvas: [0xee; 3], ..Theme::default() });
    choose("t3-grove");
    assert_eq!(theme_in(data).canvas, [0x1b, 0x28, 0x21]);
    choose("../settings");
    assert_eq!(theme_in(data), Theme::default());
}
