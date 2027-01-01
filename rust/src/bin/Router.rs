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

#[path = "../desktop/accounts.rs"]
mod accounts;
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
#[path = "../desktop/dialogs.rs"]
mod dialogs;
#[path = "../desktop/files.rs"]
mod files;
#[path = "../desktop/history.rs"]
mod history;
#[path = "../desktop/insights.rs"]
mod insights;
#[path = "../desktop/look.rs"]
mod look;
#[path = "../desktop/map.rs"]
mod map;
#[path = "../desktop/mission.rs"]
mod mission;
#[path = "../desktop/models.rs"]
mod models;
#[path = "../desktop/now.rs"]
mod now;
#[path = "../desktop/notify.rs"]
mod notify;
#[path = "../desktop/prefs.rs"]
mod prefs;
#[path = "../desktop/projects.rs"]
mod projects;
#[path = "../desktop/usage.rs"]
mod usage;
#[path = "../desktop/widgets.rs"]
mod widgets;

use history::result;
use look::{framed, heading, look, mark, outer, round};
use models::{effort_choices, family, model_choices};
use widgets::*;

const GENERAL: usize = 0;
const ACCOUNTS: usize = 1;
const MODELS: usize = 2;
const MISSION: usize = 3;
const PROJECTS: usize = 4;
const USAGE: usize = 5;
const HISTORY: usize = 6;
const INSIGHTS: usize = 7;
const SETTINGS: usize = 8;
/// The smallest window that shows every page in full, before text size.
const MIN_SIZE: Vec2 = vec2(990., 620.);
struct Page {
    title: &'static str,
    icon: &'static str,
    about: &'static str,
}
const PAGES: [Page; 9] = [
    Page { title: "General", icon: "⚙", about: "What happens to each prompt, with the settings for every step" },
    Page { title: "Accounts", icon: "◎", about: "Which accounts new tasks use, and in what order" },
    Page { title: "Models", icon: "≡", about: "The model and reasoning effort for each kind of task" },
    Page { title: "Mission", icon: "▷", about: "The steps each prompt follows in Mission mode" },
    Page { title: "Projects", icon: "▣", about: "Settings that one project keeps for itself" },
    Page { title: "Usage", icon: "◔", about: "Remaining provider limits, with reset times in local time" },
    Page { title: "History", icon: "↺", about: "Your prompts, their steps and results" },
    Page { title: "Insights", icon: "▥", about: "How past runs went, by account, model, project and kind of task" },
    Page { title: "App settings", icon: "◐", about: "Theme, window and startup. Changes apply at once" },
];
#[derive(Clone, Copy, PartialEq)]
enum ModelView {
    All,
    Custom,
}

enum Msg {
    Status(String),
    Done(Result<V>),
    Threads(Result<Vec<V>>),
    Improved(Result<V>),
    Usage(Result<BTreeMap<String, Usage>>),
    Health(Vec<Check>),
    /// A newer release, if GitHub has one, and whether the user asked.
    Newer(Result<Option<String>>, bool),
    /// An export or import ended, or the user closed its window.
    Filed(Option<Result<String>>),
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
    /// Saved results for Insights, History and Projects.
    results: insights::Results,
    /// A project folder being typed, and the ones added but without rules yet.
    new_project: String,
    added_projects: BTreeSet<String>,
    /// A file window is open, or its file is being read or written.
    filing: bool,
    /// A newer release, and when GitHub was last asked.
    newer: Option<String>,
    asked: Option<Instant>,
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
            results: insights::Results::default(),
            new_project: String::new(),
            added_projects: BTreeSet::new(),
            filing: false,
            newer: None,
            asked: None,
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
        if self.page == PROJECTS {
            self.requests = self.db.requests();
        }
        if matches!(self.page, PROJECTS | HISTORY | INSIGHTS) && let Err(e) = self.results.read(&self.db.root) {
            self.error(format!("Cannot read past results. {e:#}"));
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
                Msg::Newer(found, by_hand) => match found {
                    Ok(newer) => {
                        if by_hand && newer.is_none() {
                            self.info("This is the newest version");
                        }
                        self.newer = newer;
                    }
                    Err(e) if by_hand => self.error(format!("Cannot check for updates. {e:#}")),
                    // Being offline is no problem to report.
                    Err(_) => (),
                },
                Msg::Filed(done) => {
                    self.filing = false;
                    match done {
                        Some(Ok(text)) => {
                            self.refresh(true);
                            self.info(text);
                        }
                        Some(Err(e)) => self.error(e),
                        None => (),
                    }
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

    /// Ctrl+S saves, Ctrl+1 to Ctrl+9 open a page and F5 reads everything again.
    fn shortcuts(&mut self, ctx: &eg::Context) {
        let pressed = |modifiers, key| ctx.input_mut(|i| i.consume_key(modifiers, key));
        // Text fields and dialogs keep their own keys.
        if self.closing || self.confirm.is_some() || self.question.is_some() || self.editor.is_some() {
            return;
        }
        if pressed(Modifiers::COMMAND, Key::S) && self.dirty() && !self.busy {
            self.save();
        }
        let keys = [Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5, Key::Num6, Key::Num7, Key::Num8, Key::Num9];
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
        if let Some(page) = router::tray::take_click() {
            self.open_page(page);
            self.now.on |= page == GENERAL;
        }
        let to_tray = self.prefs.close_to_tray && self.tray.is_some() && !router::tray::quitting() && self.capture.is_none();
        self.look_for_update(false);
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
                // A low window keeps every page and the controls below them in view.
                let tight = ui.available_height() < 620.;
                ui.add_space(if tight { 6. } else { 18. });
                ui.spacing_mut().item_spacing.y = if tight { 1. } else { 4. };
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
                        ui.allocate_exact_size(vec2(ui.available_width(), if tight { 29. } else { 32. }), Sense::click());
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
                    if let Some(version) = &self.newer
                        && ui
                            .add(Label::new(RichText::new(format!("⬆  Version {version} is out")).color(look().accent).size(12.)).sense(Sense::click()))
                            .on_hover_cursor(CursorIcon::PointingHand)
                            .on_hover_text("Open the release page on GitHub.")
                            .clicked()
                    {
                        ctx.open_url(OpenUrl::new_tab(router::updates::PAGE));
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
                match self.page{ACCOUNTS=>self.accounts(ui),MODELS=>self.profiles(ui),MISSION=>self.mission(ui),PROJECTS=>self.projects(ui),INSIGHTS=>self.insights(ui),USAGE=>self.usage(ui),SETTINGS=>self.app_settings(ui),_=>self.history(ui)}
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
                    self.open_page(self.page + 1)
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
    use super::{accounts::*, *};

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
            window: "5h".into(), percentage: "90%".into(), reset: String::new(), minutes: None,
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
