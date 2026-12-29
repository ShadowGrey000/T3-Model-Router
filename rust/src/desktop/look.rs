//! Colors, type and frames. They follow the theme T3 Code uses: neutral greys
//! mixed from its canvas, one accent, square corners and labeled frames. Classic
//! has rounded cards instead.
use super::*;
use router::appearance::{Style as Kind, Theme};
use std::sync::{LazyLock, RwLock};

#[derive(Clone, Copy, PartialEq)]
pub struct Look {
    pub bg: Color32,
    /// Behind the page list.
    pub nav: Color32,
    pub panel: Color32,
    pub raised: Color32,
    pub hover: Color32,
    pub line: Color32,
    /// Lines and arrows of the map.
    pub wire: Color32,
    /// Frame names.
    pub label: Color32,
    pub dim: Color32,
    pub text: Color32,
    pub bright: Color32,
    pub accent: Color32,
    /// Behind the active choice, behind a card that is on, and around it.
    pub deep: Color32,
    pub soft: Color32,
    pub edge: Color32,
    /// Text on the accent.
    pub ink: Color32,
    pub violet: Color32,
    pub coral: Color32,
    pub green: Color32,
    pub red: Color32,
    pub gold: Color32,
    pub frame: f32,
    pub shadow: bool,
    pub classic: bool,
    light: bool,
}

static LOOK: LazyLock<RwLock<Look>> = LazyLock::new(|| RwLock::new(Look::new(Theme::default())));

/// The colors in use now.
pub fn look() -> Look {
    *LOOK.read().unwrap_or_else(|e| e.into_inner())
}

/// A corner radius, which only Classic has.
pub fn round(radius: u8) -> u8 {
    if look().classic { radius } else { 0 }
}

/// The mark before a status line.
pub fn mark() -> &'static str {
    if look().classic { "●" } else { "■" }
}

fn brightness(c: Color32) -> f32 {
    (0.299 * f32::from(c.r()) + 0.587 * f32::from(c.g()) + 0.114 * f32::from(c.b())) / 255.
}

impl Look {
    pub fn new(theme: Theme) -> Self {
        let rgb = |c: [u8; 3]| Color32::from_rgb(c[0], c[1], c[2]);
        let (bg, accent) = (rgb(theme.canvas), rgb(theme.accent));
        let light = brightness(bg) > 0.5;
        let (shadow, classic) = (theme.style == Kind::Shadow, theme.style == Kind::Classic);
        let text = match (light, classic) {
            (false, true) => Color32::from_rgb(231, 236, 243),
            _ => Color32::from_gray(if light { 41 } else if shadow { 205 } else { 214 }),
        };
        let bright = if light { Color32::BLACK } else { Color32::WHITE };
        let grey = |t| bg.lerp_to_gamma(text, t);
        let tint = |t| bg.lerp_to_gamma(accent, t);
        // Signal colors keep their hue. On a light canvas they need more depth.
        let signal = |r, g, b| {
            let c = Color32::from_rgb(r, g, b);
            if light { c.lerp_to_gamma(Color32::BLACK, 0.45) } else { c }
        };
        let ink = match brightness(accent) > 0.45 {
            true if classic => Color32::BLACK.lerp_to_gamma(accent, 0.17),
            true => Color32::from_gray(16),
            false => Color32::WHITE,
        };
        let look = Self {
            bg,
            nav: if classic { grey(0.025) } else { bg },
            panel: grey(0.04),
            raised: grey(0.09),
            hover: grey(0.17),
            line: grey(if shadow { 0.21 } else { 0.15 }),
            wire: grey(0.34),
            label: grey(0.58),
            dim: grey(0.68),
            text,
            bright,
            accent,
            deep: tint(0.24),
            soft: tint(0.13),
            edge: tint(0.42),
            ink,
            violet: signal(171, 162, 251),
            coral: signal(240, 156, 122),
            green: signal(127, 207, 159),
            red: signal(240, 112, 112),
            gold: signal(246, 190, 115),
            frame: if shadow || classic { 1. } else { 2. },
            shadow,
            classic,
            light,
        };
        if !classic || light {
            return look;
        }
        let look = Self { deep: tint(0.27), soft: tint(0.09), edge: tint(0.32), ..look };
        // Its own canvas has cooler greys than a mix gives.
        if Some(theme.canvas) != router::appearance::named("classic", false).map(|t| t.canvas) {
            return look;
        }
        Self {
            nav: Color32::from_rgb(18, 20, 25),
            panel: Color32::from_rgb(24, 27, 33),
            raised: Color32::from_rgb(37, 42, 52),
            hover: Color32::from_rgb(50, 60, 73),
            line: Color32::from_rgb(45, 50, 61),
            wire: Color32::from_rgb(84, 95, 112),
            dim: Color32::from_rgb(153, 165, 184),
            ..look
        }
    }
}

/// Use a theme. Redraws only on a change.
pub fn apply(ctx: &eg::Context, theme: Theme, first: bool) {
    let next = Look::new(theme);
    let now = look();
    if next == now && !first {
        return;
    }
    *LOOK.write().unwrap_or_else(|e| e.into_inner()) = next;
    if first || next.shadow != now.shadow {
        fonts(ctx, next.shadow);
    }
    style(ctx, &next);
    ctx.request_repaint();
}

fn fonts(ctx: &eg::Context, mono: bool) {
    let mut fonts = FontDefinitions::default();
    let folder = PathBuf::from(std::env::var_os("WINDIR").unwrap_or_else(|| "C:\\Windows".into()))
        .join("Fonts");
    let mut load = |name: &str, file: &str, scale: f32| {
        let Ok(bytes) = std::fs::read(folder.join(file)) else { return false };
        let font = FontData::from_owned(bytes).tweak(FontTweak { scale, ..Default::default() });
        fonts.font_data.insert(name.into(), font.into());
        true
    };
    let segoe = load("Segoe", "segoeui.ttf", 1.);
    let symbols = load("Symbols", "seguisym.ttf", 1.);
    let semibold = load("Segoe Semibold", "seguisb.ttf", 1.);
    // Every letter is as wide as an m, so the same line needs a smaller size.
    let cascadia = mono && load("Cascadia Mono", "CascadiaMono.ttf", 0.9);
    let family = fonts.families.get_mut(&FontFamily::Proportional).unwrap();
    if segoe {
        family.insert(0, "Segoe".into());
    }
    if cascadia {
        family.insert(0, "Cascadia Mono".into());
    }
    if symbols {
        family.push("Symbols".into());
    }
    let mut heavy = family.clone();
    if cascadia {
        fonts.families.get_mut(&FontFamily::Monospace).unwrap().insert(0, "Cascadia Mono".into());
    } else if semibold {
        heavy.insert(0, "Segoe Semibold".into());
    }
    if cascadia || semibold {
        fonts.families.insert(FontFamily::Name("Semibold".into()), heavy);
    }
    if symbols {
        let mut icons = vec!["Symbols".to_owned()];
        icons.extend(fonts.families[&FontFamily::Proportional].iter().cloned());
        fonts.families.insert(FontFamily::Name("Icons".into()), icons);
    }
    ctx.set_fonts(fonts);
}

/// The typeface for icons, which other fonts draw in different sizes.
pub fn icons(ui: &Ui) -> FontFamily {
    let family = FontFamily::Name("Icons".into());
    if ui.fonts(|f| f.families().contains(&family)) { family } else { FontFamily::Proportional }
}

fn style(ctx: &eg::Context, l: &Look) {
    let mut v = if l.light { Visuals::light() } else { Visuals::dark() };
    v.panel_fill = l.bg;
    v.window_fill = l.panel;
    v.extreme_bg_color = l.bg;
    v.faint_bg_color = l.bg;
    // Set text per state. A global override also recolors placeholder text,
    // which makes empty inputs look like labels.
    v.widgets.noninteractive.fg_stroke.color = l.text;
    v.widgets.inactive.fg_stroke.color = l.text;
    v.widgets.hovered.fg_stroke.color = l.bright;
    v.widgets.active.fg_stroke.color = l.bright;
    v.widgets.open.fg_stroke.color = l.text;
    v.widgets.inactive.bg_stroke = Stroke::new(1_f32, l.line);
    v.selection.bg_fill = l.deep;
    v.selection.stroke = Stroke::new(1_f32, l.accent);
    v.widgets.noninteractive.bg_stroke.color = l.line;
    v.widgets.inactive.weak_bg_fill = l.raised;
    v.widgets.inactive.bg_fill = l.line;
    v.widgets.open.weak_bg_fill = l.raised;
    v.widgets.hovered.weak_bg_fill = l.hover;
    v.widgets.active.weak_bg_fill = l.deep;
    v.widgets.hovered.bg_stroke.color = l.accent;
    v.window_stroke = Stroke::new(l.frame, l.line);
    v.window_shadow = Shadow::NONE;
    v.popup_shadow = Shadow::NONE;
    let corner = |radius| CornerRadius::same(if l.classic { radius } else { 0 });
    v.window_corner_radius = corner(14);
    v.menu_corner_radius = corner(10);
    v.handle_shape = if l.classic { style::HandleShape::Circle } else { style::HandleShape::Rect { aspect_ratio: 0.45 } };
    v.slider_trailing_fill = true;
    for widget in [
        &mut v.widgets.noninteractive,
        &mut v.widgets.inactive,
        &mut v.widgets.hovered,
        &mut v.widgets.active,
        &mut v.widgets.open,
    ] {
        widget.corner_radius = corner(7);
    }
    // Only one theme is in use, whichever Windows prefers.
    ctx.set_theme(if l.light { eg::Theme::Light } else { eg::Theme::Dark });
    ctx.set_visuals(v);
    ctx.style_mut(|st| {
        st.spacing.item_spacing = vec2(9., 8.);
        st.spacing.button_padding = vec2(10., 6.);
        st.spacing.interact_size.y = 31.;
        st.spacing.window_margin = Margin::same(16);
        st.text_styles.insert(TextStyle::Body, FontId::proportional(14.));
        st.text_styles.insert(TextStyle::Button, FontId::proportional(14.));
    });
}

/// The frame around a whole part of the window. Classic has none there.
pub fn outer<R>(ui: &mut Ui, name: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    if look().classic { add(ui) } else { framed(ui, name, add) }
}

/// A frame with its name in the upper edge. It lights up under the pointer.
/// In Classic it is a card with its name above.
pub fn framed<R>(ui: &mut Ui, name: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    if look().classic {
        let (first, rest) = name.split_at(name.len().min(1));
        section(ui, &format!("{}{rest}", first.to_uppercase()));
        return card()
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                add(ui)
            })
            .inner;
    }
    // The name reaches above the edge.
    ui.add_space(7.);
    let shown = Frame::new()
        .inner_margin(Margin { left: 14, right: 14, top: 15, bottom: 12 })
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        });
    let l = look();
    let rect = shown.response.rect;
    let hot = ui.rect_contains_pointer(rect);
    ui.painter().rect_stroke(
        rect,
        0,
        Stroke::new(l.frame, if hot { l.accent } else { l.line }),
        StrokeKind::Inside,
    );
    let name = if l.shadow { format!("[{}]", name.to_uppercase()) } else { name.to_owned() };
    let color = if hot { l.accent } else { l.label };
    let galley = ui.painter().layout_no_wrap(name, FontId::proportional(12.), color);
    let at = pos2(rect.left() + 14., rect.top() + l.frame / 2. - galley.size().y / 2.);
    let gap = Rect::from_min_size(at, galley.size()).expand2(vec2(5., 0.));
    ui.painter().rect_filled(gap, 0, l.bg);
    ui.painter().galley(at, galley, color);
    shown.inner
}

/// A heading in the accent color, after the ones in T3's chats. Plain in Classic.
pub fn heading(ui: &mut Ui, text: &str, size: f32) {
    let l = look();
    if l.classic {
        ui.label(bold(ui, text, if size > 16. { size * 1.25 } else { size }));
        return;
    }
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = size * 0.4;
        ui.label(bold(ui, "#", size).color(l.accent.gamma_multiply(0.5)));
        ui.label(bold(ui, text, size).color(l.accent));
    });
}
