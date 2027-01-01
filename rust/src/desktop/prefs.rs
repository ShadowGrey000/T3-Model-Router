//! The App settings page: how the app looks and behaves. These settings have a
//! file of their own, apply at once and never touch routing.
use super::*;
use router::{appearance::{self, Style as Kind, THEMES, Theme}, startup, tray};
use serde::{Deserialize, Serialize};

const FOLLOW: &str = "follow";
const ZOOM: std::ops::RangeInclusive<f32> = 0.8..=1.5;
const ACCENTS: [[u8; 3]; 8] = [
    [0x79, 0xc7, 0xd6], [0xbd, 0x8c, 0xda], [0x62, 0xe0, 0xbf], [0x70, 0xb9, 0xee],
    [0x69, 0xd6, 0x9a], [0xf0, 0x9a, 0x64], [0xf0, 0x7a, 0xa8], [0xe8, 0xc4, 0x6a],
];

#[derive(Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
enum Frames {
    #[default]
    Theme,
    System24,
    Shadow,
    Classic,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct Prefs {
    /// The ID of a theme, or "follow" for the one T3 Code uses.
    theme: String,
    light: bool,
    frames: Frames,
    accent: Option<[u8; 3]>,
    background: Option<[u8; 3]>,
    zoom: f32,
    pub close_to_tray: bool,
    on_top: bool,
    start_page: String,
    /// Notifications: a request needs you, one finished, or accounts changed.
    notify_waiting: bool,
    notify_done: bool,
    notify_accounts: bool,
    pub check_updates: bool,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            theme: FOLLOW.into(),
            light: false,
            frames: Frames::Theme,
            accent: None,
            background: None,
            zoom: 1.,
            close_to_tray: false,
            on_top: false,
            start_page: PAGES[GENERAL].title.into(),
            notify_waiting: true,
            notify_done: true,
            notify_accounts: true,
            check_updates: true,
        }
    }
}

/// The largest text whose smallest window still fits the screen.
fn largest_text(ctx: &eg::Context) -> f32 {
    let Some(screen) = ctx.input(|i| i.viewport().monitor_size) else {
        return *ZOOM.end();
    };
    // Room for the title bar and the taskbar.
    let fits = (screen * ctx.zoom_factor() - vec2(0., 90.)) / MIN_SIZE;
    ((fits.min_elem() * 10. + 0.01).floor() / 10.).clamp(1., *ZOOM.end())
}

fn file(root: &std::path::Path) -> PathBuf {
    root.join("app.local.json")
}

impl Prefs {
    /// A missing or damaged file gives the usual settings.
    pub fn load(root: &std::path::Path) -> Self {
        let mut found: Self = store::read(&file(root))
            .ok()
            .and_then(|v| serde_json::from_value(v).ok())
            .unwrap_or_default();
        found.zoom = if found.zoom.is_finite() { found.zoom.clamp(*ZOOM.start(), *ZOOM.end()) } else { 1. };
        found
    }

    pub fn theme(&self) -> Theme {
        let mut theme = appearance::named(&self.theme, self.light).unwrap_or_else(appearance::theme);
        theme.canvas = self.background.unwrap_or(theme.canvas);
        theme.accent = self.accent.unwrap_or(theme.accent);
        theme.style = match self.frames {
            Frames::Theme => theme.style,
            Frames::System24 => Kind::System24,
            Frames::Shadow => Kind::Shadow,
            Frames::Classic => Kind::Classic,
        };
        theme
    }

    pub fn page(&self) -> usize {
        PAGES.iter().position(|p| p.title == self.start_page).unwrap_or(GENERAL)
    }

    /// Tell the monitor what the user wants to hear about.
    fn share(&self) {
        for (switch, on) in [
            (&notify::WAITING, self.notify_waiting),
            (&notify::DONE, self.notify_done),
            (&notify::ACCOUNTS, self.notify_accounts),
        ] {
            switch.store(on, Ordering::Relaxed);
        }
    }

    /// Bring a new window in line with the settings.
    pub fn start(&self, ctx: &eg::Context) {
        // Screenshots are not worth a notification.
        if std::env::var_os("T3_ROUTER_CAPTURE_DIR").is_none() {
            self.share();
        }
        look::apply(ctx, self.theme(), true);
        ctx.set_zoom_factor(self.zoom);
        if self.on_top {
            ctx.send_viewport_cmd(ViewportCommand::WindowLevel(WindowLevel::AlwaysOnTop));
        }
    }
}

/// A small picture of a theme with its name. Returns true when clicked.
fn theme_tile(ui: &mut Ui, width: f32, name: &str, theme: Theme, active: bool) -> bool {
    let l = look();
    let t = look::Look::new(theme);
    let (rect, response) = ui.allocate_exact_size(vec2(width, 86.), Sense::click());
    response.widget_info(|| WidgetInfo::selected(WidgetType::RadioButton, true, active, name));
    let paint = ui.painter();
    let hot = response.hovered() || response.has_focus();
    paint.rect_filled(rect, round(10), if active { l.soft } else { l.panel });
    let screen = Rect::from_min_size(rect.min, vec2(width, 54.)).shrink(6.);
    let corner = |radius: u8| if t.classic { radius } else { 0 };
    paint.rect_filled(screen, round(6), t.bg);
    let frame = screen.shrink(5.);
    let side = frame.with_max_x(frame.left() + frame.width() * 0.3);
    let main = frame.with_min_x(side.right() + 4.);
    for (part, fill) in [(side, t.nav), (main, if t.classic { t.panel } else { t.bg })] {
        paint.rect_filled(part, corner(5), fill);
        paint.rect_stroke(part, corner(5), Stroke::new(t.frame, t.line), StrokeKind::Inside);
    }
    let bar = |area: Rect, y: f32, share: f32, color| {
        let from = area.min + vec2(6., y);
        paint.rect_filled(Rect::from_min_size(from, vec2((area.width() - 12.) * share, 4.)), corner(2), color);
    };
    bar(side, 8., 1., t.accent);
    bar(side, 18., 0.7, t.dim);
    bar(main, 8., 0.35, t.accent);
    bar(main, 18., 0.85, t.text);
    let clip = paint.with_clip_rect(rect.shrink2(vec2(8., 0.)));
    clip.text(
        pos2(rect.left() + 9., rect.bottom() - 17.),
        Align2::LEFT_CENTER,
        name,
        FontId::proportional(12.5),
        if active { l.accent } else { l.text },
    );
    if active || hot {
        paint.rect_stroke(rect, round(10), Stroke::new(l.frame, l.accent), StrokeKind::Inside);
    } else {
        paint.rect_stroke(rect, round(10), Stroke::new(1_f32, l.line), StrokeKind::Inside);
    }
    response.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

/// A color of the user's own, or the one the theme brings.
fn color(ui: &mut Ui, title: &str, own: &mut Option<[u8; 3]>, usual: [u8; 3], choices: &[[u8; 3]]) {
    let effect = if own.is_some() { "Your own color." } else { "Comes from the theme." };
    row_with(ui, title, effect, 400., |ui| {
        let mut now = own.unwrap_or(usual);
        if ui.color_edit_button_srgb(&mut now).on_hover_text("Pick any color.").changed() {
            *own = Some(now);
        }
        for choice in choices.iter().rev() {
            let (rect, response) = ui.allocate_exact_size(vec2(20., 20.), Sense::click());
            let active = *own == Some(*choice);
            let hex = format!("#{:02x}{:02x}{:02x}", choice[0], choice[1], choice[2]);
            response.widget_info(|| WidgetInfo::selected(WidgetType::RadioButton, true, active, format!("{title} {hex}")));
            ui.painter().rect_filled(rect, round(5), Color32::from_rgb(choice[0], choice[1], choice[2]));
            if active || response.hovered() || response.has_focus() {
                ui.painter().rect_stroke(rect.expand(2.), round(7), Stroke::new(1.5_f32, look().bright), StrokeKind::Inside);
            }
            if response.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(hex).clicked() {
                *own = Some(*choice);
            }
        }
        if own.is_some() && ui.button("From theme").clicked() {
            *own = None;
        }
    });
}

impl App {
    /// Apply and save what changed. A color is saved once the mouse lets go of it.
    pub(super) fn follow_prefs(&mut self, ctx: &eg::Context) {
        // Ctrl with plus, minus or 0 changes the text size too.
        let zoom = ctx.zoom_factor();
        self.prefs.zoom = zoom.clamp(*ZOOM.start(), largest_text(ctx));
        if (self.prefs.zoom - zoom).abs() > 0.001 {
            ctx.set_zoom_factor(self.prefs.zoom);
        } else if self.sized_for != zoom
            // Just after a change these two still differ, one of them being in the old size.
            && let Some(inner) = ctx.input(|i| i.viewport().inner_rect)
            && (inner.size() - ctx.screen_rect().size()).length() < 2.
        {
            // Larger text needs a larger window. The size here is before text size.
            self.sized_for = zoom;
            ctx.send_viewport_cmd(ViewportCommand::MinInnerSize(MIN_SIZE));
            let now = inner.size();
            if now.x < MIN_SIZE.x || now.y < MIN_SIZE.y {
                ctx.send_viewport_cmd(ViewportCommand::InnerSize(now.max(MIN_SIZE)));
            }
        }
        if self.prefs == self.saved_prefs || ctx.input(|i| i.pointer.any_down()) {
            return;
        }
        let saved = serde_json::to_value(&self.prefs)
            .map_err(Into::into)
            .and_then(|v| store::atomic(&file(&self.db.root), &v));
        self.prefs.share();
        self.saved_prefs = self.prefs.clone();
        match saved {
            Ok(()) => self.info("App settings saved"),
            Err(e) => self.error(format!("App settings not saved. {e:#}")),
        }
    }

    pub(super) fn app_settings(&mut self, ui: &mut Ui) {
        let before = self.prefs.clone();
        framed(ui, "theme", |ui| self.theme_settings(ui));
        framed(ui, "window", |ui| self.window_settings(ui));
        framed(ui, "notifications", |ui| self.notification_settings(ui));
        framed(ui, "settings files", |ui| {
            small(ui, "Move your settings to another computer, keep a copy, or share Mission scripts.");
            self.transfer_buttons(ui);
        });
        framed(ui, "about", |ui| self.about(ui));
        if self.prefs.theme() != before.theme() {
            look::apply(ui.ctx(), self.prefs.theme(), false);
        }
    }

    fn theme_settings(&mut self, ui: &mut Ui) {
        let prefs = &mut self.prefs;
        let following = appearance::named(&prefs.theme, prefs.light).is_none();
        small(ui, if following {
            "The app uses the theme of T3 Code and changes with it."
        } else {
            "The app keeps this theme, whatever T3 Code uses."
        });
        let width = tile_width(ui, 128., 5);
        ui.horizontal_wrapped(|ui| {
            if theme_tile(ui, width, "Follow T3 Code", appearance::theme(), following) {
                prefs.theme = FOLLOW.into();
            }
            for theme in &THEMES {
                let active = prefs.theme == theme.id;
                if theme_tile(ui, width, theme.name, theme.colors(prefs.light), active) {
                    prefs.theme = theme.id.into();
                }
            }
        });
        ui.add_space(4.);
        if !following {
            row_with(ui, "Brightness", "The dark or light version of the theme.", 230., |ui| {
                segmented(ui, &mut prefs.light, &[(false, "Dark", ""), (true, "Light", "")]);
            });
            ui.separator();
        }
        row_with(ui, "Style", "Frames, labels and typeface.", 410., |ui| {
            segmented(ui, &mut prefs.frames, &[
                (Frames::Theme, "From theme", "The style that belongs to the theme."),
                (Frames::System24, "system24", "Strong frames, small labels and Segoe UI."),
                (Frames::Shadow, "SHADOW", "Thin frames, labels in brackets and Cascadia Mono."),
                (Frames::Classic, "Classic", "Rounded cards, as before version 1.14."),
            ]);
        });
        ui.separator();
        let mut usual = prefs.clone();
        (usual.accent, usual.background) = (None, None);
        let usual = usual.theme();
        color(ui, "Accent", &mut prefs.accent, usual.accent, &ACCENTS);
        ui.separator();
        color(ui, "Background", &mut prefs.background, usual.canvas, &[]);
        ui.separator();
        let zoom = prefs.zoom;
        let largest = largest_text(ui.ctx());
        row_with(ui, "Text size", "Makes everything larger or smaller. Ctrl with + and - works too.", 200., |ui| {
            let mut to = zoom;
            if ui.add_enabled(zoom < largest - 0.01, step_button("+")).on_hover_text("Larger").clicked() {
                to += 0.1;
            }
            if ui.button(format!("{:.0}%", zoom * 100.)).on_hover_text("Back to 100%").clicked() {
                to = 1.;
            }
            if ui.add_enabled(zoom > *ZOOM.start() + 0.01, step_button("−")).on_hover_text("Smaller").clicked() {
                to -= 0.1;
            }
            if to != zoom {
                ui.ctx().set_zoom_factor(((to * 10.).round() / 10.).clamp(*ZOOM.start(), largest));
            }
        });
    }

    fn window_settings(&mut self, ui: &mut Ui) {
        let switch = |ui: &mut Ui, title: &str, effect: &str, on: bool| row(ui, title, effect, |ui| toggle(ui, on, title));
        let starts = self.autostart;
        let mut next = starts;
        if switch(ui, "Start with Windows", if starts.is_some() {
            "The app opens when you sign in."
        } else {
            "The app opens only when you start it."
        }, starts.is_some()) {
            next = if starts.is_some() { None } else { Some(true) };
        }
        if let Some(hidden) = starts {
            ui.separator();
            if switch(ui, "Start in the tray", if hidden {
                "At sign-in, only the tray icon appears."
            } else {
                "At sign-in, the window opens."
            }, hidden) {
                next = Some(!hidden);
            }
        }
        if next != starts {
            match startup::set(&self.db.root, next) {
                Ok(()) => self.info("App settings saved"),
                Err(e) => self.error(format!("Windows did not save this. {e}")),
            }
            self.autostart = startup::state();
        }
        ui.separator();
        let on = self.prefs.close_to_tray;
        if switch(ui, "Close to the tray", if on {
            "The close button hides the window. Quit from the tray icon or below."
        } else {
            "The close button ends the app."
        }, on) {
            self.prefs.close_to_tray = !on;
        }
        ui.separator();
        let on = self.prefs.on_top;
        if switch(ui, "Always on top", if on {
            "The window stays above other windows."
        } else {
            "Other windows can cover this one."
        }, on) {
            self.prefs.on_top = !on;
            ui.ctx().send_viewport_cmd(ViewportCommand::WindowLevel(if on {
                WindowLevel::Normal
            } else {
                WindowLevel::AlwaysOnTop
            }));
        }
        ui.separator();
        row(ui, "First page", "The page the app opens on.", |ui| {
            combo("first-page").width(130.).selected_text(PAGES[self.prefs.page()].title).show_ui(ui, |ui| {
                for page in &PAGES {
                    ui.selectable_value(&mut self.prefs.start_page, page.title.to_owned(), page.title);
                }
            });
        });
    }

    fn notification_settings(&mut self, ui: &mut Ui) {
        if self.tray.is_none() {
            small(ui, "Notifications need the tray icon, which Windows did not show.");
            return;
        }
        small(ui, "Windows shows them while the app runs, also in the tray, but not while you look at it.");
        let prefs = &mut self.prefs;
        for (title, effect, on) in [
            ("A request needs you", "A plan waits for approval, or a request failed or is blocked.", &mut prefs.notify_waiting),
            ("A request finished", "All of its tasks are done.", &mut prefs.notify_done),
            ("Accounts change", "A task moved to another account, or a limit reset.", &mut prefs.notify_accounts),
        ] {
            ui.separator();
            if row(ui, title, effect, |ui| toggle(ui, *on, title)) {
                *on = !*on;
            }
        }
    }

    /// Ask GitHub for a newer release, now or when a day has passed.
    pub(super) fn look_for_update(&mut self, by_hand: bool) {
        const DAY: Duration = Duration::from_secs(24 * 60 * 60);
        if !by_hand && (!self.prefs.check_updates || self.capture.is_some() || self.asked.is_some_and(|at| at.elapsed() < DAY)) {
            return;
        }
        self.asked = Some(Instant::now());
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(Msg::Newer(router::updates::newer(), by_hand));
        });
    }

    fn about(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            logo(ui, 40.);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.;
                ui.label(bold(ui, concat!("T3 Model Router ", env!("CARGO_PKG_VERSION")), 14.));
                ui.add(Label::new(RichText::new(self.db.root.display().to_string()).size(12.).color(look().dim)).truncate());
            });
        });
        ui.add_space(4.);
        let on = self.prefs.check_updates;
        if row(ui, "Look for updates", if on {
            "Once a day, the app asks GitHub for the newest version. It sends nothing about you."
        } else {
            "The app does not contact GitHub by itself."
        }, |ui| toggle(ui, on, "Look for updates")) {
            self.prefs.check_updates = !on;
        }
        ui.add_space(4.);
        ui.horizontal_wrapped(|ui| {
            if ui.button("Open folder").on_hover_text("The programs and your settings files.").clicked()
                && let Err(e) = std::process::Command::new("explorer.exe").arg(&self.db.root).spawn()
            {
                self.error(e);
            }
            if let Some(version) = &self.newer {
                if ui.add(highlight(&format!("Get version {version}"))).on_hover_text("Open the release page on GitHub.").clicked() {
                    ui.ctx().open_url(OpenUrl::new_tab(router::updates::PAGE));
                }
            } else if ui.button("Check for updates").clicked() {
                self.look_for_update(true);
            }
            if ui.button("Check installation").clicked() {
                self.check_health();
                self.show_health = true;
            }
            let changed = self.prefs != Prefs::default();
            if ui
                .add_enabled(changed, Button::new("Reset app settings"))
                .on_hover_text("Theme, text size, window behavior, notifications and first page. Routing and Start with Windows stay.")
                .clicked()
            {
                self.prefs = Prefs::default();
                ui.ctx().set_zoom_factor(1.);
                ui.ctx().send_viewport_cmd(ViewportCommand::WindowLevel(WindowLevel::Normal));
            }
            if ui.button("Quit").on_hover_text("End the app, also when the close button only hides it.").clicked() {
                tray::set_quitting(true);
                ui.ctx().send_viewport_cmd(ViewportCommand::Close);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_settings_survive_a_restart_and_a_damaged_file() {
        let dir = tempfile::tempdir().unwrap();
        assert!(Prefs::load(dir.path()) == Prefs::default());
        let mine = Prefs { theme: "grove".into(), light: true, accent: Some([1, 2, 3]), zoom: 1.2, close_to_tray: true, ..Default::default() };
        store::atomic(&file(dir.path()), &json!(mine)).unwrap();
        assert!(Prefs::load(dir.path()) == mine);
        assert_eq!(mine.theme().accent, [1, 2, 3]);
        assert_eq!(mine.theme().canvas, [0xf3, 0xf7, 0xf4]);
        // Settings from another version keep what this one knows.
        store::atomic(&file(dir.path()), &json!({"Theme":"ocean","Zoom":9,"StartPage":"Gone","Later":1})).unwrap();
        let odd = Prefs::load(dir.path());
        assert_eq!((odd.zoom, odd.page()), (1.5, GENERAL));
        std::fs::write(file(dir.path()), "{").unwrap();
        assert!(Prefs::load(dir.path()) == Prefs::default());
    }
}
