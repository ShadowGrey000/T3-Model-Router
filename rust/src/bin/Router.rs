#![windows_subsystem = "windows"]
use anyhow::Result;
use eframe::egui::{self as eg, *};
use router::{
    engine, live,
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

const BG: Color32 = Color32::from_rgb(15, 18, 24);
const PANEL: Color32 = Color32::from_rgb(23, 28, 36);
const LINE: Color32 = Color32::from_rgb(46, 55, 69);
const DIM: Color32 = Color32::from_rgb(157, 171, 190);
const MINT: Color32 = Color32::from_rgb(100, 224, 193);
const GOLD: Color32 = Color32::from_rgb(246, 190, 115);
const INK: Color32 = Color32::from_rgb(11, 38, 35);
const PAGES: [&str; 5] = ["Accounts", "Profiles", "Mission", "Usage", "History"];
fn highlight(t: &str) -> Button<'_> {
    Button::new(RichText::new(t).color(INK).strong())
        .fill(MINT)
        .min_size(vec2(90., 30.))
}
fn small(ui: &mut Ui, t: impl Into<String>) {
    ui.label(RichText::new(t).color(DIM).size(12.));
}
fn card() -> Frame {
    Frame::new()
        .fill(PANEL)
        .stroke(Stroke::new(1_f32, LINE))
        .corner_radius(10)
        .inner_margin(15)
}
fn section(ui: &mut Ui, t: &str) {
    ui.add_space(11.);
    ui.label(RichText::new(t).size(16.).strong());
    ui.add_space(5.);
}
fn choose(
    ui: &mut Ui,
    id: &str,
    v: &mut V,
    values: impl IntoIterator<Item = impl AsRef<str>>,
    w: f32,
) {
    ComboBox::from_id_salt(id)
        .selected_text(s(v))
        .width(w)
        .show_ui(ui, |ui| {
            for item in values {
                let val = item.as_ref();
                ui.selectable_value(v, json!(val), val);
            }
        });
}
fn selection<'a>(account: &'a V, p: &'a V) -> (&'a str, &'a str) {
    let custom = &account["ProfileOverrides"][s(&p["Name"])];
    if custom.is_object() {
        return (s(&custom["Model"]), s(&custom["Effort"]));
    }
    let driver = if account["Driver"] == "codex" {
        "Codex"
    } else {
        "Antigravity"
    };
    (s(&p[driver]), s(&p["Effort"]))
}
fn toggle(ui: &mut Ui, t: &str, v: &mut V) {
    let mut on = v.as_bool().unwrap_or(false);
    if ui.checkbox(&mut on, t).changed() {
        *v = json!(on)
    }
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
fn theme(ctx: &eg::Context) {
    let mut fonts = FontDefinitions::default();
    let folder = PathBuf::from(std::env::var_os("WINDIR").unwrap_or_else(|| "C:\\Windows".into()))
        .join("Fonts");
    for (name, file) in [("Segoe", "segoeui.ttf"), ("Symbols", "seguisym.ttf")] {
        if let Ok(bytes) = std::fs::read(folder.join(file)) {
            fonts
                .font_data
                .insert(name.into(), FontData::from_owned(bytes).into());
            let family = fonts.families.get_mut(&FontFamily::Proportional).unwrap();
            if name == "Segoe" {
                family.insert(0, name.into());
            } else {
                family.push(name.into());
            }
        }
    }
    ctx.set_fonts(fonts);
    let mut v = Visuals::dark();
    v.panel_fill = BG;
    v.window_fill = PANEL;
    v.extreme_bg_color = BG;
    v.faint_bg_color = BG;
    v.override_text_color = Some(Color32::from_rgb(231, 237, 244));
    v.selection.bg_fill = Color32::from_rgb(30, 75, 71);
    v.selection.stroke = Stroke::new(1_f32, MINT);
    v.widgets.noninteractive.bg_stroke.color = LINE;
    v.widgets.inactive.weak_bg_fill = Color32::from_rgb(38, 46, 59);
    v.widgets.inactive.bg_fill = LINE;
    v.widgets.hovered.weak_bg_fill = Color32::from_rgb(53, 66, 79);
    v.widgets.hovered.bg_stroke.color = MINT;
    ctx.set_visuals(v);
    ctx.style_mut(|st| {
        st.spacing.item_spacing = vec2(9., 8.);
        st.spacing.button_padding = vec2(10., 6.);
        st.spacing.interact_size.y = 28.;
        st.text_styles
            .insert(TextStyle::Body, FontId::proportional(14.));
        st.text_styles
            .insert(TextStyle::Button, FontId::proportional(14.));
    });
}
enum Msg {
    Status(String),
    Done(Result<V>),
    Threads(Result<Vec<V>>),
    Usage(Result<BTreeMap<String, Usage>>),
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
    history: V,
    page: usize,
    profile_tab: bool,
    selected_profile: String,
    status: String,
    ok: bool,
    ws: String,
    workspaces: Vec<String>,
    goal: String,
    notes: String,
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
}
impl App {
    fn new(ctx: &eg::Context, db: Store) -> Result<Self> {
        theme(ctx);
        let (b, r) = db.config()?;
        let (tx, rx) = mpsc::channel();
        let mut app = Self {
            original: (b.clone(), r.clone()),
            b,
            r,
            ws: db.key.clone(),
            db,
            page: 0,
            profile_tab: true,
            selected_profile: "Build".into(),
            m: V::Null,
            view: V::Null,
            providers: vec![],
            history: V::Null,
            workspaces: vec![],
            status: "Ready".into(),
            ok: true,
            goal: String::new(),
            notes: String::new(),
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
        };
        app.refresh(true);
        app.fetch(false);
        Ok(app)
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
            match providers::discover() {
                Ok(p) => self.providers = p,
                Err(e) => self.error(e),
            }
            self.workspaces = vec![String::new()];
            if let Ok(files) = std::fs::read_dir(self.db.root.join("missions")) {
                for file in files.flatten() {
                    if file.path().extension().is_some_and(|e| e == "json")
                        && let Ok(v) = store::read(&file.path())
                        && let Some(k) = v["WorkspaceKey"].as_str()
                    {
                        self.workspaces.push(k.into());
                    }
                }
            }
        }
        if let Ok(c) = self.db.config()
            && c != self.original
            && self.b == self.original.0
            && self.r == self.original.1
        {
            self.b = c.0.clone();
            self.r = c.1.clone();
            self.original = c;
            self.view = V::Null;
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
                if full || self.goal == s(&self.m["Objective"]) {
                    self.goal = s(&m["Objective"]).into();
                }
                if full || self.notes == s(&self.m["Notes"]) {
                    self.notes = s(&m["Notes"]).into();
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
        self.history =
            store::read(&self.db.root.join("missions/history.local.json")).unwrap_or_default();
        self.refresh = Instant::now();
    }
    fn fetch(&mut self, probe: bool) {
        self.reading = true;
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(Msg::Usage(providers::usage(probe)));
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
        if job == "plan" {
            self.apply(
                "router_plan",
                json!({"mission":self.goal,"notes":self.notes}),
            );
            self.editor = None;
            return;
        }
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
    fn events(&mut self) {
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
                Msg::Usage(v) => {
                    self.reading = false;
                    match v {
                        Ok(u) => self.usage = u,
                        Err(e) => self.error(e),
                    }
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
        if self.refresh.elapsed() > Duration::from_secs(2) {
            self.refresh(false)
        }
    }
    fn accounts(&mut self, ui: &mut Ui) {
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                toggle(ui, "Auto-route", &mut self.b["AutoRoute"]);
                choose(
                    ui,
                    "exec",
                    &mut self.b["AutoExecute"],
                    ["Automatic", "ConfirmFirst"],
                    118.,
                );
                ui.separator();
                ui.label("Fallback");
                choose(
                    ui,
                    "fb",
                    &mut self.b["Fallback"],
                    ["Automatic", "Ask", "Off"],
                    108.,
                );
                toggle(
                    ui,
                    "Allow provider change",
                    &mut self.b["AllowProviderChange"],
                );
            });
        });
        section(ui, "Fallback priority");
        small(
            ui,
            "Drag a handle to reorder. A budget of 0 disables the local estimate limit.",
        );
        let order = self.b["AccountOrder"].clone();
        for (i, key) in rows(&order).iter().enumerate() {
            let found = rows(&self.b["Accounts"])
                .iter()
                .position(|a| a["Alias"] == *key)
                .unwrap();
            let a = &mut self.b["Accounts"][found];
            let known = self
                .providers
                .iter()
                .any(|p| p["Instance"] == a["Instance"]);
            let mut mv = None;
            let mut remove = false;
            let (row, drag) = ui.dnd_drop_zone::<usize, _>(
                card().inner_margin(Margin::symmetric(12, 10)),
                |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.dnd_drag_source(Id::new(("account", key.to_string())), i, |ui| {
                            let (rect, _) = ui.allocate_exact_size(vec2(17., 25.), Sense::hover());
                            for x in [-2.5, 2.5] {
                                for y in [-5., 0., 5.] {
                                    ui.painter().circle_filled(
                                        rect.center() + vec2(x, y),
                                        1.45,
                                        DIM,
                                    );
                                }
                            }
                        });
                        ui.label(
                            RichText::new(format!("{:02}", i + 1))
                                .monospace()
                                .color(if i == 0 { MINT } else { DIM }),
                        );
                        ui.allocate_ui_with_layout(
                            vec2(171., 40.),
                            Layout::top_down(Align::Min),
                            |ui| {
                                ui.spacing_mut().item_spacing.y = 2.;
                                ui.label(RichText::new(s(&a["Label"])).strong());
                                small(ui, format!("{}   /   {}", s(key), s(&a["Instance"])));
                            },
                        );
                        let color = if a["Driver"] == "codex" {
                            MINT
                        } else {
                            Color32::from_rgb(171, 162, 251)
                        };
                        ui.label(
                            RichText::new(if a["Driver"] == "codex" {
                                "ChatGPT"
                            } else {
                                "Antigravity"
                            })
                            .color(color),
                        );
                        if !known {
                            ui.colored_label(GOLD, "Offline")
                                .on_hover_text("No matching enabled T3 instance");
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            remove = ui
                                .add_enabled(rows(&order).len() > 1, Button::new("−"))
                                .on_hover_text("Exclude from routing")
                                .clicked();
                            if ui
                                .add_enabled(i + 1 < rows(&order).len(), Button::new("↓"))
                                .clicked()
                            {
                                mv = Some(i + 1)
                            }
                            if ui.add_enabled(i > 0, Button::new("↑")).clicked() {
                                mv = Some(i - 1)
                            }
                            let mut n = a["SoftTokenBudget"].as_u64().unwrap_or(0);
                            if ui
                                .add_sized(
                                    [100., 28.],
                                    DragValue::new(&mut n).speed(1000.).range(0..=50_000_000),
                                )
                                .changed()
                            {
                                a["SoftTokenBudget"] = if n == 0 { V::Null } else { json!(n) }
                            }
                            small(ui, "Budget");
                        });
                    });
                },
            );
            if row.response.dnd_hover_payload::<usize>().is_some() {
                ui.painter().hline(
                    row.response.rect.x_range(),
                    row.response.rect.bottom(),
                    Stroke::new(2_f32, MINT),
                );
            }
            if let Some(j) = drag {
                reorder(&mut self.b["AccountOrder"], *j, i)
            }
            if let Some(j) = mv {
                reorder(&mut self.b["AccountOrder"], i, j)
            }
            if remove {
                self.b["AccountOrder"].as_array_mut().unwrap().remove(i);
            }
        }
        for a in rows(&self.b["Accounts"].clone()) {
            if !rows(&order).contains(&a["Alias"])
                && ui
                    .button(format!("+ Add {} to priority", s(&a["Label"])))
                    .clicked()
            {
                self.b["AccountOrder"]
                    .as_array_mut()
                    .unwrap()
                    .push(a["Alias"].clone());
            }
        }
        ui.horizontal(|ui| {
            section(ui, "T3 account discovery");
            if ui.button("Scan again").clicked() {
                match providers::discover() {
                    Ok(p) => {
                        self.providers = p;
                        self.info("Refreshed T3 instances")
                    }
                    Err(e) => self.error(e),
                }
            }
        });
        small(
            ui,
            format!(
                "{} enabled instances detected. Imported accounts stay inactive until you add them to priority.",
                self.providers.len()
            ),
        );
        for p in self.providers.clone() {
            if !rows(&self.b["Accounts"])
                .iter()
                .any(|a| a["Instance"] == p["Instance"] && a["Label"] == p["Label"])
            {
                ui.horizontal(|ui| {
                    ui.label(format!("{}   /   {}", s(&p["Label"]), s(&p["Instance"])));
                    if ui.button("Import or update").clicked() {
                        match providers::import(&mut self.b, &p) {
                            Ok(()) => self.info("Review model support and save defaults"),
                            Err(e) => self.error(e),
                        }
                    }
                });
            }
        }
    }
    fn profiles(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.profile_tab, true, "By account");
            ui.selectable_value(&mut self.profile_tab, false, "Profile defaults & rules");
        });
        if self.profile_tab {
            self.account_profiles(ui);
        } else {
            self.defaults(ui);
        }
        for p in rows(&self.r["Profiles"]) {
            let name = s(&p["Name"]);
            let missing = rows(&self.b["Accounts"])
                .iter()
                .filter(|a| {
                    let (model, effort) = selection(a, p);
                    rows(&self.b["AccountOrder"]).contains(&a["Alias"])
                        && !rows(&a["Models"][model]).contains(&json!(effort))
                })
                .map(|a| s(&a["Alias"]))
                .collect::<Vec<_>>();
            if !missing.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    ui.colored_label(
                        GOLD,
                        format!("{name} unavailable on {}", missing.join(", ")),
                    );
                    if ui.small_button(format!("Edit {name}")).clicked() {
                        self.selected_profile = name.to_owned();
                        self.profile_tab = true;
                    }
                });
            }
        }
    }

    fn account_profiles(&mut self, ui: &mut Ui) {
        let profiles = rows(&self.r["Profiles"]);
        if !profiles.iter().any(|p| p["Name"] == self.selected_profile) {
            self.selected_profile = s(&profiles[0]["Name"]).to_owned();
        }
        ui.add_space(5.);
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                for p in profiles {
                    let name = s(&p["Name"]);
                    ui.selectable_value(&mut self.selected_profile, name.to_owned(), name);
                }
            });
            let p = profiles
                .iter()
                .find(|p| p["Name"] == self.selected_profile)
                .unwrap();
            let name = s(&p["Name"]);
            ui.add_space(3.);
            small(
                ui,
                format!(
                    "Defaults     ChatGPT  {}      /      Antigravity  {}      /      {} effort",
                    s(&p["Codex"]),
                    s(&p["Antigravity"]),
                    s(&p["Effort"])
                ),
            );
            ui.separator();
            let order = self.b["AccountOrder"].clone();
            let mut accounts = self.b["Accounts"]
                .as_array_mut()
                .unwrap()
                .iter_mut()
                .collect::<Vec<_>>();
            accounts.sort_by_key(|a| {
                rows(&order)
                    .iter()
                    .position(|v| v == &a["Alias"])
                    .unwrap_or(usize::MAX)
            });
            Grid::new(("account overrides", name))
                .spacing([15., 13.])
                .show(ui, |ui| {
                    for header in ["Account", "Model", "Effort", "Source", ""] {
                        small(ui, header);
                    }
                    ui.end_row();
                    for account in accounts {
                        let alias = s(&account["Alias"]).to_owned();
                        let active = rows(&order).contains(&account["Alias"]);
                        let custom = account["ProfileOverrides"][name].is_object();
                        let (current_model, current_effort) = selection(account, p);
                        let mut model = json!(current_model);
                        let mut effort = json!(current_effort);
                        ui.vertical(|ui| {
                            ui.set_width(166.);
                            ui.spacing_mut().item_spacing.y = 0.;
                            ui.add(
                                Label::new(RichText::new(s(&account["Label"])).strong()).truncate(),
                            )
                            .on_hover_text(s(&account["Label"]));
                            small(
                                ui,
                                if active {
                                    alias.clone()
                                } else {
                                    format!("{alias}   /   inactive")
                                },
                            );
                        });
                        let catalog = account["Models"].as_object().unwrap();
                        if !catalog.contains_key(current_model) {
                            model = json!("Choose model");
                        }
                        let before = model.clone();
                        choose(
                            ui,
                            &format!("model-{alias}"),
                            &mut model,
                            catalog.keys(),
                            190.,
                        );
                        let levels = rows(&account["Models"][s(&model)]);
                        if model != before && !levels.contains(&effort) {
                            effort = levels.first().cloned().unwrap_or_default();
                        }
                        let valid = levels.contains(&effort);
                        if !valid {
                            effort = json!("Choose effort");
                        }
                        ui.add_enabled_ui(!levels.is_empty(), |ui| {
                            choose(
                                ui,
                                &format!("effort-{alias}"),
                                &mut effort,
                                levels.iter().map(s),
                                115.,
                            );
                        });
                        let valid = levels.contains(&effort);
                        let changed = valid && (model != current_model || effort != current_effort);
                        if !valid {
                            ui.colored_label(GOLD, "Unavailable");
                        } else if custom || changed {
                            ui.colored_label(MINT, "Custom");
                        } else {
                            small(ui, "Default");
                        }
                        let click = ui
                            .add_enabled(
                                valid,
                                Button::new(if custom { "Reset" } else { "Customize" }),
                            )
                            .on_hover_text(if custom {
                                "Follow the shared profile again"
                            } else {
                                "Keep this pair even if the shared defaults change"
                            })
                            .clicked();
                        if click && custom {
                            engine::set_profile_override(account, name, None);
                        } else if changed || click {
                            engine::set_profile_override(
                                account,
                                name,
                                Some((s(&model), s(&effort))),
                            );
                        }
                        ui.end_row();
                    }
                });
        });
        small(
            ui,
            "Changing a model or effort creates a custom pair. Reset follows the shared profile again.",
        );
        small(
            ui,
            "Save defaults applies these choices to future dispatches. Explicit task overrides take priority.",
        );
    }

    fn defaults(&mut self, ui: &mut Ui) {
        let models = |driver: &str| {
            rows(&self.b["Accounts"])
                .iter()
                .filter(|a| a["Driver"] == driver)
                .flat_map(|a| a["Models"].as_object().unwrap().keys().cloned())
                .collect::<BTreeSet<_>>()
        };
        let codex = models("codex");
        let gemini = models("antigravity");
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            Grid::new("profiles").spacing([15., 13.]).show(ui, |ui| {
                for t in ["Profile", "ChatGPT model", "Antigravity model", "Effort"] {
                    small(ui, t)
                }
                ui.end_row();
                for p in self.r["Profiles"].as_array_mut().unwrap() {
                    let name = s(&p["Name"]).to_owned();
                    ui.strong(&name);
                    choose(ui, &format!("c{name}"), &mut p["Codex"], &codex, 160.);
                    choose(
                        ui,
                        &format!("g{name}"),
                        &mut p["Antigravity"],
                        &gemini,
                        180.,
                    );
                    choose(
                        ui,
                        &format!("e{name}"),
                        &mut p["Effort"],
                        [
                            "low",
                            "medium",
                            "high",
                            "xhigh",
                            "max",
                            "ultra",
                            "persistent",
                        ],
                        107.,
                    );
                    ui.end_row();
                }
            });
        });
        section(ui, "Task rules");
        let names = rows(&self.r["Profiles"])
            .iter()
            .map(|p| s(&p["Name"]).to_owned())
            .collect::<Vec<_>>();
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            eg::Grid::new("kinds").spacing([14., 12.]).show(ui, |ui| {
                for (idx, rule) in self.r["RulesByKind"]
                    .as_array_mut()
                    .unwrap()
                    .iter_mut()
                    .enumerate()
                {
                    let kind = s(&rule["Kind"]).to_owned();
                    small(ui, &kind);
                    choose(ui, &kind, &mut rule["Profile"], &names, 153.);
                    if idx % 2 == 1 {
                        ui.end_row();
                    }
                }
            });
            ui.separator();
            ui.horizontal_wrapped(|ui| {
                for (key, label) in [
                    ("AddInspection", "Inspect first"),
                    ("AddVerification", "Verify changes"),
                    ("AddRiskReview", "Review high risk"),
                ] {
                    toggle(ui, label, &mut self.r[key]);
                }
                let mut max = self.r["MaxTasks"].as_u64().unwrap_or(18);
                ui.label("Max tasks");
                if ui.add(DragValue::new(&mut max).range(1..=18)).changed() {
                    self.r["MaxTasks"] = max.into();
                }
            });
        });
    }

    fn mission(&mut self, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            ui.label("Workspace");
            ComboBox::from_id_salt("ws")
                .selected_text(if self.ws.is_empty() {
                    "Default"
                } else {
                    &self.ws
                })
                .width(320.)
                .show_ui(ui, |ui| {
                    for w in &self.workspaces {
                        ui.selectable_value(
                            &mut self.ws,
                            w.clone(),
                            if w.is_empty() { "Default" } else { w.as_str() },
                        );
                    }
                });
            if ui.button("Open").clicked() {
                match Store::new(&self.db.root, &self.ws) {
                    Ok(db) => {
                        self.db = db;
                        self.editor = None;
                        self.threads.clear();
                        self.refresh(true)
                    }
                    Err(e) => self.error(e),
                }
            }
            if ui.button("Rescan").clicked() {
                self.refresh(true)
            }
        });
        let enabled = self.ws == self.db.key && !self.busy;
        if self.busy && ui.button("Stop after current task").clicked() {
            self.stop.store(true, Ordering::Relaxed);
            self.info("Stopping after this task");
        }
        ui.add_enabled_ui(enabled,|ui|{
        card().show(ui,|ui|{
            ui.set_width(ui.available_width());
            ui.add(TextEdit::multiline(&mut self.goal).hint_text("What should T3 work on?").desired_width(f32::INFINITY).desired_rows(2));
            ui.add(TextEdit::singleline(&mut self.notes).hint_text("Shared notes and constraints").desired_width(f32::INFINITY));
            ui.horizontal_wrapped(|ui|{
                if ui.add_enabled(!self.goal.trim().is_empty(),highlight("Plan offline")).clicked(){
                    if self.m.is_null(){self.start("plan".into())}else{self.confirm=Some("plan".into())}
                }
                if ui.button("Save notes").clicked(){self.apply("router_policy",json!({"notes":self.notes}));}
                if ui.button("Dry run").clicked(){match router::cli::dry(&self.db,true,None){Ok(v)=>self.preview=Some(serde_json::to_string_pretty(&v).unwrap()),Err(e)=>self.error(e)}}
            });
        });
        if self.m.is_null(){return}
        let tasks=self.view["tasks"].clone();
        let n=rows(&tasks).len();
        let done=rows(&tasks).iter().filter(|t|matches!(s(&t["state"]),"Done"|"Skipped")).count();
        section(ui,&format!("Task progress     {done} / {n}"));
        ui.add(ProgressBar::new(done as f32/n.max(1) as f32).fill(MINT).desired_height(5.));
        for (i,t) in rows(&tasks).iter().enumerate(){
            let p=&t["primary"];let target=&p["delegateTarget"];
            let effort=target["options"].as_object().and_then(|v|v.values().next()).map(s).unwrap_or("");
            card().inner_margin(10).show(ui,|ui|{
                ui.set_width(ui.available_width());
                ui.horizontal(|ui|{
                    ui.colored_label(if t["state"]=="Review"{GOLD}else{MINT},format!("{:02}   {}   /   {}",i+1,s(&t["kind"]),s(&t["state"])));
                    if p.is_object(){small(ui,format!("{}   ·   {}   ·   {}   ·   ~{} tokens",s(&p["account"]),s(&target["model"]),effort,p["estimatedTokens"]))}else{ui.colored_label(GOLD,"No compatible account");}
                    ui.with_layout(Layout::right_to_left(Align::Center),|ui|{
                        if ui.button("Edit").clicked(){self.editor=Some(t.clone())}
                        for (label,to) in [("↓",i+2),("↑",i)]{if ui.add_enabled(to>0&&to<=n,Button::new(label)).clicked(){self.apply("router_task_edit",json!({"action":"move","step":i+1,"toStep":to}));}}
                    });
                });
                ui.label(s(&t["goal"]));
                if !s(&t["handoff"]).is_empty(){small(ui,s(&t["handoff"]))}
                if !s(&t["receipt"]).is_empty(){small(ui,s(&t["receipt"]))}
            });
        }
        ui.horizontal(|ui|{ui.add(TextEdit::singleline(&mut self.add).desired_width(400.).hint_text("New task goal"));if ui.button("+ Add task").clicked(){self.apply("router_task_edit",json!({"action":"add","goal":self.add}));if self.ok{self.add.clear()}}});
        ui.collapsing("Mission policy",|ui|{
            ui.label(format!("{}    /    {}",rows(&self.m["Order"]).iter().map(s).collect::<Vec<_>>().join(" → "),s(&self.m["Fallback"])));
            ui.horizontal_wrapped(|ui|{
                if ui.button("Use saved defaults").clicked(){let b=&self.original.0;self.apply("router_policy",json!({"order":b["AccountOrder"],"fallback":b["Fallback"],"allowProviderChange":b["AllowProviderChange"],"autoRoute":b["AutoRoute"],"autoExecute":b["AutoExecute"]}));}
                if ui.button("Clear limits").clicked(){self.apply("router_policy",json!({"clearLimited":true}));}
                if ui.button("Reset estimates").clicked(){self.apply("router_policy",json!({"resetTokens":true}));}
            });
        });
        if self.db.key.is_empty(){
            section(ui,"Live T3 thread");
            ui.horizontal_wrapped(|ui|{
                if ui.button("Find idle threads").clicked(){self.start("threads".into());}
                small(ui,if s(&self.m["ThreadId"]).is_empty(){"No thread attached"}else{s(&self.m["ThreadId"])});
            });
            for t in self.threads.clone(){
                if ui.button(format!("Attach   /   {}",t["title"].as_str().unwrap_or(s(&t["threadId"])))).clicked(){self.start(format!("attach {}",s(&t["threadId"])));self.threads.clear();break}
            }
            ui.add_enabled_ui(!s(&self.m["ThreadId"]).is_empty(),|ui|{ui.horizontal(|ui|{
                for (title,action) in [("Suggest plan","suggest-plan"),("Run next","step"),("Run all","run")]{
                    if ui.button(title).clicked(){self.confirm=Some(action.into())}
                }
            });});
        }else{small(ui,"This workspace runs through T3 Chat. Live CLI controls use the default project's attached thread.");}
    });
    }
    fn usage(&mut self, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(!self.reading, highlight("Refresh usage"))
                .clicked()
            {
                self.fetch(true);
            }
            if self.reading {
                ui.spinner();
            }
            small(
                ui,
                "Uses T3 samples and the Antigravity quota command for accounts with usage access.",
            );
        });
        small(
            ui,
            format!(
                "Mission estimates    /    {}",
                if self.db.key.is_empty() {
                    "Default"
                } else {
                    &self.db.key
                }
            ),
        );
        for a in rows(&self.original.0["Accounts"]) {
            let key = s(&a["Alias"]);
            let used = self.m["SessionTokens"][key].as_u64().unwrap_or(0);
            let budget = a["SoftTokenBudget"].as_u64().unwrap_or(0);
            card().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    ui.strong(s(&a["Label"]));
                    if rows(&self.m["Limited"]).contains(&a["Alias"]) {
                        ui.colored_label(GOLD, "Limit reached");
                    }
                    ui.colored_label(MINT, format!("{used} estimated tokens"));
                    small(
                        ui,
                        if budget == 0 {
                            "No local cap".into()
                        } else {
                            format!("Budget {budget}")
                        },
                    );
                });
                if budget > 0 {
                    ui.add(
                        ProgressBar::new(used as f32 / budget as f32)
                            .fill(MINT)
                            .desired_height(6.),
                    );
                }
                let u = self.usage.get(s(&a["Instance"]));
                if let Some(u) = u {
                    if u.sampled > 0 {
                        small(
                            ui,
                            format!(
                                "T3 samples    {} input + output tokens    /    last sample {}",
                                u.sampled, u.when
                            ),
                        );
                    }
                    if !u.quota.is_empty() {
                        small(
                            ui,
                            format!("Provider reported at {}    /    reset times in UTC", u.when),
                        );
                        for line in &u.quota {
                            ui.label(line);
                        }
                        return;
                    }
                }
                small(ui, "Provider quota unavailable");
            });
        }
    }
    fn history(&self, ui: &mut Ui) {
        small(
            ui,
            "Last 500 recorded outcomes across workspaces. Only Rust router events appear here.",
        );
        if rows(&self.history).is_empty() {
            section(ui, "No results recorded yet");
            small(
                ui,
                "Completed steps and account limit events will appear here after the first run.",
            );
        }
        for v in rows(&self.history).iter().rev() {
            card().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    ui.colored_label(
                        if v["outcome"] == "done" { MINT } else { GOLD },
                        s(&v["outcome"]),
                    );
                    ui.strong(format!("Step {}    {}", v["step"], s(&v["account"])));
                    if v["next"].is_string() {
                        ui.label(format!("→ {}", s(&v["next"])));
                    }
                    ui.label(s(&v["action"]));
                    small(ui, s(&v["at"]));
                });
                if !s(&v["workspace"]).is_empty() {
                    small(ui, s(&v["workspace"]));
                }
            });
        }
    }
    fn dialogs(&mut self, ctx: &eg::Context) {
        if let Some(mut t) = self.editor.take() {
            let mut open = true;
            let mut change = None;
            Window::new("Edit task").open(&mut open).collapsible(false).default_width(540.).show(ctx,|ui|{
            let mut goal=s(&t["goal"]).to_string();ui.add(TextEdit::multiline(&mut goal).desired_width(f32::INFINITY));t["goal"]=goal.into();
            ui.horizontal(|ui|{
                choose(ui,"kind",&mut t["kind"],rows(&self.r["RulesByKind"]).iter().map(|k|s(&k["Kind"])),130.);
                choose(ui,"profile",&mut t["profile"],rows(&self.r["Profiles"]).iter().map(|p|s(&p["Name"])),120.);
                choose(ui,"state",&mut t["state"],["Ready","Review","Done","Skipped"],110.);
            });
            let o=&mut t["overrides"];
            for k in ["pin","model","effort"]{if s(&o[k]).is_empty(){o[k]=json!("auto")}}
            ui.horizontal(|ui|{
                let models=rows(&self.b["Accounts"]).iter().flat_map(|a|a["Models"].as_object().unwrap().keys().map(String::as_str)).collect::<BTreeSet<_>>();
                choose(ui,"pin",&mut o["pin"],std::iter::once("auto").chain(rows(&self.m["Order"]).iter().map(s)),116.);
                choose(ui,"model",&mut o["model"],std::iter::once("auto").chain(models),178.);
                choose(ui,"effort",&mut o["effort"],["auto","low","medium","high","xhigh","max","ultra","persistent"],107.);
            });
            ui.horizontal(|ui|{
                if ui.add(highlight("Save task")).clicked(){change=Some(("router_override",json!({"step":t["step"],"goal":t["goal"],"state":t["state"],"kind":t["kind"],"profile":t["profile"],"pin":t["overrides"]["pin"],"model":t["overrides"]["model"],"effort":t["overrides"]["effort"]})))}
                if ui.button("Remove task").clicked(){change=Some(("router_task_edit",json!({"action":"remove","step":t["step"]})))}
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
            Modal::new(Id::new("confirm")).show(ctx, |ui| {
                ui.heading(if action == "plan" {
                    "Replace the saved plan?"
                } else {
                    "Send work to T3?"
                });
                if action == "plan" {
                    ui.label("The current task list and handoffs will be replaced.");
                } else {
                    ui.label(format!("{action}    /    {}", s(&self.m["ThreadId"])));
                    ui.label("The attached thread may switch models and use provider quota.");
                }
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
        }
        if let Some((text, tx)) = self.question.clone() {
            Modal::new(Id::new("ask")).show(ctx, |ui| {
                ui.label(text);
                for (name, value) in [("Retry", true), ("Stop", false)] {
                    if ui.button(name).clicked() {
                        let _ = tx.send(value);
                        self.question = None;
                    }
                }
            });
        }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &eg::Context, _: &mut eframe::Frame) {
        self.events();
        ctx.request_repaint_after(Duration::from_millis(if self.busy || self.reading {
            150
        } else {
            1000
        }));
        if self.busy && ctx.input(|i| i.viewport().close_requested()) {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.stop.store(true, Ordering::Relaxed);
            self.info("Waiting for T3 before closing. Close again after the task finishes.");
        }
        TopBottomPanel::bottom("status")
            .frame(
                Frame::new()
                    .fill(PANEL)
                    .inner_margin(Margin::symmetric(20, 8)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if self.busy {
                        ui.spinner();
                    }
                    ui.colored_label(
                        if self.ok { MINT } else { GOLD },
                        if self.ok { "●" } else { "!" },
                    );
                    ui.add(
                        Label::new(RichText::new(&self.status).color(if self.ok {
                            DIM
                        } else {
                            GOLD
                        }))
                        .truncate(),
                    )
                    .on_hover_text(&self.status);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        small(ui, "T3 MODEL ROUTER     /     RUST");
                    });
                });
            });
        SidePanel::left("nav")
            .exact_width(199.)
            .resizable(false)
            .frame(
                Frame::new()
                    .fill(Color32::from_rgb(19, 23, 30))
                    .inner_margin(16),
            )
            .show(ctx, |ui| {
                ui.add_space(9.);
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(34., 34.), Sense::hover());
                    ui.painter().rect_filled(r, 9, MINT);
                    let p = |x, y| r.min + vec2(x, y);
                    for pt in [p(24., 10.), p(24., 24.)] {
                        ui.painter()
                            .line_segment([p(10., 17.), pt], Stroke::new(2_f32, INK));
                        ui.painter().circle_filled(pt, 3., INK);
                    }
                    ui.painter().circle_filled(p(10., 17.), 3.8, INK);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 0.;
                        ui.label(RichText::new("Model Router").size(17.).strong());
                        small(ui, "T3 CODE");
                    });
                });
                ui.add_space(27.);
                for (i, t) in PAGES.iter().enumerate() {
                    let active = self.page == i;
                    let (rect, response) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 40.), Sense::click());
                    let paint = ui.painter();
                    let col = if active { MINT } else { DIM };
                    if active || response.hovered() {
                        paint.rect_filled(
                            rect,
                            7,
                            if active {
                                Color32::from_rgb(26, 55, 54)
                            } else {
                                LINE
                            },
                        );
                    }
                    let p = rect.left_center();
                    paint.text(
                        p + vec2(16., 0.),
                        Align2::LEFT_CENTER,
                        format!("0{}", i + 1),
                        FontId::monospace(12.),
                        col,
                    );
                    paint.text(
                        p + vec2(48., 0.),
                        Align2::LEFT_CENTER,
                        t,
                        FontId::proportional(15.),
                        col,
                    );
                    if response.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                        self.page = i;
                        self.refresh(false);
                    }
                }
                ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
                    if self.tray.is_some() && ui.button("Hide in tray").clicked() {
                        ctx.send_viewport_cmd(ViewportCommand::Visible(false));
                    }
                    ui.separator();
                    small(
                        ui,
                        format!(
                            "{} active accounts",
                            rows(&self.original.0["AccountOrder"]).len()
                        ),
                    );
                    ui.colored_label(
                        MINT,
                        if self.original.0["AutoRoute"] == true {
                            "●  Auto-route on"
                        } else {
                            "Manual routing"
                        },
                    );
                });
            });
        CentralPanel::default().frame(Frame::new().fill(BG).inner_margin(Margin::symmetric(28,22))).show(ctx,|ui|{
        let dirty=self.b!=self.original.0||self.r!=self.original.1;
        ui.horizontal(|ui|{
            ui.vertical(|ui|{
                ui.spacing_mut().item_spacing.y=4.;
                ui.label(RichText::new(PAGES[self.page]).strong().size(27.));
                small(ui,["Global routing and fallback order","Models and reasoning effort by task","Plan, inspect and run work in T3","Local estimates and provider reports","Results and account switches"][self.page]);
            });
            ui.with_layout(Layout::right_to_left(Align::Center),|ui|{
                if self.page<2||dirty{
                    if ui.add_enabled(dirty&&!self.busy,highlight("Save defaults")).clicked(){
                        match self.db.settings(&self.original,&self.b,&self.r){
                            Ok(())=>{self.original=(self.b.clone(),self.r.clone());self.view=V::Null;self.info("Defaults saved. Existing missions retain their policy.");self.refresh(false);}
                            Err(e)=>self.error(e)
                        }
                    }
                    if ui.button(if dirty{"Discard edits"}else{"Reload"}).clicked(){(self.b,self.r)=self.original.clone();self.refresh(false);self.info("Settings reloaded");}
                }
            });
        });ui.add_space(14.);
        ScrollArea::both().auto_shrink([false,false]).id_salt(self.page).show(ui,|ui|{
            ui.set_width(ui.available_width().max(727.)-8.);
            match self.page{0=>self.accounts(ui),1=>self.profiles(ui),2=>self.mission(ui),3=>self.usage(ui),_=>self.history(ui)}
        });
    });
        self.dialogs(ctx);
        if let Some(dir) = &self.capture {
            self.frame += 1;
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
                    dir.join(format!("{}.png", PAGES[self.page])),
                    &bytes,
                    img.width() as u32,
                    img.height() as u32,
                    image::ColorType::Rgba8,
                );
                self.frame = 0;
                if self.page == 4 {
                    ctx.send_viewport_cmd(ViewportCommand::Close)
                } else {
                    self.page += 1
                }
            }
        }
    }
}
fn launch() -> Result<()> {
    let mut args = std::env::args().skip(1);
    let mut root = None;
    let mut key = String::new();
    while let Some(k) = args.next() {
        match k.as_str() {
            "--root" => root = args.next(),
            "--workspace" => key = args.next().unwrap_or_default(),
            _ => anyhow::bail!("Unknown option {k}"),
        }
    }
    let db = Store::new(&store::root(root.as_deref())?, &key)?;
    let opts = eframe::NativeOptions {
        viewport: ViewportBuilder::default()
            .with_inner_size([1130., 820.])
            .with_min_inner_size([900., 590.]),
        persist_window: false,
        ..Default::default()
    };
    eframe::run_native(
        "T3 Model Router",
        opts,
        Box::new(move |cc| Ok(Box::new(App::new(&cc.egui_ctx, db)?))),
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
