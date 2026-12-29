#![windows_subsystem = "windows"]
use anyhow::Result;
use eframe::egui::{self as eg, *};
use router::{
    doctor::{self, Check, State},
    engine, live, mission_profiles as profiles,
    providers::{self, Usage},
    store::{self, Store, rows, s},
    tray::Tray,
};
use serde_json::{Value as V, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

#[path = "../desktop/activity_sync.rs"]
mod activity_sync;
#[path = "../desktop/assist.rs"]
mod assist;
#[path = "../desktop/custom.rs"]
mod custom;
#[path = "../desktop/dashboard_cards.rs"]
mod dashboard_cards;
#[path = "../desktop/dashboard_filters.rs"]
mod dashboard_filters;
#[path = "../desktop/dashboard_state.rs"]
mod dashboard_state;
#[path = "../desktop/look.rs"]
mod look;
#[path = "../desktop/map.rs"]
mod map;
#[path = "../desktop/now.rs"]
mod now;
#[path = "../desktop/prefs.rs"]
mod prefs;
use look::{framed, heading, look, mark, outer, round};

const GENERAL: usize = 0;
const ACCOUNTS: usize = 1;
const MODELS: usize = 2;
const MISSION: usize = 3;
const USAGE: usize = 4;
const HISTORY: usize = 5;
const SETTINGS: usize = 6;
/// The smallest window that shows every page in full, before text size.
const MIN_SIZE: Vec2 = vec2(990., 590.);
struct Page {
    title: &'static str,
    icon: &'static str,
    about: &'static str,
}
const PAGES: [Page; 7] = [
    Page { title: "General", icon: "⚙", about: "What happens to each prompt, with the settings for every step" },
    Page { title: "Accounts", icon: "◎", about: "Which accounts new tasks use, and in what order" },
    Page { title: "Models", icon: "≡", about: "The model and reasoning effort for each kind of task" },
    Page { title: "Mission", icon: "▷", about: "The steps each prompt follows in Mission mode" },
    Page { title: "Usage", icon: "◔", about: "Remaining provider limits, with reset times in local time" },
    Page { title: "History", icon: "↺", about: "Your prompts, their steps and results" },
    Page { title: "App settings", icon: "◐", about: "Theme, window and startup. Changes apply at once" },
];
#[derive(Clone, Copy, PartialEq)]
enum ModelView {
    All,
    Custom,
}
fn highlight(t: &str) -> Button<'_> {
    Button::new(RichText::new(t).color(look().ink).strong())
        .fill(look().accent)
        .min_size(vec2(90., 30.))
}
/// The semibold typeface, or the usual one where Windows does not have it.
fn heavy(ui: &Ui) -> FontFamily {
    let family = FontFamily::Name("Semibold".into());
    if ui.fonts(|f| f.families().contains(&family)) { family } else { FontFamily::Proportional }
}
fn bold(ui: &Ui, t: impl Into<String>, size: f32) -> RichText {
    RichText::new(t).family(heavy(ui)).size(size).strong()
}
/// One figure with its name. Tiles that can be pressed light up on hover.
fn tile(ui: &mut Ui, width: f32, name: &str, value: &str, color: Color32, active: Option<bool>) -> Response {
    let sense = if active.is_some() { Sense::click() } else { Sense::hover() };
    let (rect, response) = ui.allocate_exact_size(vec2(width, 54.), sense);
    let label = format!("{name}: {value}");
    response.widget_info(|| match active {
        Some(on) => WidgetInfo::selected(WidgetType::SelectableLabel, true, on, &label),
        None => WidgetInfo::labeled(WidgetType::Label, true, &label),
    });
    let on = active == Some(true);
    let hot = active.is_some() && (response.hovered() || response.has_focus());
    ui.painter().rect(
        rect,
        round(10),
        if on { look().soft } else { look().panel },
        Stroke::new(1_f32, if on || hot { look().accent } else { look().line }),
        StrokeKind::Inside,
    );
    let paint = ui.painter().with_clip_rect(rect.shrink2(vec2(10., 0.)));
    let left = rect.left() + 12.;
    paint.text(pos2(left, rect.top() + 17.), Align2::LEFT_CENTER, name, FontId::proportional(12.), look().dim);
    paint.text(pos2(left, rect.top() + 36.), Align2::LEFT_CENTER, value, FontId::new(17., heavy(ui)), color);
    if active.is_some() { response.on_hover_cursor(CursorIcon::PointingHand) } else { response }
}
/// Tile width that fills a row with as many tiles as fit, up to a maximum.
fn tile_width(ui: &Ui, least: f32, most: usize) -> f32 {
    let gap = ui.spacing().item_spacing.x;
    let width = ui.available_width();
    let count = (((width + gap) / (least + gap)) as usize).clamp(1, most);
    ((width - gap * (count - 1) as f32) / count as f32).floor()
}
/// Time left until a moment, in its two largest units.
fn until(value: &str, now: chrono::DateTime<chrono::Utc>) -> Option<String> {
    let minutes = (chrono::DateTime::parse_from_rfc3339(value).ok()?.with_timezone(&chrono::Utc) - now)
        .num_minutes();
    Some(match (minutes / 1440, minutes / 60 % 24, minutes % 60) {
        _ if minutes < 1 => "now".into(),
        (0, 0, m) => format!("in {m}m"),
        (0, h, m) => format!("in {h}h {m:02}m"),
        (d, h, _) => format!("in {d}d {h}h"),
    })
}
/// The app mark in the colors of the theme.
fn logo(ui: &mut Ui, size: f32) {
    let (r, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    let k = size / 34.;
    let paint = ui.painter();
    paint.rect_filled(r, 9. * k * f32::from(round(1)), look().accent);
    let p = |x: f32, y: f32| r.min + vec2(x, y) * k;
    for pt in [p(24., 10.), p(24., 24.)] {
        paint.line_segment([p(10., 17.), pt], Stroke::new(2. * k, look().ink));
        paint.circle_filled(pt, 3. * k, look().ink);
    }
    paint.circle_filled(p(10., 17.), 3.8 * k, look().ink);
}
/// A small mark: square, or round in Classic.
fn square(paint: &Painter, center: Pos2, half: f32, color: Color32) {
    if look().classic {
        paint.circle_filled(center, half, color);
        return;
    }
    paint.rect_filled(Rect::from_center_size(center, Vec2::splat(half * 1.8)), 0, color);
}
fn small(ui: &mut Ui, t: impl Into<String>) {
    ui.label(RichText::new(t).color(look().dim).size(12.));
}
fn card() -> Frame {
    Frame::new()
        .fill(look().panel)
        .stroke(Stroke::new(1_f32, look().line))
        .corner_radius(round(12))
        .inner_margin(14)
}
/// egui points the arrow up when the menu would open upwards, which reads as a
/// different state. Every menu here keeps the same arrow.
fn combo(id: impl std::hash::Hash) -> ComboBox {
    ComboBox::from_id_salt(id).icon(|ui, rect, visuals, _, _| {
        let rect = Rect::from_center_size(rect.center(), rect.size() * vec2(0.7, 0.45));
        ui.painter().add(Shape::convex_polygon(
            vec![rect.left_top(), rect.right_top(), rect.center_bottom()],
            visuals.fg_stroke.color,
            Stroke::NONE,
        ));
    })
}
/// Short rounded status label.
fn pill(ui: &mut Ui, text: &str, color: Color32) -> Response {
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), FontId::proportional(12.), color);
    let size = vec2(galley.size().x + 16., 20.);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, text));
    ui.painter()
        .rect_filled(rect, round(10), color.gamma_multiply(0.14));
    ui.painter()
        .galley(rect.center() - galley.size() / 2., galley, color);
    response
}
/// One setting: its name and effect on the left, its control on the right.
fn row<R>(ui: &mut Ui, title: &str, effect: &str, control: impl FnOnce(&mut Ui) -> R) -> R {
    row_with(ui, title, effect, 170., control)
}
/// A setting whose control needs `space`.
fn row_with<R>(ui: &mut Ui, title: &str, effect: &str, space: f32, control: impl FnOnce(&mut Ui) -> R) -> R {
    ui.horizontal(|ui| {
        let width = (ui.available_width() - space).max(260.);
        ui.vertical(|ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing.y = 2.;
            ui.label(bold(ui, title, 14.));
            ui.add(Label::new(RichText::new(effect).color(look().dim).size(12.5)).wrap());
        });
        ui.with_layout(Layout::right_to_left(Align::Center), control)
            .inner
    })
    .inner
}
/// A group of choices where one is always active.
fn segmented<T: Copy + PartialEq>(ui: &mut Ui, value: &mut T, options: &[(T, &str, &str)]) -> bool {
    let before = *value;
    let mirrored = ui.layout().prefer_right_to_left();
    Frame::new()
        .fill(look().bg)
        .stroke(Stroke::new(1_f32, look().line))
        .corner_radius(round(9))
        .inner_margin(3)
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 2.;
            ui.horizontal(|ui| {
                for i in 0..options.len() {
                    let (choice, label, hint) = options[if mirrored { options.len() - 1 - i } else { i }];
                    let response = ui.selectable_value(value, choice, label);
                    if !hint.is_empty() {
                        response.on_hover_text(hint);
                    }
                }
            });
        });
    *value != before
}
/// The switch at the top of a page that turns its settings on or off.
fn master(ui: &mut Ui, title: &str, effect: &str, on: bool) -> bool {
    let clicked = card()
        .fill(if on { look().soft } else { look().panel })
        .stroke(Stroke::new(1_f32, if on { look().edge } else { look().line }))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            row(ui, title, effect, |ui| {
                let clicked = toggle(ui, on, title);
                pill(ui, if on { "On" } else { "Off" }, if on { look().accent } else { look().dim });
                clicked
            })
        })
        .inner;
    ui.add_space(4.);
    clicked
}
fn step_button(symbol: &str) -> Button<'_> {
    Button::new(symbol).min_size(vec2(28., 30.))
}
fn input<'a>(text: &'a mut String, hint: &str) -> TextEdit<'a> {
    TextEdit::singleline(text)
        .hint_text(hint.to_owned())
        .margin(Margin::symmetric(9, 6))
}
fn provider(driver: &str) -> (&str, Color32) {
    match driver {
        "codex" => ("ChatGPT", look().green),
        "antigravity" => ("Antigravity", look().violet),
        "claudeAgent" => ("Claude", look().coral),
        other => (other, look().dim),
    }
}
/// Gateways such as OpenRouter run on T3's Claude agent but serve other vendors.
fn badge(ui: &mut Ui, account: &V, label: &str) {
    let gateway = account["Driver"] == "claudeAgent"
        && (account["Models"]
            .as_object()
            .is_some_and(|m| m.keys().any(|id| id.contains('/')))
            || rows(&account["CustomModels"])
                .iter()
                .any(|id| s(id).contains('/')));
    if gateway {
        pill(ui, "Gateway", look().dim).on_hover_text("Other vendors' models, run by T3's Claude agent.");
        return;
    }
    let (name, color) = provider(s(&account["Driver"]));
    if name != label {
        pill(ui, name, color);
    }
}
/// Reader-friendly names for saved values.
fn caption(value: &str) -> &str {
    match value {
        "ConfirmFirst" => "Ask first",
        "auto" => "Auto",
        "default" => "Default",
        other => other,
    }
}
fn grouped(n: i64) -> String {
    let digits = n.unsigned_abs().to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    if n < 0 { format!("-{out}") } else { out }
}
fn level(left: f32) -> Color32 {
    if left <= 10. {
        look().red
    } else if left <= 25. {
        look().gold
    } else {
        look().accent
    }
}
fn local_time(value: &str, format: &str) -> Option<String> {
    chrono::DateTime::parse_from_rfc3339(value)
        .ok()
        .map(|t| t.with_timezone(&chrono::Local).format(format).to_string())
}
fn section(ui: &mut Ui, t: &str) {
    ui.add_space(11.);
    heading(ui, t, 16.);
    ui.add_space(4.);
}
fn choose(
    ui: &mut Ui,
    id: &str,
    v: &mut V,
    values: impl IntoIterator<Item = impl AsRef<str>>,
    w: f32,
) {
    let help = match id {
        name if name.starts_with("priority-") => "High accounts are tried first. AI preferences apply within the same tier.",
        _ => "",
    };
    let response = combo(id)
        .selected_text(caption(s(v)))
        .width(w)
        .truncate()
        .show_ui(ui, |ui| {
            for item in values {
                let val = item.as_ref();
                ui.selectable_value(v, json!(val), caption(val));
            }
        })
        .response;
    if !help.is_empty() {
        response.on_hover_text(help);
    }
}
fn state_color(state: &str) -> Color32 {
    match state {
        "Review" => look().gold,
        "Done" => look().accent,
        "Ready" => look().violet,
        _ => look().dim,
    }
}
fn project(v: &V) -> &str {
    match s(&v["workspace"]) {
        "" => "Default project",
        path => path,
    }
}
fn result(ui: &mut Ui, id: usize, t: &V) {
    if s(&t["handoff"]).is_empty() && s(&t["receipt"]).is_empty() {
        return;
    }
    ui.push_id(("result", id), |ui| {
        ui.collapsing("Result and handoff", |ui| {
            for key in ["handoff", "receipt"] {
                if !s(&t[key]).is_empty() {
                    ui.add(Label::new(RichText::new(s(&t[key])).color(look().dim).size(12.)).wrap());
                }
            }
        })
    });
}
/// An ordered script with the steps the selected workflow would add around one
/// change: enabled checks only, custom step prompts as goals, classes from the workflow.
fn workflow_script(b: &V, r: &V) -> V {
    let style = profiles::style(b, r);
    let class = |kind: &str| {
        rows(&r["RulesByKind"])
            .iter()
            .find(|rule| rule["Kind"] == kind)
            .map_or("Build", |rule| s(&rule["Profile"]))
            .to_owned()
    };
    let step = |p: &engine::StepPrompt| {
        let custom = r["StepPrompts"][style][p.slot].as_str().map(str::trim).unwrap_or("");
        let goal = if custom.is_empty() { p.default } else { custom };
        // A script step always runs, so there is no matched risk term to insert.
        let goal = goal.replace("{risk} ", "").replace("{risk}", "");
        json!({"Kind":p.kind,"Profile":class(p.kind),"Goal":goal})
    };
    let prompts = engine::step_prompts(style);
    let enabled = |p: &&engine::StepPrompt| r[p.switch] == true && p.slot != "Fix";
    let mut steps: Vec<V> = prompts
        .iter()
        .filter(enabled)
        .filter(|p| matches!(p.slot, "Inspect" | "Plan"))
        .map(step)
        .collect();
    steps.push(json!({"Kind":"Change","Profile":class("Change"),
        "Goal":"Implement the requested changes within the user's constraints."}));
    steps.extend(
        prompts
            .iter()
            .filter(enabled)
            .filter(|p| matches!(p.slot, "Verify" | "Review"))
            .map(step),
    );
    json!(steps)
}
fn usage_group(driver: &str) -> &'static str {
    match driver {
        "codex" => "ChatGPT",
        "antigravity" => "Antigravity",
        "claudeAgent" => "Claude",
        _ => "Other accounts",
    }
}
/// One limit of an account as the Accounts page shows it.
struct Meter {
    quota: router::providers::Quota,
    left: f32,
    /// The level routing switches at, if it looks at this limit early.
    mark: Option<i64>,
    /// Whether levels per limit are in use, for this limit too, and set.
    custom: bool,
    editable: bool,
    own: bool,
}
/// An account's limits side by side. Returns the levels the user changed, where
/// None goes back to the shared one.
fn usage_bars(ui: &mut Ui, alias: &str, meters: &[Meter], reading: bool) -> Vec<(String, Option<i64>)> {
    const INDENT: f32 = 50.;
    let mut changed = vec![];
    if meters.is_empty() {
        ui.horizontal(|ui| {
            ui.add_space(INDENT);
            small(ui, if reading { "Checking limits…" } else { "No limits reported" });
        });
        return changed;
    }
    const GAP: f32 = 18.;
    let space = ui.available_width() - INDENT;
    let columns = (((space + GAP) / (150. + GAP)) as usize).clamp(1, 4).min(meters.len());
    let width = ((space - GAP * (columns - 1) as f32) / columns as f32).floor();
    for line in meters.chunks(columns) {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 0.;
            ui.add_space(INDENT);
            for (i, m) in line.iter().enumerate() {
                if i > 0 {
                    ui.add_space(GAP);
                }
                ui.allocate_ui_with_layout(vec2(width, 0.), Layout::top_down(Align::Min), |ui| {
                    ui.set_width(width);
                    ui.spacing_mut().item_spacing = vec2(8., 0.);
                    ui.spacing_mut().interact_size.y = 16.;
                    if let Some(percent) = usage_bar(ui, alias, m, width) {
                        changed.push((m.quota.id.clone(), percent));
                    }
                });
            }
        });
    }
    changed
}
fn usage_bar(ui: &mut Ui, alias: &str, m: &Meter, width: f32) -> Option<Option<i64>> {
    let mut changed = None;
    let reached = !m.quota.third_party && m.left <= m.mark.unwrap_or(0) as f32;
    let color = if reached && m.left > 10. { look().gold } else { level(m.left) };
    let title = m.quota.title();
    let wait = until(&m.quota.reset, chrono::Utc::now());
    ui.horizontal(|ui| {
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let alert = reached || m.left <= 25.;
            ui.label(
                RichText::new(format!("{:.0}% left", m.left))
                    .size(12.)
                    .color(if alert { color } else { look().text }),
            );
            if width > 240. && let Some(wait) = &wait {
                small(ui, format!("resets {wait}"));
            }
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                ui.add(Label::new(RichText::new(&title).size(12.)).truncate());
            });
        });
    });
    let sense = if m.editable { Sense::click_and_drag() } else { Sense::hover() };
    let (rect, response) = ui.allocate_exact_size(vec2(width, 17.), sense);
    let track = Rect::from_center_size(rect.center(), vec2(width, 5.));
    let mut mark = m.mark;
    if m.editable {
        let now = mark.unwrap_or(0);
        let mut next = now;
        if (response.clicked() || response.dragged())
            && let Some(at) = response.interact_pointer_pos()
        {
            next = ((at.x - rect.left()) / width * 100.).round() as i64;
        }
        if response.has_focus() {
            // The arrow keys move the mark, not the focus.
            let keys = EventFilter { horizontal_arrows: true, ..Default::default() };
            ui.memory_mut(|memory| memory.set_focus_lock_filter(response.id, keys));
            next += ui.input(|i| {
                i.num_presses(Key::ArrowRight) as i64 - i.num_presses(Key::ArrowLeft) as i64
            });
        }
        next = next.clamp(0, 99);
        if next != now {
            mark = Some(next);
            changed = Some(Some(next));
        }
        response.widget_info(|| {
            WidgetInfo::slider(true, next as f64, format!("{alias} {title}: switch level"))
        });
    }
    let paint = ui.painter();
    paint.rect_filled(track, round(3), look().line);
    paint.rect_filled(track.with_max_x(track.left() + width * m.left / 100.), round(3), color);
    if let Some(level) = mark {
        let hot = m.editable && (response.hovered() || response.dragged() || response.has_focus());
        let size = match (m.editable, hot) {
            (false, _) => vec2(2., 11.),
            (_, false) => vec2(4., 13.),
            _ => vec2(6., 17.),
        };
        let at = pos2(track.left() + width * level as f32 / 100., track.center().y);
        // A dark edge keeps the mark visible on every bar color.
        let bar = Rect::from_center_size(at, size);
        paint.rect_filled(bar.expand2(vec2(1.5, 0.)), round(2), look().bg);
        paint.rect_filled(bar, round(2), if hot { look().bright } else { look().text });
    }
    let hint = match (&wait, mark) {
        (_, Some(n)) if m.editable => format!("Drag to choose when to switch. Now {}.", switch_text(n)),
        (Some(wait), _) => format!("Resets {wait}"),
        _ => String::new(),
    };
    let response = if m.editable { response.on_hover_cursor(CursorIcon::ResizeHorizontal) } else { response };
    if !hint.is_empty() {
        response.on_hover_text(hint);
    }
    if m.custom {
        ui.horizontal(|ui| {
            let Some(level) = mark.filter(|_| m.editable) else {
                small(ui, if m.quota.third_party { "not used by routing" } else { "uses the shared level" });
                return;
            };
            let own = m.own || changed.is_some();
            let text = RichText::new(switch_text(level)).size(12.);
            ui.label(text.color(if own { look().accent } else { look().dim }));
            if own
                && ui
                    .add(Label::new(RichText::new("use default").size(11.5).underline().color(look().dim)).sense(Sense::click()))
                    .on_hover_cursor(CursorIcon::PointingHand)
                    .on_hover_text("Use the level set in Switch at.")
                    .clicked()
            {
                changed = Some(None);
            }
        });
    }
    changed
}
fn switch_text(level: i64) -> String {
    if level == 0 { "use until empty".into() } else { format!("switch at {level}%") }
}
/// When a limit counts as used up: one level for all, or one for each limit.
fn switch_level(ui: &mut Ui, b: &mut V, switch: &impl Fn(&mut Ui, &str, &str, bool) -> bool) {
    let on = b["FallbackAtOnePercent"] == true;
    let custom = b["CustomSwitchLevels"] == true;
    let before = b["SwitchAtPercent"].as_i64().unwrap_or(1).clamp(1, 99);
    let mut percent = before;
    let title = match (on, custom) {
        (false, _) => "Switch early".to_owned(),
        (_, true) => format!("Switch at {before}% left, or a custom level"),
        _ => format!("Switch at {before}% left"),
    };
    let effect = if !on {
        "Use an account until one of its limits is empty.".to_owned()
    } else if custom {
        "Leave an account when any of its limits reaches its level.".to_owned()
    } else {
        format!("Leave an account when any of its limits has {before}% or less left.")
    };
    let number = |ui: &mut Ui, percent: &mut i64| {
        ui.add_sized([64., 28.], DragValue::new(percent).speed(0.25).range(1..=99).suffix(" %"))
            .on_hover_text("Drag, or click to type. 1 to 99.");
    };
    let slider = |ui: &mut Ui, percent: &mut i64| {
        ui.spacing_mut().slider_width = 150.;
        ui.add(Slider::new(percent, 1..=99).show_value(false));
    };
    let wide = ui.available_width() > 640.;
    let clicked = if wide {
        row_with(ui, &title, &effect, 320., |ui| {
            let clicked = toggle(ui, on, "Switch early");
            if on {
                number(ui, &mut percent);
                slider(ui, &mut percent);
            }
            clicked
        })
    } else {
        let clicked = switch(ui, &title, &effect, on);
        if on {
            ui.horizontal(|ui| {
                slider(ui, &mut percent);
                number(ui, &mut percent);
            });
        }
        clicked
    };
    if clicked {
        b["FallbackAtOnePercent"] = json!(!on);
    }
    if clicked || percent != before {
        b["SwitchAtPercent"] = json!(percent);
    }
    if !on {
        return;
    }
    let mut own = custom;
    let mut clear = false;
    ui.horizontal_wrapped(|ui| {
        segmented(ui, &mut own, &[
            (false, "All limits", "Every account and limit uses the same level."),
            (true, "Custom per limit", "Sessions, weeks and months of each account can have their own level."),
        ]);
        if custom && rows(&b["Accounts"]).iter().any(|a| a["SwitchLevels"].is_object()) {
            clear = ui.button("Clear custom levels").clicked();
        }
        small(ui, if custom {
            format!("Drag the mark on a usage bar in Accounts. Other limits use {percent}%.")
        } else {
            "Every account and limit uses the same level.".to_owned()
        });
    });
    if own != custom {
        b["CustomSwitchLevels"] = json!(own);
        b["SwitchAtPercent"] = json!(percent);
    }
    if clear {
        for a in b["Accounts"].as_array_mut().into_iter().flatten().filter_map(V::as_object_mut) {
            a.remove("SwitchLevels");
        }
    }
}
/// Returns true when clicked.
fn toggle(ui: &mut Ui, on: bool, label: &str) -> bool {
    let (rect, response) = ui.allocate_exact_size(vec2(38., 28.), Sense::click());
    response.widget_info(|| {
        WidgetInfo::selected(WidgetType::Checkbox, ui.is_enabled(), on, label)
    });
    let track = Rect::from_center_size(rect.center(), vec2(36., 20.));
    let paint = ui.painter();
    let l = look();
    // Classic has a filled track with a white knob, and marks only the pointer.
    let (fill, knob) = match (on, l.classic) {
        (true, true) => (l.bg.lerp_to_gamma(l.accent, 0.6), Color32::WHITE),
        (true, false) => (l.deep, l.accent),
        (false, true) => (l.hover, l.dim),
        (false, false) => (l.raised, l.dim),
    };
    let edge = if on && !l.classic || response.hovered() || response.has_focus() {
        look().accent
    } else {
        look().line
    };
    paint.rect(
        track,
        round(10),
        fill,
        Stroke::new(1_f32, edge),
        StrokeKind::Outside,
    );
    let x = if on { track.right() - 10. } else { track.left() + 10. };
    square(paint, pos2(x, track.center().y), 7., knob);
    response.on_hover_cursor(CursorIcon::PointingHand).clicked()
}
fn model_choices(
    current: engine::ModelPreset,
) -> Vec<(engine::ModelPreset, &'static str, &'static str)> {
    // Medium moves effort only, which the effort preset now covers.
    engine::ModelPreset::ALL
        .into_iter()
        .filter(|p| *p != engine::ModelPreset::Medium || *p == current)
        .map(|p| (p, p.label(), p.hint(true)))
        .collect()
}
fn effort_choices() -> Vec<(engine::EffortPreset, &'static str, &'static str)> {
    engine::EffortPreset::ALL.map(|p| (p, p.label(), p.hint())).into()
}
/// Model and effort presets. They apply to every task class.
fn presets(ui: &mut Ui, b: &mut V) {
    let current: engine::ModelPreset =
        serde_json::from_value(b["ModelPreset"].clone()).unwrap_or_default();
    let mut model = current;
    ui.label(bold(ui, "Model preset", 14.));
    small(ui, current.hint(true));
    if segmented(ui, &mut model, &model_choices(current)) {
        b["ModelPreset"] = json!(model);
    }
    ui.add_space(4.);
    ui.separator();
    let mut effort: engine::EffortPreset =
        serde_json::from_value(b["EffortPreset"].clone()).unwrap_or_default();
    ui.label(bold(ui, "Effort preset", 14.));
    small(ui, effort.hint());
    if segmented(ui, &mut effort, &effort_choices()) {
        b["EffortPreset"] = json!(effort);
    }
}
/// The handle a row is dragged by.
fn grip(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(17., 36.), Sense::hover());
    for x in [-2.5, 2.5] {
        for y in [-5., 0., 5.] {
            square(ui.painter(), rect.center() + vec2(x, y), 1.45, look().dim);
        }
    }
}
/// A model's name in T3, without the parts every row of its provider shares.
fn model_name(names: &BTreeMap<String, String>, id: &str) -> String {
    let name = names.get(id).map_or(id, String::as_str);
    let name = name.strip_prefix("Claude ").or_else(|| name.strip_prefix("claude-")).unwrap_or(name);
    // T3 writes some names with hyphens in place of spaces.
    let gpt = name.strip_prefix("GPT-").and_then(|rest| rest.split_once('-'));
    gpt.map_or_else(|| name.to_owned(), |(version, rest)| format!("GPT-{version} {rest}"))
}
/// A menu of models by their names in T3, with a search field for long lists.
fn model_menu<'a>(
    ui: &mut Ui,
    id: impl std::hash::Hash,
    current: &str,
    models: impl Iterator<Item = &'a String>,
    names: &BTreeMap<String, String>,
    usual: Option<&str>,
    width: f32,
) -> Option<String> {
    let id = Id::new(("model menu", id));
    let models: Vec<&String> = models.collect();
    let shown = if current.is_empty() { "Choose model".to_owned() } else { model_name(names, current) };
    let mut picked = None;
    let response = combo(id)
        .selected_text(shown)
        .width(width)
        .height(340.)
        .truncate()
        .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
        .show_ui(ui, |ui| {
            ui.set_min_width(width.max(270.));
            let mut search: String = ui.data(|d| d.get_temp(id)).unwrap_or_default();
            if models.len() > 8 {
                let field = ui.add(input(&mut search, "Search models").desired_width(f32::INFINITY));
                if !ui.memory(|m| m.focused().is_some()) {
                    field.request_focus();
                }
                ui.data_mut(|d| d.insert_temp(id, search.clone()));
            }
            let search = search.trim().to_lowercase();
            let mut found = false;
            for model in models {
                let name = model_name(names, model);
                if !name.to_lowercase().contains(&search) && !model.contains(&search) {
                    continue;
                }
                found = true;
                let (rect, response) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 40.), Sense::click());
                let active = *model == current;
                response.widget_info(|| {
                    WidgetInfo::selected(WidgetType::SelectableLabel, true, active, &name)
                });
                if active || response.hovered() || response.has_focus() {
                    let fill = if active { ui.visuals().selection.bg_fill } else { look().line };
                    ui.painter().rect_filled(rect, round(6), fill);
                }
                let tag = usual == Some(model.as_str());
                let clip = rect.with_max_x(rect.right() - if tag { 74. } else { 8. });
                let line = |y: f32, text: &str, size: f32, color| {
                    ui.painter().with_clip_rect(clip).text(
                        pos2(rect.left() + 9., rect.top() + y),
                        Align2::LEFT_CENTER,
                        text,
                        FontId::proportional(size),
                        color,
                    );
                };
                line(13., &name, 13.5, look().text);
                line(29., model, 11.5, look().dim);
                if tag {
                    ui.painter().text(
                        rect.right_center() - vec2(9., 0.),
                        Align2::RIGHT_CENTER,
                        "T3 default",
                        FontId::proportional(11.5),
                        look().accent,
                    );
                }
                if response.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                    picked = Some(model.clone());
                }
            }
            if !found {
                small(ui, "No model matches");
            }
        })
        .response;
    if picked.is_some() {
        ui.memory_mut(|m| m.close_popup());
        ui.data_mut(|d| d.remove_temp::<String>(id));
    }
    if !current.is_empty() {
        response.on_hover_text(current);
    }
    picked.filter(|p| p != current)
}
/// Provider group for a saved account, as the engine names it.
fn family(account: &V) -> &str {
    engine::provider_family(
        s(&account["Driver"]),
        account["Models"].as_object().into_iter().flat_map(|m| m.keys()).map(String::as_str),
    )
}

fn optional_choice(
    ui: &mut Ui,
    id: &str,
    value: &mut V,
    values: impl Iterator<Item = impl AsRef<str>>,
    width: f32,
) -> bool {
    let mut selection = if s(value).is_empty() {
        json!("auto")
    } else {
        value.clone()
    };
    let before = selection.clone();
    choose(
        ui,
        id,
        &mut selection,
        std::iter::once("auto".to_owned()).chain(values.map(|v| v.as_ref().to_owned())),
        width,
    );
    if selection == before {
        return false;
    }
    *value = if selection == "auto" {
        json!("")
    } else {
        selection
    };
    true
}

fn reorder(list: &mut V, i: usize, j: usize) {
    if let Some(v) = list.as_array_mut()
        && i < v.len()
        && j < v.len()
    {
        let a = v.remove(i);
        v.insert(j, a);
    }
}
enum Msg {
    Status(String),
    Done(Result<V>),
    Threads(Result<Vec<V>>),
    Improved(Result<V>),
    Usage(Result<BTreeMap<String, Usage>>),
    Health(Vec<Check>),
    Ask(String, mpsc::Sender<bool>),
}
struct App {
    db: Store,
    original: (V, V),
    b: V,
    r: V,
    m: V,
    view: V,
    providers: Vec<V>,
    usage_accounts: Vec<V>,
    /// Model names as T3 shows them.
    names: BTreeMap<String, String>,
    synced: Instant,
    now: now::Now,
    enhancer: assist::Enhancer,
    clearing: bool,
    manual_models: BTreeMap<String, String>,
    history: V,
    requests: Vec<V>,
    /// Finished requests that "Delete saved history" removes.
    past: usize,
    page: usize,
    /// Accounts with a recorded limit that has not reset.
    limited: Vec<String>,
    /// The example prompt on the General map, and the plan drawn for it.
    sample: String,
    map: map::Cache,
    model_view: ModelView,
    selected_profile: String,
    new_profile: [String; 2],
    removing_profile: Option<(usize, String)>,
    /// The tab whose profile is being named, and whether that renames it.
    naming_profile: Option<(usize, bool)>,
    status: String,
    ok: bool,
    add: String,
    editor: Option<V>,
    preview: Option<String>,
    tx: mpsc::Sender<Msg>,
    rx: mpsc::Receiver<Msg>,
    threads: Vec<V>,
    busy: bool,
    stop: Arc<AtomicBool>,
    question: Option<(String, mpsc::Sender<bool>)>,
    usage: BTreeMap<String, Usage>,
    reading: bool,
    refresh: Instant,
    tray: Option<Tray>,
    capture: Option<PathBuf>,
    frame: usize,
    confirm: Option<String>,
    closing: bool,
    /// Results of the last installation check, and whether its window is open.
    health: Vec<Check>,
    checking: bool,
    show_health: bool,
    /// The app's own settings, now and as saved.
    prefs: prefs::Prefs,
    saved_prefs: prefs::Prefs,
    /// Whether the app starts with Windows, and then whether hidden.
    autostart: Option<bool>,
    /// The colors the window and tray icons have.
    icon: Option<(Color32, Color32)>,
    /// The text size the smallest window size was set for.
    sized_for: f32,
    /// Hide the window once it exists.
    hide: bool,
}
impl App {
    fn new(ctx: &eg::Context, db: Store, hide: bool) -> Result<Self> {
        let prefs = prefs::Prefs::load(&db.root);
        prefs.start(ctx);
        let mut config = db.config()?;
        let mut initial = config.0.clone();
        if initial["MissionExamplesVersion"].as_u64().unwrap_or(0) < 2 {
            profiles::seed_examples(&mut initial, &config.1);
        }
        engine::split_routing(&mut initial);
        router::availability::migrate(&mut initial);
        if initial != config.0 {
            db.settings(&config, &initial, &config.1)?;
            config.0 = initial;
        }
        let (b, r) = config;
        let (tx, rx) = mpsc::channel();
        let mut now = now::Now::new(db.clone(), ctx);
        // Screenshots can start on the Real time view.
        now.on = std::env::var_os("T3_ROUTER_CAPTURE_REAL_TIME").is_some();
        let mut app = Self {
            original: (b.clone(), r.clone()),
            b,
            r,
            db,
            page: if std::env::var_os("T3_ROUTER_CAPTURE_DIR").is_some() { GENERAL } else { prefs.page() },
            limited: vec![],
            sample: String::new(),
            map: None,
            // Screenshots can start on the Custom table.
            model_view: if std::env::var_os("T3_ROUTER_CAPTURE_CUSTOM").is_some() {
                ModelView::Custom
            } else {
                ModelView::All
            },
            selected_profile: "Build".into(),
            new_profile: Default::default(),
            removing_profile: None,
            naming_profile: None,
            m: V::Null,
            view: V::Null,
            providers: vec![],
            usage_accounts: vec![],
            names: BTreeMap::new(),
            synced: Instant::now(),
            now,
            enhancer: assist::Enhancer::default(),
            clearing: false,
            manual_models: BTreeMap::new(),
            history: V::Null,
            requests: vec![],
            past: 0,
            status: "Ready".into(),
            ok: true,
            editor: None,
            preview: None,
            add: String::new(),
            tx,
            rx,
            threads: vec![],
            busy: false,
            stop: Arc::default(),
            question: None,
            usage: BTreeMap::new(),
            reading: false,
            refresh: Instant::now(),
            tray: Tray::start(ctx.clone()),
            capture: std::env::var_os("T3_ROUTER_CAPTURE_DIR").map(PathBuf::from),
            frame: 0,
            confirm: None,
            closing: false,
            health: vec![],
            checking: false,
            show_health: false,
            saved_prefs: prefs.clone(),
            prefs,
            autostart: router::startup::state(),
            icon: None,
            sized_for: 1.,
            hide,
        };
        app.refresh(true);
        app.sync_models();
        app.fetch(false);
        app.check_health();
        Ok(app)
    }
    /// Keep saved accounts in line with the models T3 lists. Edits wait until
    /// they are saved, so they are never overwritten.
    fn sync_models(&mut self) {
        self.synced = Instant::now();
        let Ok(found) = providers::inventory() else {
            return;
        };
        self.names = providers::names(&found);
        self.providers = found.iter().filter(|a| a["Enabled"] == true).cloned().collect();
        if self.dirty() || self.busy {
            return;
        }
        let mut next = self.b.clone();
        let changed = providers::sync(&mut next, &found);
        if next == self.b {
            return;
        }
        profiles::capture(&mut next, &self.r);
        // Another router process can hold the lock. The next round tries again.
        if self.db.settings(&self.original, &next, &self.r).is_ok() {
            self.b = next.clone();
            self.original.0 = next;
            self.view = V::Null;
            if !changed.is_empty() {
                self.info(format!("Models updated from T3 for {}", changed.join(", ")));
            }
        }
    }
    /// Accounts in T3 that the router does not have yet.
    fn unknown_accounts(&self) -> usize {
        let saved = rows(&self.b["Accounts"]);
        self.providers.iter().filter(|p| !saved.iter().any(|a| a["Instance"] == p["Instance"])).count()
    }
    fn dirty(&self) -> bool {
        self.b != self.original.0 || self.r != self.original.1
    }
    fn save(&mut self) {
        profiles::capture(&mut self.b, &self.r);
        let mission = (self.page == MISSION && self.r != self.original.1).then_some(&self.m);
        match self
            .db
            .settings_for_mission(&self.original, &self.b, &self.r, mission)
        {
            Ok(()) => {
                // New levels judge the accounts again now, not at the next check.
                let db = self.db.clone();
                std::thread::spawn(move || {
                    if let Err(e) = db.sync_limits() {
                        eprintln!("Limits not updated: {e:#}");
                    }
                });
                self.original = (self.b.clone(), self.r.clone());
                self.view = V::Null;
                self.info("Settings saved");
                self.refresh(false);
            }
            Err(e) => self.error(e),
        }
    }
    /// Account label for an alias, falling back to the alias itself.
    fn label(&self, alias: &str) -> String {
        rows(&self.b["Accounts"])
            .iter()
            .find(|a| a["Alias"] == alias)
            .map(|a| s(&a["Label"]))
            .filter(|v| !v.is_empty())
            .unwrap_or(alias)
            .to_owned()
    }
    fn info(&mut self, t: impl Into<String>) {
        self.status = t.into();
        self.ok = true
    }
    fn error(&mut self, e: impl std::fmt::Display) {
        self.status = format!("{e:#}");
        self.ok = false
    }
    fn refresh(&mut self, full: bool) {
        if full {
            match providers::inventory() {
                Ok(accounts) => {
                    self.providers = accounts
                        .iter()
                        .filter(|a| a["Enabled"] == true)
                        .cloned()
                        .collect();
                    self.usage_accounts = accounts;
                }
                Err(e) => self.error(e),
            }
        }
        match self.db.config() {
            Ok(c) if c != self.original && !self.dirty() => {
                self.b = c.0.clone();
                self.r = c.1.clone();
                self.original = c;
                self.removing_profile = None;
                self.view = V::Null;
            }
            Ok(_) => (),
            Err(e) => self.error(format!("Cannot read saved settings. {e:#}")),
        }
        match self.db.mission() {
            Ok(m) if full || m != self.m || self.view.is_null() => {
                if m != self.m && (self.editor.is_some() || self.confirm.is_some()) {
                    self.editor = None;
                    self.confirm = None;
                    self.error(
                        "Mission changed. Check the latest steps before editing or running.",
                    );
                }
                self.m = m.clone();
                self.view = V::Null;
                if !m.is_null() {
                    match engine::call(
                        "router_show",
                        &json!({"workspace":self.db.key}),
                        &mut self.original.0.clone(),
                        &self.original.1,
                        &mut m.clone(),
                    ) {
                        Ok(v) => self.view = v,
                        Err(e) => self.error(e),
                    }
                }
            }
            Err(e) => self.error(e),
            _ => (),
        }
        self.limited = router::availability::limited(&self.db.root, &self.original.0);
        if full || self.page == HISTORY {
            self.history = json!(self.db.result_history());
            self.requests = self.db.requests();
            self.past = self.db.past_requests();
        }
        self.refresh = Instant::now();
    }
    /// Check the installation in the background.
    fn check_health(&mut self) {
        if self.checking {
            return;
        }
        self.checking = true;
        let tx = self.tx.clone();
        let db = self.db.clone();
        std::thread::spawn(move || {
            let _ = tx.send(Msg::Health(doctor::run(&db)));
        });
    }
    /// Accounts that automatic routing can use.
    fn routed(&self) -> usize {
        let excluded = rows(&self.original.0["ExcludedAccounts"]);
        rows(&self.original.0["AccountOrder"]).iter().filter(|a| !excluded.contains(a)).count()
    }
    /// Driver of the first account in priority that routing can use.
    fn first_driver(&self) -> &str {
        let excluded = rows(&self.b["ExcludedAccounts"]);
        rows(&self.b["AccountOrder"])
            .iter()
            .find(|alias| !excluded.contains(alias))
            .and_then(|alias| rows(&self.b["Accounts"]).iter().find(|a| a["Alias"] == *alias))
            .map_or("", |a| s(&a["Driver"]))
    }
    fn fetch(&mut self, probe: bool) {
        self.reading = true;
        let tx = self.tx.clone();
        let db = self.db.clone();
        std::thread::spawn(move || {
            let usage = providers::usage(probe);
            // A run in progress holds the lock and checks limits itself.
            if probe && let Err(e) = db.sync_limits() {
                eprintln!("Limits not updated: {e:#}");
            }
            let _ = tx.send(Msg::Usage(usage));
        });
    }
    fn apply(&mut self, tool: &str, args: V) {
        match self.db.edit(&self.m, tool, args) {
            Ok(_) => {
                self.info("Mission saved");
                self.refresh(false)
            }
            Err(e) => self.error(e),
        }
    }
    fn start(&mut self, job: String) {
        self.busy = true;
        self.stop.store(false, Ordering::Relaxed);
        self.info("Waiting for T3…");
        let tx = self.tx.clone();
        let db = self.db.clone();
        let stop = self.stop.clone();
        std::thread::spawn(move || {
            if job == "threads" {
                let _ = tx.send(Msg::Threads(
                    db.config().and_then(|(b, _)| live::list(&db, &b)),
                ));
                return;
            }
            let result = if let Some(id) = job.strip_prefix("attach ") {
                live::attach(&db, id)
            } else {
                live::run(
                    &db,
                    &job,
                    |s| {
                        let _ = tx.send(Msg::Status(s.into()));
                    },
                    |s| {
                        let (q, a) = mpsc::channel();
                        let _ = tx.send(Msg::Ask(s.into(), q));
                        a.recv().unwrap_or(false)
                    },
                    &stop,
                )
            };
            let _ = tx.send(Msg::Done(result));
        });
    }
    fn events(&mut self, ctx: &eg::Context) {
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                Msg::Status(t) => self.info(t),
                Msg::Ask(t, q) => self.question = Some((t, q)),
                Msg::Done(v) => {
                    self.busy = false;
                    match v {
                        Ok(_) => self.info("T3 operation completed"),
                        Err(e) => self.error(e),
                    }
                    self.refresh(false)
                }
                Msg::Improved(v) => self.improved(v),
                Msg::Health(found) => {
                    self.checking = false;
                    self.health = found;
                }
                Msg::Usage(v) => {
                    self.reading = false;
                    match v {
                        Ok(u) => self.usage = u,
                        Err(e) => self.error(e),
                    }
                    self.refresh(false);
                }
                Msg::Threads(v) => {
                    self.busy = false;
                    match v {
                        Ok(t) => {
                            self.info(format!("{} idle threads found", t.len()));
                            self.threads = t
                        }
                        Err(e) => self.error(e),
                    }
                }
            }
        }
        // T3 lists the models of a new account a moment after its sign-in.
        if self.synced.elapsed() > Duration::from_secs(if self.page == ACCOUNTS { 2 } else { 20 }) {
            self.sync_models();
        }
        if self.refresh.elapsed() > Duration::from_secs(2) {
            self.refresh(false);
            look::apply(ctx, self.prefs.theme(), false);
        }
    }
    fn accounts(&mut self, ui: &mut Ui) {
        framed(ui, "switching", |ui| self.account_switching(ui));
        framed(ui, "priority", |ui| self.priority(ui));
    }

    /// How far each account is from its switch levels, and the first one that
    /// new tasks try.
    fn next_account(&self, ui: &mut Ui, ranks: &[usize]) {
        let order = rows(&self.b["AccountOrder"]);
        let routed: Vec<_> = ranks
            .iter()
            .filter_map(|i| order.get(*i))
            .filter(|alias| !rows(&self.b["ExcludedAccounts"]).contains(alias))
            .filter_map(|alias| rows(&self.b["Accounts"]).iter().find(|a| a["Alias"] == *alias))
            .collect();
        let anchor = self.first_driver();
        let free = routed.iter().find(|a| {
            (self.b["AllowProviderChange"] == true || a["Driver"] == anchor) && self.skipped(&self.b, a).is_none()
        });
        match free {
            Some(a) if self.b["AccountRouting"] != "Custom" => {
                ui.horizontal(|ui| {
                    small(ui, "First account for new tasks");
                    ui.label(RichText::new(s(&a["Label"])).color(look().accent));
                })
                .response
                .on_hover_text("The AI, if it picks accounts, can choose another one of the same priority.");
            }
            None if !routed.is_empty() => {
                ui.colored_label(look().gold, if self.b["RotationLoop"] == true {
                    "No account is above its switch level. New requests wait for a reset."
                } else {
                    "No account is above its switch level. New requests stop."
                });
            }
            _ => (),
        }
    }

    /// Why routing passes over an account under these settings, if it does.
    fn skipped(&self, b: &V, a: &V) -> Option<String> {
        if !router::availability::rerouting(b) {
            return None;
        }
        let report = self.usage.get(s(&a["Instance"])).filter(|u| u.lowest().is_some());
        // The reading on screen decides. A saved record fills in without one.
        match report {
            Some(u) => u
                .reached(|window| router::availability::level(b, a, window))
                .map(|q| format!("{} at {:.0}%", q.title(), q.left().unwrap_or_default())),
            None => self.limited.iter().any(|alias| a["Alias"] == alias.as_str()).then(|| "limit reached".into()),
        }
    }

    fn priority(&mut self, ui: &mut Ui) {
        small(
            ui,
            if self.b["AccountRouting"] == "Custom" {
                "Your Custom order in Models comes first. This order covers the kinds of task without one."
            } else {
                "New tasks try High first, then Medium, then Low. Drag rows to order accounts within a tier."
            },
        );
        let order = self.b["AccountOrder"].clone();
        let account = |b: &V, key: &V| {
            rows(&b["Accounts"])
                .iter()
                .find(|a| a["Alias"] == *key)
                .cloned()
                .unwrap_or_default()
        };
        let first = self.first_driver().to_owned();
        let mixed = rows(&order).iter().any(|key| {
            !rows(&self.b["ExcludedAccounts"]).contains(key) && account(&self.b, key)["Driver"] != first.as_str()
        });
        if mixed && self.b["AllowProviderChange"] != true {
            ui.colored_label(
                look().gold,
                format!(
                    "Only {} accounts are used. Turn on Provider change to use the others.",
                    provider(&first).0
                ),
            );
        }
        // The number shows when an account is tried, which depends on its tier.
        let mut ranks = (0..rows(&order).len()).collect::<Vec<_>>();
        ranks.sort_by_key(|i| {
            match account(&self.b, &order[*i])["Priority"].as_str() {
                Some("High") => 0,
                Some("Low") => 2,
                _ => 1,
            }
        });
        self.next_account(ui, &ranks);
        for (i, key) in rows(&order).iter().enumerate() {
            let Some(found) = rows(&self.b["Accounts"])
                .iter()
                .position(|a| a["Alias"] == *key)
            else {
                continue;
            };
            let alias_str = s(key).to_owned();
            let excluded = rows(&self.b["ExcludedAccounts"])
                .iter()
                .any(|v| v == alias_str.as_str());
            let skipped = self.skipped(&self.b, &self.b["Accounts"][found]).filter(|_| !excluded);
            let meters = self.meters(&self.b["Accounts"][found]);
            let a = &mut self.b["Accounts"][found];
            let known = self
                .providers
                .iter()
                .any(|p| p["Instance"] == a["Instance"]);
            let rank = ranks.iter().position(|r| *r == i).unwrap_or(i) + 1;
            let mut mv = None;
            let mut remove = false;
            let mut toggle_excluded = false;
            let row = card()
                .inner_margin(Margin::symmetric(12, 8))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.dnd_drag_source(Id::new(("account", key.to_string())), i, grip);
                        ui.label(
                            RichText::new(format!("{rank:02}"))
                                .monospace()
                                .color(if rank == 1 { look().accent } else { look().dim }),
                        )
                        .on_hover_text("Position in which new tasks try this account.");
                        ui.allocate_ui_with_layout(
                            vec2(150., 36.),
                            Layout::top_down(Align::Min),
                            |ui| {
                                ui.set_width(150.);
                                ui.spacing_mut().item_spacing.y = 2.;
                                ui.add(Label::new(RichText::new(s(&a["Label"])).strong()).truncate());
                                let id = if key == &a["Instance"] {
                                    s(key).to_owned()
                                } else {
                                    format!("{} / {}", s(key), s(&a["Instance"]))
                                };
                                ui.add(
                                    Label::new(RichText::new(&id).color(look().dim).size(12.)).truncate(),
                                )
                                .on_hover_text(format!("Router alias / T3 instance\n{id}"));
                            },
                        );
                        ui.allocate_ui_with_layout(
                            vec2(88., 36.),
                            Layout::left_to_right(Align::Center),
                            |ui| {
                                ui.set_width(88.);
                                badge(ui, a, "");
                            },
                        );
                        if !known {
                            ui.colored_label(look().gold, "Offline")
                                .on_hover_text("No matching enabled T3 instance");
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            remove = ui
                                .add_enabled(rows(&order).len() > 1, step_button("−"))
                                .on_hover_text("Remove from priority. The account stays saved.")
                                .on_disabled_hover_text("Keep at least one account in priority.")
                                .clicked();
                            if ui
                                .add_enabled(i + 1 < rows(&order).len(), step_button("↓"))
                                .on_hover_text("Move down")
                                .clicked()
                            {
                                mv = Some(i + 1)
                            }
                            if ui
                                .add_enabled(i > 0, step_button("↑"))
                                .on_hover_text("Move up")
                                .clicked()
                            {
                                mv = Some(i - 1)
                            }
                            let before = a["SoftTokenBudget"].as_u64().unwrap_or(0);
                            let mut n = before;
                            ui.add_sized(
                                [90., 30.],
                                DragValue::new(&mut n)
                                    .speed(1000.)
                                    .range(0..=50_000_000)
                                    .custom_formatter(|n, _| {
                                        if n < 1. {
                                            "No budget".into()
                                        } else {
                                            grouped(n as i64)
                                        }
                                    })
                                    .custom_parser(|text| {
                                        let digits = text.replace([',', ' ', '_'], "");
                                        if digits.eq_ignore_ascii_case("nobudget") {
                                            return Some(0.);
                                        }
                                        digits.parse().ok()
                                    }),
                            )
                            .on_hover_text(
                                "Local token budget per mission. Drag or click to type. 0 means no budget, otherwise at least 1,000.",
                            );
                            if n != before {
                                // The engine accepts null or at least 1,000 tokens.
                                a["SoftTokenBudget"] = match n {
                                    0 => V::Null,
                                    n => json!(n.max(1000)),
                                };
                            }
                            let mut priority = json!(a["Priority"].as_str().unwrap_or("Medium"));
                            let before = priority.clone();
                            choose(
                                ui,
                                &format!("priority-{key}"),
                                &mut priority,
                                ["High", "Medium", "Low"],
                                92.,
                            );
                            if priority != before {
                                a["Priority"] = priority;
                            }
                            let quiet = excluded || skipped.is_some();
                            let excl_label = match &skipped {
                                _ if excluded => "Excluded".to_owned(),
                                Some(reason) => format!("Skipped: {reason}"),
                                None => "In routing".to_owned(),
                            };
                            let excl_hint = if excluded {
                                "Excluded from automatic routing and rotation. Click to include this account again."
                            } else if skipped.is_some() {
                                "Tasks pass over this account until the limit resets or its switch level is lower. Click to exclude it."
                            } else {
                                "Included in routing and rotation. Click to exclude this account without removing it."
                            };
                            if ui
                                .add(
                                    Button::new(
                                        RichText::new(excl_label)
                                            .size(11.5)
                                            .color(if quiet { look().gold } else { look().accent }),
                                    )
                                    .fill(if quiet {
                                        look().gold.gamma_multiply(0.14)
                                    } else {
                                        look().accent.gamma_multiply(0.12)
                                    })
                                    .stroke(Stroke::new(
                                        1_f32,
                                        if quiet {
                                            look().gold.gamma_multiply(0.6)
                                        } else {
                                            look().accent.gamma_multiply(0.45)
                                        },
                                    )),
                                )
                                .on_hover_text(excl_hint)
                                .clicked()
                            {
                                toggle_excluded = true;
                            }
                        });
                    });
                    if known {
                        ui.add_space(2.);
                        for (window, percent) in usage_bars(ui, &alias_str, &meters, self.reading) {
                            router::availability::set_level(a, &window, percent);
                        }
                    }
                })
                .response;
            if let Some(from) = row.dnd_hover_payload::<usize>()
                && *from != i
            {
                // A row lands after the target when moving down and before it when moving up.
                let y = if *from < i {
                    row.rect.bottom() + 3.
                } else {
                    row.rect.top() - 3.
                };
                ui.painter()
                    .hline(row.rect.x_range(), y, Stroke::new(2_f32, look().accent));
            }
            if let Some(j) = row.dnd_release_payload::<usize>() {
                reorder(&mut self.b["AccountOrder"], *j, i)
            }
            if let Some(j) = mv {
                reorder(&mut self.b["AccountOrder"], i, j)
            }
            if toggle_excluded {
                let mut list: Vec<V> = rows(&self.b["ExcludedAccounts"])
                    .iter()
                    .filter(|v| v.as_str() != Some(alias_str.as_str()))
                    .cloned()
                    .collect();
                if !excluded {
                    list.push(json!(alias_str));
                }
                self.b["ExcludedAccounts"] = json!(list);
            }
            if remove {
                self.b["AccountOrder"].as_array_mut().unwrap().remove(i);
                if self.b["ToolThinking"]["Account"] == *key {
                    self.b
                        .as_object_mut()
                        .expect("valid bindings")
                        .remove("ToolThinking");
                }
            }
        }
        self.available(ui, &order);
    }

    /// An account's limits with the level at which each one moves work on.
    fn meters(&self, a: &V) -> Vec<Meter> {
        let early = router::availability::rerouting(&self.b) && self.b["FallbackAtOnePercent"] == true;
        let custom = early && self.b["CustomSwitchLevels"] == true;
        let quota = self.usage.get(s(&a["Instance"])).map_or(&[][..], |u| u.quota.as_slice());
        quota
            .iter()
            .filter_map(|q| {
                let level = router::availability::level(&self.b, a, &q.id);
                Some(Meter {
                    left: q.left()?.clamp(0., 100.),
                    mark: (early && !q.third_party).then_some(level as i64),
                    custom,
                    editable: custom && !q.third_party && !q.id.is_empty(),
                    own: !a["SwitchLevels"][q.id.as_str()].is_null(),
                    quota: q.clone(),
                })
            })
            .collect()
    }

    /// What happens when an account runs out, and where its tasks may go.
    fn account_switching(&mut self, ui: &mut Ui) {
        let fallback = !matches!(s(&self.b["Fallback"]), "" | "Off");
        let effect = if fallback {
            "When an account hits its limit, its task can move to the next account."
        } else {
            "When an account hits its limit, the task stops."
        };
        if master(ui, "Account switching", effect, fallback) {
            self.toggle_fallback();
        }
        self.switching_rows(ui, |ui, title, effect, on| {
            row(ui, title, effect, |ui| toggle(ui, on, title))
        });
    }

    fn toggle_fallback(&mut self) {
        let on = !matches!(s(&self.b["Fallback"]), "" | "Off");
        let last = s(&self.original.0["Fallback"]);
        self.b["Fallback"] = json!(match last {
            _ if on => "Off",
            "" | "Off" => "Ask",
            previous => previous,
        });
    }

    /// The settings behind account switching, shown in Accounts and General.
    fn switching_rows(&mut self, ui: &mut Ui, switch: impl Fn(&mut Ui, &str, &str, bool) -> bool) {
        let first = provider(self.first_driver()).0.to_owned();
        let b = &mut self.b;
        let fallback = !matches!(s(&b["Fallback"]), "" | "Off");
        if fallback {
            let ask = b["Fallback"] == "Ask";
            let effect = if ask {
                "You confirm before a task uses the next account."
            } else {
                "Tasks move to the next account without asking."
            };
            if switch(ui, "Ask before switching", effect, ask) {
                b["Fallback"] = json!(if ask { "Automatic" } else { "Ask" });
            }
            ui.separator();
        }
        let on = router::availability::rerouting(b);
        let effect = match (on, fallback) {
            (true, true) => "Skip accounts that T3 reports as out of quota.",
            (true, false) => "Stop before a task if its account is out of quota.",
            _ => "Ignore reported quota. A limit that stops a run still counts.",
        };
        if switch(ui, "Quota rerouting", effect, on) {
            router::availability::migrate(b);
            b["QuotaRerouting"] = json!(!on);
        }
        ui.separator();
        // Without rerouting the level has no effect.
        if on {
            switch_level(ui, b, &switch);
            ui.separator();
        }
        let rot_loop = b["RotationLoop"] == true;
        let rot_effect = if rot_loop {
            "When every account is out of quota, the request waits and continues once one resets."
        } else {
            "The request stops when every account is out of quota."
        };
        if switch(ui, "Wait for a reset", rot_effect, rot_loop) {
            b["RotationLoop"] = json!(!rot_loop);
        }
        ui.separator();
        let before_secs = b["RotationCheckSeconds"].as_u64().unwrap_or(15).clamp(5, 3600);
        let mut secs = before_secs;
        row(
            ui,
            "Limit check interval",
            "How often account limits are read again.",
            |ui| {
                ui.add_sized(
                    [96., 28.],
                    DragValue::new(&mut secs)
                        .speed(1.)
                        .range(5..=3600)
                        .suffix(" s"),
                )
                .on_hover_text("Check interval in seconds (5 to 3600).");
            },
        );
        if secs != before_secs {
            b["RotationCheckSeconds"] = json!(secs);
        }
        ui.separator();
        let on = b["AllowProviderChange"] == true;
        let effect = if on {
            "Tasks can move between ChatGPT, Antigravity, Claude and gateways.".to_owned()
        } else if b["AccountRouting"] == "Custom" {
            "A task stays with the provider of the first account in its list.".to_owned()
        } else {
            format!("Only {first} accounts are used, like the first account in priority.")
        };
        if switch(ui, "Provider change", &effect, on) {
            b["AllowProviderChange"] = json!(!on);
        }
    }

    /// T3 accounts that are not in priority yet, or that have something new to import.
    fn available(&mut self, ui: &mut Ui, order: &V) {
        ui.add_space(6.);
        ui.horizontal(|ui| {
            ui.label(bold(ui, "Add accounts from T3", 16.));
            if ui
                .button("Scan again")
                .on_hover_text("Read the latest T3 provider metadata.")
                .clicked()
            {
                match providers::discover() {
                    Ok(p) => {
                        self.info(format!("Found {} enabled T3 accounts", p.len()));
                        self.providers = p;
                    }
                    Err(e) => self.error(e),
                }
            }
        });
        let mut shown = 0;
        for mut p in self.providers.clone() {
            let existing = rows(&self.b["Accounts"])
                .iter()
                .find(|a| a["Instance"] == p["Instance"]);
            let active = existing.is_some_and(|a| rows(order).contains(&a["Alias"]));
            let fresh = existing.map_or(0, |a| {
                providers::listed_models(&p)
                    .filter(|id| a["Models"].get(id).is_none())
                    .count()
            });
            let renamed = existing.is_some_and(|a| a["Label"] != p["Label"]);
            if active && fresh == 0 && !renamed {
                continue;
            }
            shown += 1;
            let listed = providers::listed_models(&p).count();
            let template = providers::has_template(&self.b, &p);
            let manual = existing.is_none() && !template && listed == 0;
            let detail = if active && fresh > 0 {
                format!("{fresh} new models listed in T3")
            } else if active {
                "Renamed in T3".into()
            } else if manual {
                "T3 lists no models for this account yet. Type one model ID from T3's model picker."
                    .into()
            } else if existing.is_some() {
                "Saved earlier. Its models and overrides are kept.".into()
            } else if template {
                format!(
                    "Uses the same models as your other {} accounts",
                    provider(s(&p["Driver"])).0
                )
            } else {
                format!("{listed} models found in T3. Each kind of task gets one when you add the account.")
            };
            ui.push_id(s(&p["Instance"]).to_owned(), |ui| {
                card()
                    .inner_margin(Margin::symmetric(12, 10))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.strong(s(&p["Label"])).on_hover_text(s(&p["Instance"]));
                            badge(ui, &p, s(&p["Label"]));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                let typed = self
                                    .manual_models
                                    .get(s(&p["Instance"]))
                                    .is_some_and(|v| !v.trim().is_empty());
                                let add = ui
                                    .add_enabled(
                                        !manual || typed,
                                        highlight(if active {
                                            "Update"
                                        } else {
                                            "Add to priority"
                                        }),
                                    )
                                    .on_disabled_hover_text("Type a model ID first.")
                                    .clicked();
                                if manual {
                                    let text = self
                                        .manual_models
                                        .entry(s(&p["Instance"]).to_owned())
                                        .or_default();
                                    ui.add(input(text, "Model ID").desired_width(220.));
                                    if add {
                                        p["CustomModels"] = json!([text.trim()]);
                                    }
                                }
                                if add {
                                    match providers::add_priority(&mut self.b, &self.r, &p) {
                                        Ok(()) => {
                                            self.manual_models.remove(s(&p["Instance"]));
                                            self.info(format!(
                                                "{} {}{}. Save changes to use it for new tasks.",
                                                if active { "Updated" } else { "Added" },
                                                s(&p["Label"]),
                                                if listed > 0 { format!(" with {listed} models") } else { String::new() }
                                            ));
                                        }
                                        Err(e) => self.error(e),
                                    }
                                }
                            });
                        });
                        small(ui, detail);
                    });
            });
        }
        // Saved accounts that T3 no longer lists can still be returned to priority.
        for a in rows(&self.b["Accounts"].clone()) {
            if rows(order).contains(&a["Alias"])
                || rows(&self.b["AccountOrder"]).contains(&a["Alias"])
                || self
                    .providers
                    .iter()
                    .any(|p| p["Instance"] == a["Instance"])
            {
                continue;
            }
            shown += 1;
            card()
                .inner_margin(Margin::symmetric(12, 10))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.strong(s(&a["Label"])).on_hover_text(s(&a["Instance"]));
                        ui.colored_label(look().gold, "Offline")
                            .on_hover_text("No matching enabled T3 instance");
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui.button("Add to priority").clicked() {
                                self.b["AccountOrder"]
                                    .as_array_mut()
                                    .unwrap()
                                    .push(a["Alias"].clone());
                            }
                        });
                    });
                });
        }
        if shown == 0 {
            small(
                ui,
                if self.providers.is_empty() {
                    "No enabled T3 accounts found. Enable one in T3 Code under Settings, Providers."
                        .to_owned()
                } else {
                    format!(
                        "All {} enabled T3 accounts are in priority.",
                        self.providers.len()
                    )
                },
            );
        }
    }

    fn profile_bar(&mut self, ui: &mut Ui) {
        let tab = usize::from(self.page == MISSION);
        let (kind, title, help) = (
                profiles::Kind::Mission,
                "Workflow",
                if profiles::steps(&self.b).is_some() {
                    "This script runs in the saved order for each new request."
                } else { match profiles::style(&self.b, &self.r) {
                    "Fast"=>"Small changes with fewer steps. Skips the initial inspection.",
                    "Advanced"=>"Complex work with deeper inspection and verification.",
                    "Debugging"=>"Investigate a problem, make a fix and check the result.",
                    "Design"=>"Plan interfaces and reason through design and writing tasks.",
                    _=>"Switching workflows rebuilds untouched plans. Edited or started tasks are kept.",
                }},
        );
        let current = kind.active(&self.original.0).to_owned();
        let dirty = self.b != self.original.0 || self.r != self.original.1;
        let mut selected = current.clone();
        let mut result = None;
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            let locked = dirty || self.busy;
            ui.horizontal_wrapped(|ui| {
                ui.strong(title);
                ui.add_enabled_ui(!locked, |ui| {
                    combo(("profile", tab))
                        .width(185.)
                        .selected_text(&current)
                        .show_ui(ui, |ui| {
                            for name in kind.names(&self.original.0) {
                                ui.selectable_value(&mut selected, name.clone(), name);
                            }
                        });
                    self.profile_buttons(ui, tab, kind, &current, &mut result);
                });
            });
            if let Some((_, rename)) = self.naming_profile.filter(|(t, _)| *t == tab && !locked) {
                ui.horizontal_wrapped(|ui| {
                    let name = ui.add(
                        input(&mut self.new_profile[tab], "Name")
                            .desired_width(185.)
                            .char_limit(32),
                    );
                    let ready = !self.new_profile[tab].trim().is_empty();
                    let enter = name.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                    if ui
                        .add_enabled(ready, highlight(if rename { "Rename" } else { "Save copy" }))
                        .clicked()
                        || (ready && enter)
                    {
                        let name = &self.new_profile[tab];
                        result = Some(if rename {
                            kind.rename(&self.db, &self.original, name)
                        } else {
                            kind.create(&self.db, &self.original, name)
                        });
                    }
                    if ui.button("Cancel").clicked() {
                        self.naming_profile = None;
                    }
                });
            }
            if dirty {
                small(ui, "Save or discard your edits before switching profiles.");
            } else {
                small(ui, help);
            }
        });
        if selected != current {
            result = Some(kind.switch_desktop(&self.db, &self.original, Some(&selected), &self.m));
        }
        match result {
            Some(Ok(())) => {
                self.new_profile[tab].clear();
                self.removing_profile = None;
                self.naming_profile = None;
                self.info(format!("{title} · {}", kind.active(&self.original.0)));
            }
            Some(Err(e)) => self.error(e),
            None => {}
        }
        ui.add_space(6.);
    }

    /// New, Rename and Remove beside a profile picker.
    fn profile_buttons(
        &mut self,
        ui: &mut Ui,
        tab: usize,
        kind: profiles::Kind,
        current: &str,
        result: &mut Option<Result<()>>,
    ) {
        if ui
            .button("New")
            .on_hover_text("Save a copy of this profile under a new name.")
            .clicked()
        {
            self.naming_profile = Some((tab, false));
            self.new_profile[tab].clear();
            self.removing_profile = None;
        }
        if current == profiles::DEFAULT {
            return;
        }
        if ui
            .button("Rename")
            .on_hover_text("Change this profile's name. Its settings stay the same.")
            .clicked()
        {
            self.naming_profile = Some((tab, true));
            self.new_profile[tab] = current.to_owned();
            self.removing_profile = None;
        }
        if self.removing_profile.as_ref() == Some(&(tab, current.to_owned())) {
            if ui
                .add(Button::new(RichText::new("Confirm remove").color(look().red)))
                .clicked()
            {
                *result = Some(kind.switch_desktop(&self.db, &self.original, None, &self.m));
            }
            if ui.button("Keep").clicked() {
                self.removing_profile = None;
            }
        } else if ui
            .button("Remove")
            .on_hover_text("Remove this profile and return to Default.")
            .clicked()
        {
            self.removing_profile = Some((tab, current.to_owned()));
            self.naming_profile = None;
        }
    }

    fn profiles(&mut self, ui: &mut Ui) {
        self.thinking(ui);
        ui.add_space(4.);
        self.ai_picker(ui);
        ui.add_space(4.);
        let on = self.b["ModelRouting"] != false;
        let effect = if on {
            "Each task gets a model and effort that suit it."
        } else {
            "Every task uses its account's Build model and effort. Presets are off."
        };
        if master(ui, "Model routing", effect, on) {
            self.b["ModelRouting"] = json!(!on);
        }
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.add_enabled_ui(on, |ui| presets(ui, &mut self.b));
        });
        ui.add_space(4.);
        segmented(ui, &mut self.model_view, &[
            (ModelView::All, "All classes", "What every account runs for each task class."),
            (ModelView::Custom, "Custom", "Your own account order, models and effort for each task class."),
        ]);
        ui.add_space(2.);
        match self.model_view {
            ModelView::All => self.all_classes(ui),
            ModelView::Custom => self.custom(ui),
        }
        for (name, accounts) in engine::preset_table(&self.b, &self.r).unwrap_or_default() {
            let missing = rows(&self.b["AccountOrder"])
                .iter()
                .map(s)
                .filter(|alias| !accounts.contains_key(*alias))
                .map(|alias| self.label(alias))
                .collect::<Vec<_>>();
            if !missing.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    ui.colored_label(
                        look().gold,
                        format!("{name} has no model on {}", missing.join(", ")),
                    );
                    if ui.small_button(format!("Set {name}")).clicked() {
                        self.selected_profile = name.clone();
                        self.model_view = ModelView::Custom;
                    }
                });
            }
        }
    }

    /// The chat AI, not the table, makes the first choice for each task.
    fn suggested(&self) -> bool {
        self.b["ModelRouting"] != false
            && (self.b["ModelPreset"] == "Auto" || self.b["EffortPreset"] == "Auto")
    }

    /// The final model and effort of every account and class, after presets.
    fn all_classes(&mut self, ui: &mut Ui) {
        let table = match engine::preset_table(&self.b, &self.r) {
            Ok(table) => table,
            Err(e) => {
                ui.colored_label(look().gold, format!("{e:#}"));
                return;
            }
        };
        let mut open = None;
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            let gap = 10.;
            let name = 128.;
            let cell = ((ui.available_width() - name) / table.len() as f32 - gap).max(84.);
            let text = |ui: &mut Ui, text: RichText| {
                ui.add(Label::new(text).truncate().selectable(false));
            };
            Grid::new("all classes").spacing([gap, 12.]).show(ui, |ui| {
                small(ui, "Account");
                for (class, _) in &table {
                    small(ui, class);
                }
                ui.end_row();
                for alias in rows(&self.b["AccountOrder"]).iter().map(s) {
                    ui.vertical(|ui| {
                        ui.set_width(name);
                        ui.spacing_mut().item_spacing.y = 1.;
                        text(ui, RichText::new(self.label(alias)).strong());
                        let driver = rows(&self.b["Accounts"])
                            .iter()
                            .find(|a| a["Alias"] == alias)
                            .map_or("", |a| match family(a) {
                                "gateway" => "Gateway",
                                _ => provider(s(&a["Driver"])).0,
                            });
                        text(ui, RichText::new(driver).size(12.).color(look().dim));
                    });
                    for (class, accounts) in &table {
                        let response = ui
                            .vertical(|ui| {
                                ui.set_width(cell);
                                ui.spacing_mut().item_spacing.y = 1.;
                                let Some(target) = accounts.get(alias) else {
                                    text(ui, RichText::new("Not available").size(12.).color(look().gold));
                                    return;
                                };
                                let color = |changed, usual| if changed { look().accent } else { usual };
                                let model = model_name(&self.names, &target.model);
                                text(ui, RichText::new(model).size(12.5).color(color(target.model_changed, look().text)));
                                text(ui, RichText::new(caption(&target.effort)).size(12.).color(color(target.effort_changed, look().dim)));
                            })
                            .response
                            .interact(Sense::click())
                            .on_hover_cursor(CursorIcon::PointingHand)
                            .on_hover_text(accounts.get(alias).map_or_else(
                                || format!("Choose a model for {class}"),
                                |t| format!("{} · {}\nClick to change {class}", t.model, caption(&t.effort)),
                            ));
                        if response.clicked() {
                            open = Some(class.clone());
                        }
                    }
                    ui.end_row();
                }
            });
        });
        small(
            ui,
            if self.b["ModelRouting"] == false {
                "Model routing is off, so every class uses the Build model."
            } else if self.suggested() {
                "Chat AI reads this as a guide and can pick differently. The accent color shows what a preset changed."
            } else {
                "The accent color shows what a preset changed. Click a model to change it."
            },
        );
        if let Some(class) = open {
            self.selected_profile = class;
            self.model_view = ModelView::Custom;
        }
    }

    fn thinking(&mut self, ui: &mut Ui) {
        let accounts: Vec<_> = rows(&self.b["Accounts"])
            .iter()
            .filter(|a| rows(&self.b["AccountOrder"]).contains(&a["Alias"]))
            .cloned()
            .collect();
        let mut alias = s(&self.b["ToolThinking"]["Account"]).to_owned();
        let shown = if alias.is_empty() { "Automatic".to_owned() } else { self.label(&alias) };
        let frame = card()
            .fill(look().bg.lerp_to_gamma(look().violet, 0.1))
            .stroke(Stroke::new(1_f32, look().violet.gamma_multiply(0.6)));
        frame.show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(bold(ui, "Tool thinking", 16.));
                pill(ui, "Separate thinking runs", look().violet);
            });
            small(ui, "The account and model used when a task thinks in its own run. Planning still starts in your chat.");
            ui.horizontal_wrapped(|ui| {
                combo("thinking-account")
                    .width(190.)
                    .selected_text(&shown)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut alias, String::new(), "Automatic");
                        for account in &accounts {
                            ui.selectable_value(&mut alias, s(&account["Alias"]).to_owned(), s(&account["Label"]));
                        }
                    })
                    .response
                    .on_hover_text("Choose an account from routing priority. Automatic uses ordinary Reason routing.");
                if let Some(account) = accounts.iter().find(|a| a["Alias"] == alias) {
                    let models = account["Models"].as_object().expect("validated account");
                    let mut model = s(&self.b["ToolThinking"]["Model"]).to_owned();
                    if self.b["ToolThinking"]["Account"] != alias || !models.contains_key(&model) {
                        model = models.keys().next().cloned().unwrap_or_default();
                    }
                    let usual = account["DefaultModel"].as_str();
                    if let Some(picked) =
                        model_menu(ui, "thinking", &model, models.keys(), &self.names, usual, 230.)
                    {
                        model = picked;
                    }
                    self.b["ToolThinking"] = json!({"Account":alias,"Model":model});
                } else if alias.is_empty() {
                    self.b.as_object_mut().expect("valid bindings").remove("ToolThinking");
                }
            });
        });
    }

    fn script_editor(&mut self, ui: &mut Ui) {
        let name = profiles::Kind::Mission.active(&self.b).to_owned();
        if profiles::steps(&self.b).is_none() {
            let script = workflow_script(&self.b, &self.r);
            let steps = rows(&script).iter().map(|t| s(&t["Kind"])).collect::<Vec<_>>().join(" → ");
            card().show(ui, |ui| {
                ui.set_width(ui.available_width());
                let edit = row(ui, "Steps", &steps, |ui| {
                    ui.button("Edit the prompts")
                        .on_hover_text("Show these steps and their prompts as an editable script. Save changes to use it.")
                        .clicked()
                });
                if edit {
                    self.b["MissionProfiles"][&name]["steps"] = script.clone();
                }
            });
            return;
        }
        let order = self.b["AccountOrder"].clone();
        let accounts = self.b["Accounts"].clone();
        let steps = &mut self.b["MissionProfiles"][&name]["steps"];
        if !steps.is_array() {
            ui.colored_label(look().gold, "Invalid script.");
            if ui.button("Reset script").clicked() {
                self.b["MissionProfiles"][&name]["steps"] = profiles::starter_script();
            }
            return;
        }
        let count = rows(steps).len();
        let mut move_to = None;
        let mut remove = None;
        let mut use_rules = false;
        ui.horizontal_wrapped(|ui| {
            ui.strong(format!("Ordered script · {count} steps"));
            if ui
                .add_enabled(count < 18, Button::new("+ Add step"))
                .clicked()
            {
                steps
                    .as_array_mut()
                    .unwrap()
                    .push(json!({"Goal":"","Kind":"Change","Profile":"Build"}));
            }
            if ui
                .button("Use workflow rules")
                .on_hover_text("Remove this script when you save. Discard edits to undo.")
                .clicked()
            {
                use_rules = true;
            }
        });
        let count = rows(steps).len();
        small(
            ui,
            "Each step receives the original prompt and earlier results. Choose a class or pin an account and model.",
        );
        for (i, step) in steps.as_array_mut().unwrap().iter_mut().enumerate() {
            ui.push_id(("script", i), |ui| {
                card().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal_wrapped(|ui| {
                        ui.colored_label(look().accent, format!("{:02}", i + 1));
                        choose(
                            ui,
                            "kind",
                            &mut step["Kind"],
                            rows(&self.r["RulesByKind"]).iter().map(|k| s(&k["Kind"])),
                            110.,
                        );
                        ui.label("Class");
                        choose(
                            ui,
                            "class",
                            &mut step["Profile"],
                            rows(&self.r["Profiles"]).iter().map(|p| s(&p["Name"])),
                            115.,
                        );
                        if ui.add_enabled(i > 0, Button::new("↑")).clicked() {
                            move_to = Some((i, i - 1));
                        }
                        if ui.add_enabled(i + 1 < count, Button::new("↓")).clicked() {
                            move_to = Some((i, i + 1));
                        }
                        if ui.add_enabled(count > 1, Button::new("Remove")).clicked() {
                            remove = Some(i);
                        }
                    });
                    let mut goal = s(&step["Goal"]).to_owned();
                    if ui
                        .add(
                            TextEdit::multiline(&mut goal)
                                .hint_text("What should this step do?")
                                .margin(Margin::symmetric(9, 7))
                                .desired_width(f32::INFINITY)
                                .desired_rows(2),
                        )
                        .changed()
                    {
                        step["Goal"] = json!(goal);
                    }
                    ui.horizontal_wrapped(|ui| {
                        ui.label("Account");
                        let mut pin = step["Pin"].clone();
                        if optional_choice(ui, "pin", &mut pin, rows(&order).iter().map(s), 132.) {
                            step["Pin"] = pin;
                            step["Model"] = json!("");
                            step["Effort"] = json!("");
                        }
                        if let Some(account) =
                            rows(&accounts).iter().find(|a| a["Alias"] == step["Pin"])
                        {
                            let models = account["Models"].as_object().unwrap();
                            let mut model = step["Model"].clone();
                            ui.label("Model");
                            if optional_choice(ui, "model", &mut model, models.keys(), 160.) {
                                step["Model"] = model;
                                step["Effort"] = json!("");
                            }
                            if let Some(levels) = models.get(s(&step["Model"])) {
                                ui.label("Effort");
                                let mut effort = step["Effort"].clone();
                                if optional_choice(
                                    ui,
                                    "effort",
                                    &mut effort,
                                    rows(levels).iter().map(s),
                                    95.,
                                ) {
                                    step["Effort"] = effort;
                                }
                            }
                        } else {
                            small(ui, "Auto uses the model class and account priority.");
                        }
                    });
                })
            });
        }
        if let Some((from, to)) = move_to {
            reorder(steps, from, to);
        }
        if use_rules {
            self.b["MissionProfiles"][&name]
                .as_object_mut()
                .unwrap()
                .remove("steps");
        } else if let Some(i) = remove {
            steps.as_array_mut().unwrap().remove(i);
        }
    }

    /// The commands a prompt runs through in Mission mode.
    fn mission(&mut self, ui: &mut Ui) {
        let mode = self.b["RoutingMode"].as_str().unwrap_or("Mission").to_owned();
        let on = mode == "Mission";
        let effect = if !on {
            format!("Not used in {mode} mode. Turn on to run each prompt through these steps.")
        } else if self.b["AutoRoute"] == true {
            "Each new prompt runs through the steps below.".into()
        } else {
            "Used when you ask for the router. Automatic routing is off in General.".into()
        };
        if master(ui, "Mission workflow", &effect, on) {
            let previous = self.original.0["RoutingMode"].as_str().unwrap_or("Mission");
            self.b["RoutingMode"] = json!(match previous {
                _ if !on => "Mission",
                "Mission" => "Auto",
                previous => previous,
            });
        }
        self.profile_bar(ui);
        self.script_editor(ui);
    }

    /// The latest request, its progress and everything that edits or runs it.
    fn request(&mut self, ui: &mut Ui) {
        ui.label(bold(ui, "Current request", 16.));
        ui.add_space(5.);
        if self.m.is_null() {
            small(
                ui,
                "Send a prompt in T3 Code with Router on. It appears here with its steps when the router creates a plan.",
            );
            return;
        }
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ScrollArea::vertical().max_height(120.).show(ui, |ui| {
                ui.add(Label::new(s(store::prompt(&self.m))).wrap().selectable(true));
                if self.m["OriginalPrompt"].is_string() {
                    ui.separator();
                    small(ui, "Improved by chat AI");
                    ui.add(Label::new(s(&self.m["Objective"])).wrap().selectable(true));
                }
            });
        });
        let profile = self.view["missionProfile"].as_str().unwrap_or("Default");
        let mode = self.view["routingMode"].as_str().unwrap_or("Mission");
        let mut facts = vec![if mode == "Mission" {
            format!("Mission · {profile}")
        } else {
            format!("Routing · {mode}")
        }];
        facts.extend(local_time(s(&self.view["plannedAt"]), "%b %-d, %-I:%M %p"));
        if self.view["modelRouting"] == false {
            facts.push("Model routing off".into());
        }
        small(ui, facts.join("   ·   "));
        if mode == "Mission" && profile != profiles::Kind::Mission.active(&self.original.0) {
            ui.colored_label(
                look().gold,
                "Current tasks kept. The workflow selected in Mission applies to new requests.",
            );
        }
        if self.busy
            && ui
                .button("Stop after current task")
                .on_hover_text("Let the current run finish before stopping.")
                .clicked()
        {
            self.stop.store(true, Ordering::Relaxed);
            self.info("Stopping after this task");
        }
        ui.add_enabled_ui(!self.busy, |ui| {
            let tools = eg::collapsing_header::CollapsingState::load_with_default_open(
                ui.ctx(),
                ui.id().with("request_tools"),
                false,
            );
            self.steps(ui, tools.is_open());
            ui.add_space(10.);
            tools
                .show_header(ui, |ui| {
                    ui.strong("Edit, preview and run").on_hover_text(
                        "Add or reorder steps, preview the plan, change its policy or run it in a T3 thread.",
                    );
                })
                .body(|ui| self.request_tools(ui));
        });
    }

    fn steps(&mut self, ui: &mut Ui, editing: bool) {
        let tasks = self.view["tasks"].clone();
        let n = rows(&tasks).len();
        let done = rows(&tasks)
            .iter()
            .filter(|t| matches!(s(&t["state"]), "Done" | "Skipped"))
            .count();
        section(ui, &format!("Progress     {done} / {n}"));
        ui.add(
            ProgressBar::new(done as f32 / n.max(1) as f32)
                .fill(look().accent)
                .desired_height(5.),
        )
        .on_hover_text("Finished and skipped steps as a share of the request.");
        for (i, t) in rows(&tasks).iter().enumerate() {
            let p = &t["primary"];
            let target = &p["delegateTarget"];
            let effort = target["options"]
                .as_object()
                .and_then(|v| v.values().next())
                .map(s)
                .unwrap_or("default");
            let finished = matches!(s(&t["state"]), "Done" | "Skipped");
            card().inner_margin(10).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!("{:02}", i + 1))
                            .monospace()
                            .color(look().dim),
                    );
                    ui.strong(s(&t["kind"]));
                    pill(ui, s(&t["state"]), state_color(s(&t["state"])));
                    if editing {
                        if let Some(n) = t["estimatedAtCompletion"]
                            .as_i64()
                            .filter(|_| t["state"] != "Ready")
                        {
                            let reported = t["reportedTokens"]
                                .as_i64()
                                .map(|v| format!("   ·   {} reported", grouped(v)))
                                .unwrap_or_default();
                            small(ui, format!("~{} estimated{reported}", grouped(n)));
                        } else if let Some(n) = p["estimatedTokens"].as_i64() {
                            small(ui, format!("~{} tokens", grouped(n)));
                        }
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if (editing || !finished)
                            && ui
                                .button("Edit")
                                .on_hover_text(
                                    "Edit this task’s goal, classification, or routing assignment.",
                                )
                                .clicked()
                        {
                            self.editor = Some(t.clone());
                        }
                        if !editing {
                            return;
                        }
                        for (label, to, hint) in [("↓", i + 2, "Move down"), ("↑", i, "Move up")] {
                            if ui
                                .add_enabled(to > 0 && to <= n, Button::new(label))
                                .on_hover_text(hint)
                                .clicked()
                            {
                                self.apply(
                                    "router_task_edit",
                                    json!({"action":"move","step":i+1,"toStep":to}),
                                );
                            }
                        }
                    });
                });
                ui.label(s(&t["goal"]));
                if t["ranOn"].is_object() {
                    small(ui, format!("Ran on {}", self.ran_on(&t["ranOn"])));
                } else if !finished && p.is_null() {
                    ui.colored_label(
                        look().gold,
                        "No compatible account. Check priority, limits and Models.",
                    );
                } else if !finished {
                    small(
                        ui,
                        format!(
                            "{} · {} · {effort}",
                            self.label(s(&p["account"])),
                            model_name(&self.names, s(&target["model"]))
                        ),
                    );
                }
                let chosen = &t["aiRoute"];
                if chosen.is_object() {
                    small(
                        ui,
                        format!("Why: {}", s(&t["reason"]).trim_start_matches("AI / ")),
                    );
                    if !finished && p.is_object() && chosen["account"] != p["account"] {
                        ui.colored_label(look().gold, format!("Rerouted from {}", self.ran_on(chosen)));
                    }
                }
                result(ui, i, t);
            });
        }
    }

    fn ran_on(&self, v: &V) -> String {
        format!(
            "{} · {} · {}",
            self.label(s(&v["account"])),
            model_name(&self.names, s(&v["model"])),
            s(&v["effort"])
        )
    }

    fn request_tools(&mut self, ui: &mut Ui) {
            ui.collapsing("Estimates and routing preview",|ui|{
        let analysis=&self.view["projectAnalysis"];
        if analysis.is_object(){
            small(ui,format!("{} project files{}   ·   {} reported samples",analysis["files"],if analysis["partial"]==true{" (partial scan)"}else{""},analysis["reportedSamples"]));
        }
        for b in rows(&self.view["accountBudgets"]).iter().filter(|b|b["pendingTasks"].as_u64().unwrap_or(0)>0) {
            let percent=b["averageTaskPercent"].as_f64().map(|n|format!("{n:.2}% of local budget per task")).unwrap_or_else(||"limit % unavailable".into());
            small(ui,format!("{}   ·   ~{} tokens remaining work   ·   ~{} per task   ·   {percent}",self.label(s(&b["account"])),grouped(b["pendingTokens"].as_i64().unwrap_or(0)),grouped(b["averageTaskTokens"].as_i64().unwrap_or(0))));
        }
            if ui.button("Dry run").on_hover_text("Preview assignments without running tasks.").clicked(){match router::cli::dry(&self.db,true,None){Ok(v)=>self.preview=Some(serde_json::to_string_pretty(&v).unwrap()),Err(e)=>self.error(e)}}
            });
        if self.view["routingMode"]!="Prompt" {ui.horizontal(|ui|{ui.add(input(&mut self.add,"New task goal").desired_width(400.));if ui.add_enabled(!self.add.trim().is_empty(),Button::new("+ Add task")).on_hover_text("Append a new step to this request.").on_disabled_hover_text("Describe the task first.").clicked(){self.apply("router_task_edit",json!({"action":"add","goal":self.add}));if self.ok{self.add.clear()}}});
        }
        ui.collapsing("Request policy",|ui|{
            ui.label(format!("{}   ·   Fallback: {}",rows(&self.m["Order"]).iter().map(|a|self.label(s(a))).collect::<Vec<_>>().join(" → "),s(&self.m["Fallback"])));
            ui.horizontal_wrapped(|ui|{
                if ui.button("Use saved defaults").on_hover_text("Copy the current account and routing defaults into this request.").clicked(){let b=&self.original.0;self.apply("router_policy",json!({"order":b["AccountOrder"],"fallback":b["Fallback"],"allowProviderChange":b["AllowProviderChange"],"autoRoute":b["AutoRoute"],"autoExecute":b["AutoExecute"]}));}
                if ui.button("Clear limits").on_hover_text("Clear this request’s manual limits and its shared automatic limit records. T3 can report exhausted accounts again.").clicked(){self.apply("router_policy",json!({"clearLimited":true}));}
                if ui.button("Reset estimates").on_hover_text("Clear the request’s recorded token totals.").clicked(){self.apply("router_policy",json!({"resetTokens":true}));}
            });
        });
        if self.db.key.is_empty(){
            ui.collapsing("Live T3 thread",|ui|{
            ui.horizontal_wrapped(|ui|{
                if ui.button("Find idle threads").on_hover_text("Find T3 threads available for mission planning or execution.").clicked(){self.start("threads".into());}
                small(ui,if s(&self.m["ThreadId"]).is_empty(){"No thread attached"}else{s(&self.m["ThreadId"])});
            });
            for t in self.threads.clone(){
                if ui.button(format!("Attach   /   {}",t["title"].as_str().unwrap_or(s(&t["threadId"])))).clicked(){self.start(format!("attach {}",s(&t["threadId"])));self.threads.clear();break}
            }
            ui.add_enabled_ui(!s(&self.m["ThreadId"]).is_empty(),|ui|{ui.horizontal(|ui|{
                for (title,action) in [("Suggest plan","suggest-plan"),("Run next","step"),("Run all","run")]{
                    if action == "suggest-plan" && self.original.0["AiRouting"] != true && self.original.0["ModelPreset"] != "Auto" && (self.view["routingMode"] != "Mission" || self.view["scripted"] == true || self.view["aiRouting"] == true) {continue;}
                    if ui.button(title).clicked(){self.confirm=Some(action.into())}
                }
            });});
            });
        }else{small(ui,"This workspace runs through T3 Chat. Live CLI controls use the default project's attached thread.");}
    }

    fn usage(&mut self, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(!self.reading, highlight("Refresh usage"))
                .on_hover_text(
                    "Reload local samples and request quota for accounts that permit it.",
                )
                .clicked()
            {
                self.refresh(true);
                self.fetch(true);
            }
            if self.reading {
                ui.spinner();
            }
            small(
                ui,
                "Limits come from T3 and can be a few minutes old.",
            );
        });
        let mut accounts = rows(&self.original.0["Accounts"]).to_vec();
        accounts.extend(
            self.usage_accounts
                .iter()
                .filter(|provider| {
                    !rows(&self.original.0["Accounts"])
                        .iter()
                        .any(|a| a["Instance"] == provider["Instance"])
                })
                .cloned(),
        );
        accounts.sort_by_key(|a| (match s(&a["Driver"]) {"codex"=>0,"antigravity"=>1,"claudeAgent"=>2,_=>3},s(&a["Label"]).to_lowercase()));
        ui.add_space(4.);
        self.usage_summary(ui, &accounts);
        let mut retry = false;
        for title in ["ChatGPT", "Antigravity", "Claude", "Other accounts"] {
            let group: Vec<_> = accounts.iter().filter(|a| usage_group(s(&a["Driver"])) == title).collect();
            if group.is_empty() {
                continue;
            }
            section(ui, title);
            let width = tile_width(ui, 340., 2);
            let columns = if width < ui.available_width() - 1. { 2 } else { 1 };
            for pair in group.chunks(columns) {
                ui.horizontal_top(|ui| {
                    for account in pair {
                        ui.allocate_ui_with_layout(vec2(width, 0.), Layout::top_down(Align::Min), |ui| {
                            ui.set_width(width);
                            retry |= self.usage_card(ui, account);
                        });
                    }
                });
            }
        }
        if retry {
            self.apply("router_policy", json!({"clearLimited":true}));
        }
        let tasks = rows(&self.view["tasks"]);
        if !tasks.is_empty() {
            let done = tasks
                .iter()
                .filter(|t| matches!(s(&t["state"]), "Done" | "Skipped"))
                .count();
            section(ui, "Current request");
            card().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.strong(
                        self.view["missionProfile"]
                            .as_str()
                            .unwrap_or(s(&self.view["routingMode"])),
                    );
                    small(ui, format!("{done} of {} steps finished", tasks.len()));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .button("Open request")
                            .on_hover_text("Open the request and its steps in History")
                            .clicked()
                        {
                            self.page = HISTORY;
                            self.requests = self.db.requests();
                        }
                    });
                });
                ui.add(
                    ProgressBar::new(done as f32 / tasks.len() as f32)
                        .fill(look().accent)
                        .desired_height(6.),
                );
            });
        }
    }
    /// What is left across every account that routing uses.
    fn usage_summary(&self, ui: &mut Ui, accounts: &[V]) {
        let excluded = rows(&self.original.0["ExcludedAccounts"]);
        let routed: Vec<_> = accounts
            .iter()
            .filter(|a| {
                rows(&self.original.0["AccountOrder"]).contains(&a["Alias"]) && !excluded.contains(&a["Alias"])
            })
            .collect();
        let empty: Vec<_> = routed
            .iter()
            .filter(|a| {
                self.used_up(a)
            })
            .collect();
        let most = routed
            .iter()
            .filter_map(|a| Some((self.usage.get(s(&a["Instance"]))?.lowest()?.0, s(&a["Label"]))))
            .max_by(|a, b| a.0.total_cmp(&b.0));
        let now = chrono::Utc::now();
        // Only a window at its switch level keeps its account from being used.
        let reset = empty
            .iter()
            .filter_map(|a| {
                let quota = &self.usage.get(s(&a["Instance"]))?.quota;
                let blocked = quota.iter().filter(|q| {
                    let level = router::availability::level(&self.original.0, a, &q.id);
                    !q.third_party && q.left().is_some_and(|n| f64::from(n) <= level)
                });
                Some((blocked.map(|q| q.reset.as_str()).max()?, s(&a["Label"])))
            })
            .min();
        let width = tile_width(ui, 165., 4);
        ui.horizontal_wrapped(|ui| {
            let ready = routed.len() - empty.len();
            tile(ui, width, "Accounts ready", &format!("{ready} of {}", routed.len()), if ready == 0 { look().red } else { look().accent }, None)
                .on_hover_text("Accounts in priority above their switch level.");
            let names = empty.iter().map(|a| s(&a["Label"])).collect::<Vec<_>>().join(", ");
            let hint = if names.is_empty() { "Every account in priority is above its switch level." } else { &names };
            tile(ui, width, "Skipped", &empty.len().to_string(), if empty.is_empty() { look().text } else { look().gold }, None)
                .on_hover_text(hint);
            let (value, hint) = most.map_or(("—".to_owned(), "No limits reported"), |(left, label)| (format!("{left:.0}%"), label));
            tile(ui, width, "Most quota left", &value, look().text, None).on_hover_text(hint);
            let (value, hint) = reset.map_or(("—".to_owned(), "Nothing is waiting for a reset"), |(at, label)| {
                (until(at, now).unwrap_or_else(|| at.to_owned()), label)
            });
            tile(ui, width, "Next account back", &value, look().text, None).on_hover_text(hint);
        });
    }

    /// Whether an account is at a limit under the saved settings.
    fn used_up(&self, a: &V) -> bool {
        match self.usage.get(s(&a["Instance"])).filter(|u| u.lowest().is_some()) {
            Some(u) => u.reached(|window| router::availability::level(&self.original.0, a, window)).is_some(),
            None => self.limited.iter().any(|alias| a["Alias"] == alias.as_str()),
        }
    }

    /// One account's limits. Returns true when the user puts it back into use.
    fn usage_card(&self, ui: &mut Ui, a: &V) -> bool {
        let mut retry = false;
        let metadata = self
            .usage_accounts
            .iter()
            .find(|p| p["Instance"] == a["Instance"]);
        let key = s(&a["Alias"]);
        let used = self.m["SessionTokens"][key].as_u64().unwrap_or(0);
        let budget = a["SoftTokenBudget"].as_u64().unwrap_or(0);
        let allowed =
            metadata.is_some_and(|p| p["Enabled"] == true && p["Usage"] == true);
        let report = self
            .usage
            .get(s(&a["Instance"]))
            .filter(|_| allowed);
        let limited = self.used_up(a);
        // Set aside for the current request, by hand or by a run that stopped.
        let set_aside = !limited
            && rows(&self.m["Limited"]).contains(&a["Alias"])
            && !rows(&self.m["QuotaLimited"]).contains(&a["Alias"]);
        card().inner_margin(Margin::symmetric(14, 10)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(bold(ui, s(&a["Label"]), 14.5)).on_hover_text(s(&a["Instance"]));
                if limited {
                    pill(ui, "Skipped", look().gold).on_hover_text(
                        "A limit is empty or at its switch level. The router skips this account until it resets.",
                    );
                }
                if set_aside {
                    pill(ui, "Skipped in current request", look().dim).on_hover_text(
                        "The current request stopped using this account. New limits are not recorded.",
                    );
                    if ui.small_button("Use again").clicked() {
                        retry = true;
                    }
                }
                if !key.is_empty() && !rows(&self.original.0["AccountOrder"]).contains(&a["Alias"])
                    || key.is_empty()
                {
                    small(ui, "Not in priority");
                } else if rows(&self.original.0["ExcludedAccounts"]).contains(&a["Alias"]) {
                    small(ui, "Excluded from routing");
                }
                if report.is_none_or(|u| u.quota.is_empty()) {
                    small(
                        ui,
                        match metadata {
                            None => "Not found in T3",
                            Some(p) if p["Enabled"] != true => "Disabled in T3",
                            Some(p) if p["Usage"] != true => "Usage access is off in T3",
                            _ if self.reading => "Checking…",
                            _ => "No limits reported",
                        },
                    );
                }
            });
            for q in report.map(|u| u.quota.as_slice()).unwrap_or_default() {
                let Ok(left) = q.percentage.trim_end_matches('%').parse::<f32>() else {
                    continue;
                };
                let left = left.clamp(0., 100.);
                let color = level(left);
                ui.horizontal(|ui| {
                    ui.label(format!("{} {}", q.name, q.window).trim());
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(
                            RichText::new(format!("{left:.0}% left"))
                                .strong()
                                .color(if left <= 25. { color } else { look().text }),
                        );
                        if let Some(wait) = until(&q.reset, chrono::Utc::now()) {
                            ui.label(RichText::new(format!("Resets {wait}")).color(look().dim).size(12.))
                                .on_hover_text(local_time(&q.reset, "%A, %B %-d, %-I:%M %p").unwrap_or_default());
                        } else if !q.reset.is_empty() {
                            small(ui, format!("Resets {}", q.reset));
                        }
                    });
                });
                let (rect, response) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 6.), Sense::hover());
                ui.painter().rect_filled(rect, round(3), look().line);
                if left > 0. {
                    let width = (rect.width() * left / 100.).max(6.);
                    ui.painter().rect_filled(
                        Rect::from_min_size(rect.min, vec2(width, rect.height())),
                        round(3),
                        color,
                    );
                }
                response.on_hover_text(format!("{} remaining", q.percentage));
            }
            let samples = report.filter(|u| u.samples > 0);
            let pending = rows(&self.view["accountBudgets"]).iter().find(|b| {
                b["account"] == key && b["pendingTasks"].as_u64().unwrap_or(0) > 0
            });
            if budget == 0 && used == 0 && samples.is_none() && pending.is_none() {
                return;
            }
            ui.push_id(("usage", s(&a["Instance"])), |ui| {
                ui.collapsing(RichText::new("Token details").size(12.5).color(look().dim), |ui| {
                    if budget > 0 {
                        small(
                            ui,
                            format!(
                                "Mission: {} of {} budgeted tokens used",
                                grouped(used as i64),
                                grouped(budget as i64)
                            ),
                        );
                        ui.add(
                            ProgressBar::new((used as f32 / budget as f32).min(1.))
                                .fill(look().accent)
                                .desired_height(6.),
                        );
                    } else if used > 0 {
                        small(
                            ui,
                            format!(
                                "Mission: {} tokens recorded, including estimates. No local budget.",
                                grouped(used as i64)
                            ),
                        );
                    }
                    if let Some(b) = pending {
                        let count = |k: &str| grouped(b[k].as_i64().unwrap_or(0));
                        let share = b["pendingPercent"]
                            .as_f64()
                            .map(|n| format!(" ({n:.1}% of local budget)"))
                            .unwrap_or_default();
                        small(
                            ui,
                            format!(
                                "Ready: {} tasks, about {} tokens in total{share}, {} per task",
                                count("pendingTasks"),
                                count("pendingTokens"),
                                count("averageTaskTokens")
                            ),
                        );
                    }
                    if let Some(u) = samples {
                        small(
                            ui,
                            format!(
                                "T3 samples: {} input, {} output tokens over {} runs. Latest {}",
                                grouped(u.input as i64),
                                grouped(u.output as i64),
                                grouped(u.samples as i64),
                                local_time(&u.when, "%b %-d, %-I:%M %p")
                                    .unwrap_or_else(|| u.when.clone())
                            ),
                        );
                    }
                });
            });
        });
        retry
    }

    /// Save one setting now. Other unsaved edits stay unsaved.
    fn save_one(&mut self, key: &str, value: V, message: &str) {
        let mut next = self.original.0.clone();
        next[key] = value.clone();
        match self
            .db
            .settings_for_mission(&self.original, &next, &self.original.1, None)
        {
            Ok(()) => {
                self.original.0 = next;
                self.b[key] = value;
                self.info(message);
            }
            Err(e) => self.error(e),
        }
    }
    fn history(&mut self, ui: &mut Ui) {
        let on = store::keeps_history(&self.b);
        let effect = if on {
            "Past prompts and results are saved on this PC."
        } else {
            "Nothing new is saved. The current request stays until your next prompt."
        };
        if master(ui, "Save history", effect, on) {
            self.b["KeepHistory"] = json!(!on);
        }
        self.request(ui);
        ui.add_space(8.);
        let results = rows(&self.history).len();
        if results > 0 || self.past > 0 {
            ui.horizontal(|ui| {
                if !self.clearing {
                    if ui.button("Delete saved history").clicked() {
                        self.clearing = true;
                    }
                    return;
                }
                ui.label("Delete all finished prompts and results? Requests with work left are kept.");
                if ui.add(Button::new(RichText::new("Delete").color(look().red))).clicked() {
                    match self.db.clear_history() {
                        Ok(()) => self.info("History deleted"),
                        Err(e) => self.error(e),
                    }
                    self.clearing = false;
                    self.refresh(true);
                }
                if ui.button("Keep").clicked() {
                    self.clearing = false;
                }
            });
        }
        if !on {
            small(ui, "History is off. Turn it on to see past requests and results here.");
            return;
        }
        self.past_requests(ui);
        ui.add_space(8.);
        section(ui, "Results and account switches");
        self.results(ui);
    }

    fn past_requests(&self, ui: &mut Ui) {
        section(ui, "Past requests");
        if self.requests.is_empty() {
            small(
                ui,
                "When you send another prompt, the one above moves here with its results.",
            );
            return;
        }
        small(
            ui,
            "Your last 50 prompts and the latest request in each other project. Stored only on this PC.",
        );
        for (i, v) in self.requests.iter().enumerate() {
            let tasks = rows(&v["tasks"]);
            let count = |state: &str| tasks.iter().filter(|t| t["state"] == state).count();
            let done = count("Done") + count("Skipped");
            let (status, color) = if count("Review") > 0 {
                ("Needs review".to_owned(), look().gold)
            } else if done == tasks.len() {
                ("Finished".to_owned(), look().accent)
            } else if let Some((label, color)) = past_status(s(&v["status"])) {
                let steps = if done > 0 { format!(" · {done} of {}", tasks.len()) } else { String::new() };
                (format!("{label}{steps}"), color)
            } else if done == 0 {
                ("Not run".to_owned(), look().dim)
            } else {
                (format!("{done} of {} steps", tasks.len()), look().violet)
            };
            card().inner_margin(Margin::symmetric(14, 9)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    pill(ui, &status, color);
                    small(ui, s(&v["mode"]));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        small(
                            ui,
                            local_time(s(&v["at"]), "%b %-d, %-I:%M %p").unwrap_or_default(),
                        );
                        ui.add(
                            Label::new(RichText::new(project(v)).color(look().dim).size(12.)).truncate(),
                        );
                    });
                });
                let objective = s(&v["objective"]);
                let first = objective.lines().find(|l| !l.trim().is_empty());
                ui.add(Label::new(first.unwrap_or_default()).truncate());
                ui.push_id(("request", s(&v["at"]), i), |ui| {
                    let title = RichText::new("Prompt and steps").size(12.5).color(look().dim);
                    ui.collapsing(title, |ui| {
                        ui.add(Label::new(objective).wrap().selectable(true));
                        if v["improved"].is_string() {
                            small(ui, "Improved by chat AI");
                            ui.add(Label::new(s(&v["improved"])).wrap().selectable(true));
                        }
                        for (n, t) in tasks.iter().enumerate() {
                            ui.separator();
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(format!("{:02}", n + 1))
                                        .monospace()
                                        .color(look().dim),
                                );
                                ui.strong(s(&t["kind"]));
                                pill(ui, s(&t["state"]), state_color(s(&t["state"])));
                                if t["ranOn"].is_object() {
                                    small(ui, self.ran_on(&t["ranOn"]));
                                }
                                if let Some(n) = t["tokens"].as_i64() {
                                    small(ui, format!("{} tokens", grouped(n)));
                                }
                            });
                            if t["goal"] != v["objective"] {
                                ui.add(Label::new(s(&t["goal"])).wrap());
                            }
                            result(ui, n, t);
                        }
                    });
                });
            });
        }
    }

    fn results(&self, ui: &mut Ui) {
        if rows(&self.history).is_empty() {
            small(
                ui,
                "Completed steps and account limit events will appear here after the first run.",
            );
            return;
        }
        small(ui, "The last 500 results across all projects, newest first.");
        let mut day = String::new();
        for v in rows(&self.history).iter().rev() {
            let at = s(&v["at"]);
            let date = local_time(at, "%A, %B %-d").unwrap_or_default();
            if date != day {
                section(ui, &date);
                day = date;
            }
            card().inner_margin(Margin::symmetric(14, 9)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    let (state, color) = match s(&v["outcome"]) {
                        "done" => ("Done", look().accent),
                        "limit" => ("Limit reached", look().gold),
                        "blocked" => ("Blocked", look().gold),
                        "error" => ("Error", look().red),
                        other => (other, look().dim),
                    };
                    pill(ui, state, color);
                    ui.strong(format!("Step {}", v["step"]));
                    ui.label(self.label(s(&v["account"])))
                        .on_hover_text(s(&v["account"]));
                    if v["next"].is_string() {
                        ui.label(format!("→ {}", self.label(s(&v["next"]))));
                    }
                    small(
                        ui,
                        match s(&v["action"]) {
                            "mission_complete" => "Mission complete",
                            "continue" => "",
                            "retry_with_fallback" => "Switched account",
                            "ask_user" => "Waiting for approval",
                            "stop" => "Needs review",
                            other => other,
                        },
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        small(ui, local_time(at, "%-I:%M %p").unwrap_or_else(|| at.into()));
                        if let Some(n) = v["reportedTokens"].as_i64() {
                            small(ui, format!("{} tokens", grouped(n)));
                        } else if let Some(n) = v["estimatedTokens"].as_i64() {
                            small(ui, format!("~{} tokens", grouped(n)))
                        }
                    });
                });
                small(ui, project(v));
            });
        }
    }
    fn dialogs(&mut self, ctx: &eg::Context) {
        if let Some(mut t) = self.editor.take() {
            let mut open = true;
            let mut change = None;
            let title = format!("Edit step {}", t["step"]);
            Window::new(title)
                .id(Id::new("edit task"))
                .open(&mut open)
                .collapsible(false)
                .resizable(false)
                .default_width(540.)
                .pivot(Align2::CENTER_CENTER)
                .default_pos(ctx.screen_rect().center())
                .show(ctx, |ui| {
                    ui.set_width(540.);
                    small(ui, "Goal");
                    let mut goal = s(&t["goal"]).to_string();
                    ScrollArea::vertical().max_height(220.).show(ui, |ui| {
                        ui.add(
                            TextEdit::multiline(&mut goal)
                                .desired_width(f32::INFINITY)
                                .margin(Margin::symmetric(9, 7)),
                        );
                    });
                    t["goal"] = goal.into();
                    let o = &mut t["overrides"];
                    for k in ["pin", "model", "effort"] {
                        if s(&o[k]).is_empty() {
                            o[k] = json!("auto")
                        }
                    }
                    // Offer only what the pinned account supports.
                    let pin = s(&t["overrides"]["pin"]).to_owned();
                    let mut catalog: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
                    for a in rows(&self.b["Accounts"]) {
                        if pin != "auto" && a["Alias"] != pin {
                            continue;
                        }
                        for (id, levels) in a["Models"].as_object().into_iter().flatten() {
                            catalog
                                .entry(id.clone())
                                .or_default()
                                .extend(rows(levels).iter().map(|l| s(l).to_owned()));
                        }
                    }
                    ui.add_space(4.);
                    Grid::new("edit fields")
                        .num_columns(3)
                        .spacing([12., 6.])
                        .show(ui, |ui| {
                            for name in ["Kind", "Task class", "State"] {
                                small(ui, name);
                            }
                            ui.end_row();
                            choose(
                                ui,
                                "kind",
                                &mut t["kind"],
                                rows(&self.r["RulesByKind"]).iter().map(|k| s(&k["Kind"])),
                                150.,
                            );
                            choose(
                                ui,
                                "profile",
                                &mut t["profile"],
                                rows(&self.r["Profiles"]).iter().map(|p| s(&p["Name"])),
                                190.,
                            );
                            choose(
                                ui,
                                "state",
                                &mut t["state"],
                                ["Ready", "Review", "Done", "Skipped"],
                                120.,
                            );
                            ui.end_row();
                            for name in ["Account", "Model", "Effort"] {
                                small(ui, name);
                            }
                            ui.end_row();
                            let o = &mut t["overrides"];
                            choose(
                                ui,
                                "pin",
                                &mut o["pin"],
                                std::iter::once("auto").chain(rows(&self.m["Order"]).iter().map(s)),
                                150.,
                            );
                            choose(
                                ui,
                                "model",
                                &mut o["model"],
                                std::iter::once("auto").chain(catalog.keys().map(String::as_str)),
                                190.,
                            );
                            let model = s(&o["model"]).to_owned();
                            let levels: BTreeSet<&str> = catalog
                                .iter()
                                .filter(|(id, _)| model == "auto" || **id == model)
                                .flat_map(|(_, levels)| levels.iter().map(String::as_str))
                                .collect();
                            let known = [
                                "default", "low", "medium", "high", "xhigh", "max", "ultra",
                                "persistent", "ultrathink",
                            ];
                            if !levels.contains(s(&o["effort"])) {
                                o["effort"] = json!("auto");
                            }
                            choose(
                                ui,
                                "effort",
                                &mut o["effort"],
                                std::iter::once("auto")
                                    .chain(known.into_iter().filter(|l| levels.contains(l))),
                                120.,
                            );
                            ui.end_row();
                        });
                    // A new pin or model can make the old choices impossible.
                    if s(&t["overrides"]["pin"]) != pin {
                        t["overrides"]["model"] = json!("auto");
                        t["overrides"]["effort"] = json!("auto");
                    }
                    small(
                        ui,
                        "Auto follows account priority and the task class. Choosing an account turns off fallback for this step.",
                    );
                    ui.add_space(4.);
                    ui.horizontal(|ui| {
                        if ui
                            .add(highlight("Save task"))
                            .on_hover_text("Apply this task’s edits and routing overrides.")
                            .clicked()
                        {
                            change = Some((
                                "router_override",
                                json!({"step":t["step"],"goal":t["goal"],"state":t["state"],"kind":t["kind"],"profile":t["profile"],"pin":t["overrides"]["pin"],"model":t["overrides"]["model"],"effort":t["overrides"]["effort"]}),
                            ))
                        }
                        if self.view["routingMode"] != "Prompt"
                            && ui
                                .add_enabled(
                                    rows(&self.view["tasks"]).len() > 1,
                                    Button::new("Remove task"),
                                )
                                .on_hover_text("Remove this task from the saved plan.")
                                .on_disabled_hover_text("A mission keeps at least one task.")
                                .clicked()
                        {
                            change = Some((
                                "router_task_edit",
                                json!({"action":"remove","step":t["step"]}),
                            ))
                        }
                    });
                });
            if let Some((tool, args)) = change {
                self.apply(tool, args);
                open = !self.ok
            }
            if open {
                self.editor = Some(t)
            }
        }
        if let Some(t) = self.preview.as_mut() {
            let mut open = true;
            Window::new("Dry run   /   no messages sent")
                .open(&mut open)
                .default_size([760., 500.])
                .show(ctx, |ui| {
                    ScrollArea::both().show(ui, |ui| {
                        ui.monospace(t.as_str());
                    });
                });
            if !open {
                self.preview = None
            }
        }
        if let Some(action) = self.confirm.clone() {
            let modal = Modal::new(Id::new("confirm")).show(ctx, |ui| {
                ui.label(bold(ui, "Send work to T3?", 18.));
                ui.label(format!("{action}    /    {}", s(&self.m["ThreadId"])));
                ui.label("The attached thread may switch models and use provider quota.");
                ui.horizontal(|ui| {
                    if ui.add(highlight("Continue")).clicked() {
                        self.confirm = None;
                        self.start(action)
                    }
                    if ui.button("Cancel").clicked() {
                        self.confirm = None;
                    }
                });
            });
            if modal.should_close() {
                self.confirm = None;
            }
        }
        self.health_window(ctx);
        if self.closing {
            let modal = Modal::new(Id::new("closing")).show(ctx, |ui| {
                ui.set_width(330.);
                ui.label(bold(ui, "Save your changes?", 18.));
                ui.label("Your edits to accounts, models or workflows are not saved yet.");
                ui.add_space(6.);
                ui.horizontal(|ui| {
                    if ui.add(highlight("Save and close")).clicked() {
                        self.save();
                        self.closing = false;
                        if !self.dirty() {
                            ctx.send_viewport_cmd(ViewportCommand::Close);
                        }
                    }
                    if ui.button("Discard").clicked() {
                        (self.b, self.r) = self.original.clone();
                        self.closing = false;
                        ctx.send_viewport_cmd(ViewportCommand::Close);
                    }
                    if ui.button("Keep editing").clicked() {
                        self.closing = false;
                        router::tray::set_quitting(false);
                    }
                });
            });
            if modal.should_close() {
                self.closing = false;
                router::tray::set_quitting(false);
            }
        }
        if let Some((text, tx)) = self.question.clone() {
            let mut answer = None;
            let modal = Modal::new(Id::new("ask")).show(ctx, |ui| {
                ui.set_width(380.);
                ui.add(Label::new(text).wrap());
                ui.add_space(6.);
                ui.horizontal(|ui| {
                    if ui.add(highlight("Continue")).clicked() {
                        answer = Some(true);
                    }
                    if ui.button("Stop").clicked() {
                        answer = Some(false);
                    }
                });
            });
            if modal.should_close() {
                answer = answer.or(Some(false));
            }
            if let Some(answer) = answer {
                let _ = tx.send(answer);
                self.question = None;
            }
        }
    }

    fn health_window(&mut self, ctx: &eg::Context) {
        let mut open = self.show_health;
        Window::new("Installation check")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(480.)
            .pivot(Align2::CENTER_CENTER)
            .default_pos(ctx.screen_rect().center())
            .show(ctx, |ui| {
                ui.set_width(480.);
                for check in &self.health {
                    let (mark, color) = match check.state {
                        State::Ok => ("✔", look().accent),
                        State::Note => ("●", look().violet),
                        State::Problem => ("!", look().gold),
                    };
                    ui.horizontal_top(|ui| {
                        ui.allocate_ui(vec2(16., 20.), |ui| ui.colored_label(color, mark));
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 2.;
                            ui.label(bold(ui, check.name, 14.));
                            ui.add(Label::new(RichText::new(&check.detail).color(look().dim).size(12.5)).wrap());
                            if !check.fix.is_empty() {
                                ui.add(Label::new(RichText::new(check.fix).color(color).size(12.5)).wrap());
                            }
                        });
                    });
                    ui.add_space(4.);
                }
                ui.horizontal(|ui| {
                    if ui.add_enabled(!self.checking, Button::new("Check again")).clicked() {
                        self.check_health();
                    }
                    if self.checking {
                        ui.spinner();
                    }
                });
            });
        self.show_health = open;
    }

    /// Ctrl+S saves, Ctrl+1 to Ctrl+7 open a page and F5 reads everything again.
    fn shortcuts(&mut self, ctx: &eg::Context) {
        let pressed = |modifiers, key| ctx.input_mut(|i| i.consume_key(modifiers, key));
        // Text fields and dialogs keep their own keys.
        if self.closing || self.confirm.is_some() || self.question.is_some() || self.editor.is_some() {
            return;
        }
        if pressed(Modifiers::COMMAND, Key::S) && self.dirty() && !self.busy {
            self.save();
        }
        let keys = [Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5, Key::Num6, Key::Num7];
        for (page, key) in keys.into_iter().enumerate() {
            if pressed(Modifiers::COMMAND, key) {
                self.open_page(page);
            }
        }
        if pressed(Modifiers::NONE, Key::F5) {
            self.refresh(true);
            if !self.reading {
                self.fetch(self.page == USAGE);
            }
            self.check_health();
        }
    }

    /// Keep the window and tray icons in the colors of the theme.
    fn icons(&mut self, ctx: &eg::Context) {
        let now = (look().accent, look().ink);
        if self.icon == Some(now) {
            return;
        }
        self.icon = Some(now);
        let rgb = |c: Color32| [c.r(), c.g(), c.b()];
        let (plate, ink) = (rgb(now.0), rgb(now.1));
        let rgba = router::icon::icon(64, plate, ink);
        ctx.send_viewport_cmd(ViewportCommand::Icon(Some(Arc::new(IconData { rgba, width: 64, height: 64 }))));
        if let Some(tray) = &self.tray {
            tray.recolor(plate, ink);
        }
    }

    fn open_page(&mut self, page: usize) {
        self.page = page;
        // An old input hint does not apply to another page.
        if !self.ok && !self.busy {
            self.info("Ready");
        }
        if page == USAGE && !self.reading {
            self.fetch(false);
        }
        self.refresh(false);
    }
}

impl eframe::App for App {
    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        self.now.shutdown();
    }

    fn update(&mut self, ctx: &eg::Context, _: &mut eframe::Frame) {
        self.follow_prefs(ctx);
        self.events(ctx);
        self.shortcuts(ctx);
        self.icons(ctx);
        if self.hide && self.tray.is_some() {
            ctx.send_viewport_cmd(ViewportCommand::Visible(false));
        }
        self.hide = false;
        let to_tray = self.prefs.close_to_tray && self.tray.is_some() && !router::tray::quitting() && self.capture.is_none();
        self.now.apply_updates(ctx, &self.original.0);
        ctx.request_repaint_after(Duration::from_millis(if self.busy || self.reading {
            150
        } else {
            1000
        }));
        if to_tray && ctx.input(|i| i.viewport().close_requested()) {
            // Runs and unsaved edits stay as they are.
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            ctx.send_viewport_cmd(ViewportCommand::Visible(false));
        } else if self.busy && ctx.input(|i| i.viewport().close_requested()) {
            router::tray::set_quitting(false);
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.stop.store(true, Ordering::Relaxed);
            self.info("Waiting for T3 before closing. Close again after the task finishes.");
        } else if self.dirty() && !self.closing && ctx.input(|i| i.viewport().close_requested()) {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            ctx.send_viewport_cmd(ViewportCommand::Visible(true));
            self.closing = true;
        }
        TopBottomPanel::bottom("status")
            .frame(
                Frame::new()
                    .fill(look().bg)
                    .inner_margin(Margin::symmetric(16, 5)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if self.busy {
                        ui.spinner();
                    }
                    ui.colored_label(
                        if self.ok { look().accent } else { look().gold },
                        if self.ok { mark() } else { "!" },
                    );
                    ui.add(
                        Label::new(RichText::new(&self.status).color(if self.ok {
                            look().dim
                        } else {
                            look().gold
                        }))
                        .truncate(),
                    )
                    .on_hover_text(&self.status);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        small(ui, concat!("Version ", env!("CARGO_PKG_VERSION")));
                    });
                });
            });
        SidePanel::left("nav")
            .exact_width(if look().classic { 199. } else { 214. })
            .resizable(false)
            .show_separator_line(look().classic)
            .frame(
                Frame::new()
                    .fill(look().nav)
                    .inner_margin(if look().classic { Margin::same(16) } else { Margin { left: 12, right: 4, top: 4, bottom: 2 } }),
            )
            .show(ctx, |ui| outer(ui, "router", |ui| {
                ui.add_space(4.);
                ui.horizontal(|ui| {
                    logo(ui, 34.);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 0.;
                        ui.label(bold(ui, "Model Router", 16.5));
                        small(ui, "T3 CODE");
                    });
                });
                ui.add_space(18.);
                ui.spacing_mut().item_spacing.y = 4.;
                for (i, page) in PAGES.iter().enumerate() {
                    if let Some(group) = match i {
                        GENERAL => Some("routing"),
                        USAGE => Some("activity"),
                        SETTINGS => Some("app"),
                        _ => None,
                    } {
                        ui.add_space(4.);
                        small(ui, if look().classic { group.to_uppercase() } else { group.to_owned() });
                    }
                    let active = self.page == i;
                    let (rect, response) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 32.), Sense::click());
                    response.widget_info(|| {
                        WidgetInfo::selected(WidgetType::SelectableLabel, true, active, page.title)
                    });
                    let paint = ui.painter();
                    let col = if active { look().accent } else { look().dim };
                    if active || response.hovered() || response.has_focus() {
                        paint.rect_filled(
                            rect,
                            round(7),
                            if active {
                                look().soft
                            } else {
                                look().panel
                            },
                        );
                        if active && look().shadow {
                            paint.rect_stroke(rect, 0, Stroke::new(1_f32, look().accent), StrokeKind::Inside);
                        } else if active {
                            let bar = Rect::from_center_size(rect.left_center() + vec2(1.5, 0.), vec2(3., if look().classic { 18. } else { rect.height() }));
                            paint.rect_filled(bar, round(2), look().accent);
                        }
                    }
                    let p = rect.left_center();
                    paint.text(
                        p + vec2(16., 0.),
                        Align2::LEFT_CENTER,
                        page.icon,
                        FontId::new(17., look::icons(ui)),
                        col,
                    );
                    paint.text(
                        p + vec2(48., 0.),
                        Align2::LEFT_CENTER,
                        page.title,
                        if active { FontId::new(14.5, heavy(ui)) } else { FontId::proportional(14.5) },
                        if active { look().text } else { look().dim },
                    );
                    let fresh = if i == ACCOUNTS { self.unknown_accounts() } else { 0 };
                    if fresh > 0 {
                        let dot = rect.right_center() - vec2(18., 0.);
                        square(paint, dot, 9., look().accent);
                        paint.text(dot, Align2::CENTER_CENTER, fresh, FontId::proportional(11.5), look().ink);
                    }
                    if response
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .on_hover_text(if fresh > 0 { "T3 has accounts that are not in the router yet" } else { page.about })
                        .clicked()
                    {
                        self.open_page(i);
                    }
                }
                ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
                    if self.tray.is_some() && ui.button("Hide in tray").clicked() {
                        ctx.send_viewport_cmd(ViewportCommand::Visible(false));
                    }
                    ui.separator();
                    let problems = self.health.iter().filter(|c| c.state == State::Problem).count();
                    let (text, color) = match problems {
                        _ if self.checking || self.health.is_empty() => ("Checking the installation…".to_owned(), look().dim),
                        0 => (format!("{}  Installation is fine", mark()), look().accent),
                        1 => ("!  1 thing needs repair".to_owned(), look().gold),
                        n => (format!("!  {n} things need repair"), look().gold),
                    };
                    if ui
                        .add(Label::new(RichText::new(text).color(color).size(12.)).sense(Sense::click()))
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .on_hover_text("Show the installation check.")
                        .clicked()
                    {
                        self.show_health = true;
                    }
                    small(ui, match self.routed() {
                        1 => "1 account in routing".to_owned(),
                        n => format!("{n} accounts in routing"),
                    });
                    ui.add_space(2.);
                    let on = self.original.0["AutoRoute"] == true;
                    ui.horizontal(|ui| {
                        ui.label(bold(ui, "Auto-route", 13.5));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            // A run in progress keeps the settings it started with.
                            let clicked = ui
                                .add_enabled_ui(!self.busy, |ui| toggle(ui, on, "Auto-route"))
                                .inner;
                            if clicked {
                                self.save_one("AutoRoute", json!(!on),
                                    if on { "Automatic routing is off" } else { "Automatic routing is on" });
                            }
                        });
                    })
                    .response
                    .on_hover_text("Route each new prompt automatically. The Router switch in a T3 chat can differ for that chat. Saved at once.");
                });
            }));
        CentralPanel::default().frame(Frame::new().fill(look().bg).inner_margin(if look().classic { Margin::symmetric(28, 20) } else { Margin { left: 6, right: 12, top: 4, bottom: 2 } })).show(ctx,|ui|{
        let dirty=self.dirty();
        outer(ui,"page",|ui|ui.horizontal(|ui|{
            ui.vertical(|ui|{
                ui.spacing_mut().item_spacing.y=4.;
                heading(ui,PAGES[self.page].title,20.);
                small(ui,PAGES[self.page].about);
            });
            ui.with_layout(Layout::right_to_left(Align::Center),|ui|{
                if self.page<USAGE||dirty{
                    if dirty&&ui.add_enabled(!self.busy,highlight("Save changes")).on_hover_text("Save the edited settings (Ctrl+S).").clicked(){
                        self.save();
                    }
                    if ui.button(if dirty{"Discard edits"}else{"Reload"}).on_hover_text(if dirty{"Return to the saved settings."}else{"Read the settings and accounts again (F5)."}).clicked(){(self.b,self.r)=self.original.clone();self.info(if dirty {"Edits discarded"} else {"Settings reloaded"});self.refresh(true);}
                    if dirty { pill(ui,"Unsaved changes",look().gold); }
                }
            });
        }));ui.add_space(8.);
        if self.page == GENERAL {
            self.general(ui);
        } else {
            ScrollArea::both().auto_shrink([false,false]).id_salt(self.page).show(ui,|ui|{
                ui.set_width(ui.available_width().max(727.)-8.);
                match self.page{ACCOUNTS=>self.accounts(ui),MODELS=>self.profiles(ui),MISSION=>self.mission(ui),USAGE=>self.usage(ui),SETTINGS=>self.app_settings(ui),_=>self.history(ui)}
            });
        }
    });
        self.dialogs(ctx);
        if let Some(dir) = &self.capture {
            if !self.reading && self.now.ready() { self.frame += 1; }
            if self.frame == 5 {
                ctx.send_viewport_cmd(ViewportCommand::Screenshot(Default::default()));
            }
            ctx.request_repaint();
            if let Some(img) = ctx.input(|i| {
                i.events.iter().find_map(|e| {
                    if let Event::Screenshot { image, .. } = e {
                        Some(image.clone())
                    } else {
                        None
                    }
                })
            }) {
                let bytes = img
                    .pixels
                    .iter()
                    .flat_map(|p| p.to_array())
                    .collect::<Vec<_>>();
                let _ = image::save_buffer(
                    dir.join(format!("{}.png", PAGES[self.page].title)),
                    &bytes,
                    img.width() as u32,
                    img.height() as u32,
                    image::ColorType::Rgba8,
                );
                self.frame = 0;
                if self.page == SETTINGS {
                    ctx.send_viewport_cmd(ViewportCommand::Close)
                } else {
                    self.page += 1
                }
            }
        }
    }
}
/// How an unfinished request stands when its step count alone would mislead:
/// one that is on its first step has no finished steps, but it did run.
fn past_status(status: &str) -> Option<(&'static str, Color32)> {
    Some(match status {
        "Failed" => ("Failed", look().red),
        "Blocked" => ("Blocked", look().red),
        "Canceled" => ("Canceled", look().dim),
        "WaitingForConfirmation" | "WaitingForUserInput" => ("Waiting for you", look().gold),
        "Paused" => ("Paused", look().gold),
        "Executing" | "Delegating" | "Verifying" | "Reviewing" | "SwitchingAccounts" | "Retrying" => ("Running", look().accent),
        _ => return None,
    })
}

/// Other window sizes for screenshots with T3_ROUTER_CAPTURE_DIR.
fn capture_size(side: &str) -> Option<f32> {
    std::env::var_os("T3_ROUTER_CAPTURE_DIR")?;
    std::env::var(format!("T3_ROUTER_CAPTURE_{side}")).ok()?.parse().ok()
}
fn launch() -> Result<()> {
    let mut args = std::env::args().skip(1);
    let mut root = None;
    let mut key = String::new();
    let mut hidden = false;
    while let Some(k) = args.next() {
        match k.as_str() {
            "--root" => root = args.next(),
            "--hidden" => hidden = true,
            "--workspace" => key = args.next().unwrap_or_default(),
            _ => anyhow::bail!("Unknown option {k}"),
        }
    }
    let db = Store::new(&store::root(root.as_deref())?, &key)?;
    // A second start shows the app that already runs. Screenshots use their own.
    if std::env::var_os("T3_ROUTER_CAPTURE_DIR").is_none() && (hidden && router::tray::is_running() || !hidden && router::tray::show_running()?) {
        return Ok(());
    }
    let opts = eframe::NativeOptions {
        viewport: ViewportBuilder::default()
            .with_inner_size([capture_size("WIDTH").unwrap_or(1200.), capture_size("HEIGHT").unwrap_or(860.)])
            .with_min_inner_size(MIN_SIZE)
            .with_icon(IconData {
                rgba: router::icon::icon(64, router::icon::PLATE, router::icon::INK),
                width: 64,
                height: 64,
            }),
        persist_window: false,
        ..Default::default()
    };
    eframe::run_native(
        router::tray::TITLE,
        opts,
        Box::new(move |cc| Ok(Box::new(App::new(&cc.egui_ctx, db, hidden)?))),
    )
    .map_err(|e| anyhow::anyhow!("{e}"))
}
fn main() {
    if let Err(e) = launch() {
        let text = format!("{e:#}\0").encode_utf16().collect::<Vec<_>>();
        unsafe {
            windows_sys::Win32::UI::WindowsAndMessaging::MessageBoxW(
                std::ptr::null_mut(),
                text.as_ptr(),
                windows_sys::w!("T3 Model Router"),
                0x10,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_request_on_its_first_step_is_not_listed_as_not_run() {
        assert_eq!(past_status("Executing").unwrap().0, "Running");
        assert_eq!(past_status("WaitingForConfirmation").unwrap().0, "Waiting for you");
        for quiet in ["", "Queued", "Completed", "Unknown"] {
            assert!(past_status(quiet).is_none());
        }
    }

    #[test]
    fn dragging_the_mark_on_a_usage_bar_sets_its_level() {
        let ctx = eg::Context::default();
        let quota = router::providers::Quota {
            id: "primary".into(), third_party: false, name: String::new(),
            window: "5h".into(), percentage: "90%".into(), reset: String::new(),
        };
        let mut meter = Meter { quota, left: 90., mark: Some(20), custom: true, editable: true, own: false };
        let frame = |meter: &Meter, events: Vec<Event>| {
            let mut out = vec![];
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(450., 200.))),
                events,
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    ui.spacing_mut().interact_size.y = 16.;
                    out = usage_bars(ui, "one", std::slice::from_ref(meter), false);
                });
            });
            out
        };
        // The bar starts after the indent and is 400 wide, below one line of text.
        let at = |percent: f32| pos2(50. + 4. * percent, 26.);
        let button = |pos, pressed| Event::PointerButton {
            pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE,
        };
        assert!(frame(&meter, vec![]).is_empty());
        frame(&meter, vec![Event::PointerMoved(at(20.)), button(at(20.), true)]);
        let level = |percent| vec![("primary".to_owned(), Some(percent))];
        assert_eq!(frame(&meter, vec![Event::PointerMoved(at(35.))]), level(35));
        meter.mark = Some(35);
        // Past either end stays in range.
        assert_eq!(frame(&meter, vec![Event::PointerMoved(at(140.))]), level(99));
        assert_eq!(frame(&meter, vec![Event::PointerMoved(at(-9.))]), level(0));
        frame(&meter, vec![button(at(35.), false)]);
        meter.editable = false;
        frame(&meter, vec![Event::PointerMoved(at(50.)), button(at(50.), true)]);
        assert!(frame(&meter, vec![Event::PointerMoved(at(60.))]).is_empty());
    }

    #[test]
    fn a_reset_is_counted_down_in_its_two_largest_units() {
        let now = "2026-12-23T12:00:00Z".parse().unwrap();
        for (at, text) in [
            ("2026-12-23T11:00:00Z", "now"),
            ("2026-12-23T12:12:30Z", "in 12m"),
            ("2026-12-23T15:05:00Z", "in 3h 05m"),
            ("2026-12-26T16:30:00Z", "in 3d 4h"),
        ] {
            assert_eq!(until(at, now).as_deref(), Some(text));
        }
        assert_eq!(until("soon", now), None);
    }
}
