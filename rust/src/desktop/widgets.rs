//! Shared controls of every page.
use super::*;

pub(super) fn highlight(t: &str) -> Button<'_> {
    Button::new(RichText::new(t).color(look().ink).strong())
        .fill(look().accent)
        .min_size(vec2(90., 30.))
}
/// The semibold typeface, or the usual one where Windows does not have it.
pub(super) fn heavy(ui: &Ui) -> FontFamily {
    let family = FontFamily::Name("Semibold".into());
    if ui.fonts(|f| f.families().contains(&family)) { family } else { FontFamily::Proportional }
}
pub(super) fn bold(ui: &Ui, t: impl Into<String>, size: f32) -> RichText {
    RichText::new(t).family(heavy(ui)).size(size).strong()
}
/// One figure with its name. Tiles that can be pressed light up on hover.
pub(super) fn tile(ui: &mut Ui, width: f32, name: &str, value: &str, color: Color32, active: Option<bool>) -> Response {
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
pub(super) fn tile_width(ui: &Ui, least: f32, most: usize) -> f32 {
    let gap = ui.spacing().item_spacing.x;
    let width = ui.available_width();
    let count = (((width + gap) / (least + gap)) as usize).clamp(1, most);
    ((width - gap * (count - 1) as f32) / count as f32).floor()
}
/// Time left until a moment, in its two largest units.
pub(super) fn until(value: &str, now: chrono::DateTime<chrono::Utc>) -> Option<String> {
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
pub(super) fn logo(ui: &mut Ui, size: f32) {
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
pub(super) fn square(paint: &Painter, center: Pos2, half: f32, color: Color32) {
    if look().classic {
        paint.circle_filled(center, half, color);
        return;
    }
    paint.rect_filled(Rect::from_center_size(center, Vec2::splat(half * 1.8)), 0, color);
}
pub(super) fn small(ui: &mut Ui, t: impl Into<String>) {
    ui.label(RichText::new(t).color(look().dim).size(12.));
}
pub(super) fn card() -> Frame {
    Frame::new()
        .fill(look().panel)
        .stroke(Stroke::new(1_f32, look().line))
        .corner_radius(round(12))
        .inner_margin(14)
}
/// egui points the arrow up when the menu would open upwards, which reads as a
/// different state. Every menu here keeps the same arrow.
pub(super) fn combo(id: impl std::hash::Hash) -> ComboBox {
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
pub(super) fn pill(ui: &mut Ui, text: &str, color: Color32) -> Response {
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
pub(super) fn row<R>(ui: &mut Ui, title: &str, effect: &str, control: impl FnOnce(&mut Ui) -> R) -> R {
    row_with(ui, title, effect, 170., control)
}
/// A setting whose control needs `space`.
pub(super) fn row_with<R>(ui: &mut Ui, title: &str, effect: &str, space: f32, control: impl FnOnce(&mut Ui) -> R) -> R {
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
pub(super) fn segmented<T: Copy + PartialEq>(ui: &mut Ui, value: &mut T, options: &[(T, &str, &str)]) -> bool {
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
pub(super) fn master(ui: &mut Ui, title: &str, effect: &str, on: bool) -> bool {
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
pub(super) fn step_button(symbol: &str) -> Button<'_> {
    Button::new(symbol).min_size(vec2(28., 30.))
}
pub(super) fn input<'a>(text: &'a mut String, hint: &str) -> TextEdit<'a> {
    TextEdit::singleline(text)
        .hint_text(hint.to_owned())
        .margin(Margin::symmetric(9, 6))
}
pub(super) fn provider(driver: &str) -> (&str, Color32) {
    match driver {
        "codex" => ("ChatGPT", look().green),
        "antigravity" => ("Antigravity", look().violet),
        "claudeAgent" => ("Claude", look().coral),
        other => (other, look().dim),
    }
}
/// Gateways such as OpenRouter run on T3's Claude agent but serve other vendors.
pub(super) fn badge(ui: &mut Ui, account: &V, label: &str) {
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
pub(super) fn caption(value: &str) -> &str {
    match value {
        "ConfirmFirst" => "Ask first",
        "auto" => "Auto",
        "default" => "Default",
        other => other,
    }
}
pub(super) fn grouped(n: i64) -> String {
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
pub(super) fn level(left: f32) -> Color32 {
    if left <= 10. {
        look().red
    } else if left <= 25. {
        look().gold
    } else {
        look().accent
    }
}
pub(super) fn local_time(value: &str, format: &str) -> Option<String> {
    chrono::DateTime::parse_from_rfc3339(value)
        .ok()
        .map(|t| t.with_timezone(&chrono::Local).format(format).to_string())
}
pub(super) fn section(ui: &mut Ui, t: &str) {
    ui.add_space(11.);
    heading(ui, t, 16.);
    ui.add_space(4.);
}
pub(super) fn choose(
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
pub(super) fn state_color(state: &str) -> Color32 {
    match state {
        "Review" => look().gold,
        "Done" => look().accent,
        "Ready" => look().violet,
        _ => look().dim,
    }
}
/// Returns true when clicked.
pub(super) fn toggle(ui: &mut Ui, on: bool, label: &str) -> bool {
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
/// The handle a row is dragged by.
pub(super) fn grip(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(17., 36.), Sense::hover());
    for x in [-2.5, 2.5] {
        for y in [-5., 0., 5.] {
            square(ui.painter(), rect.center() + vec2(x, y), 1.45, look().dim);
        }
    }
}
/// A model's name in T3, without the parts every row of its provider shares.
pub(super) fn model_name(names: &BTreeMap<String, String>, id: &str) -> String {
    let name = names.get(id).map_or(id, String::as_str);
    let name = name.strip_prefix("Claude ").or_else(|| name.strip_prefix("claude-")).unwrap_or(name);
    // T3 writes some names with hyphens in place of spaces.
    let gpt = name.strip_prefix("GPT-").and_then(|rest| rest.split_once('-'));
    gpt.map_or_else(|| name.to_owned(), |(version, rest)| format!("GPT-{version} {rest}"))
}
/// A menu of models by their names in T3, with a search field for long lists.
pub(super) fn model_menu<'a>(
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
pub(super) fn optional_choice(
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
pub(super) fn reorder(list: &mut V, i: usize, j: usize) {
    if let Some(v) = list.as_array_mut()
        && i < v.len()
        && j < v.len()
    {
        let a = v.remove(i);
        v.insert(j, a);
    }
}
