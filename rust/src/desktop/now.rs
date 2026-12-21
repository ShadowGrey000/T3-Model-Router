//! The Real time view of the General page. It draws the request the router is
//! working on: the prompt, its tasks, and the account and model on each one.
use super::map::{Drawing, LANES, Node, Ports, WIRE, effort_name, note};
use super::*;
use router::activity;

/// How often the router's own record is read, and how often T3 is asked. The
/// Default view only needs T3 for its badge.
const READ: Duration = Duration::from_millis(600);
const POLL: Duration = Duration::from_secs(5);
const BADGE: Duration = Duration::from_secs(30);
/// Without a run in T3, a request this old has likely stopped.
const QUIET: i64 = 180;

pub struct Now {
    pub on: bool,
    /// The latest request of each project, the most recent first.
    requests: Vec<V>,
    /// The project the user picked. Follows the latest activity without one.
    pinned: Option<String>,
    /// The shown request and its saved plan.
    request: V,
    plan: V,
    /// The last read. Without one, the next frame reads again.
    pub read: Option<Instant>,
    /// Chats T3 runs in the shown project.
    watch: Option<live::Watch>,
    /// The project `watch` is about.
    watched: String,
    watched_run: V,
    problem: Option<String>,
    asking: bool,
    asked: Option<Instant>,
}

/// One task as the map shows it.
struct Task {
    number: usize,
    goal: String,
    kind: String,
    state: &'static str,
    color: Color32,
    running: bool,
    model: String,
    account: String,
    effort: String,
    reason: String,
}

fn seconds(since: &V) -> Option<i64> {
    let start = chrono::DateTime::parse_from_rfc3339(s(since)).ok()?;
    Some(chrono::Utc::now().signed_duration_since(start).num_seconds().max(0))
}

fn span(seconds: i64) -> String {
    match seconds {
        0..60 => format!("{seconds}s"),
        60..3600 => format!("{}m {:02}s", seconds / 60, seconds % 60),
        3600..86400 => format!("{}h {:02}m", seconds / 3600, seconds % 3600 / 60),
        _ => format!("{}d", seconds / 86400),
    }
}

/// The last folder of a project path.
fn folder(path: &str) -> &str {
    path.rsplit(['\\', '/']).find(|p| !p.is_empty()).unwrap_or("Default project")
}

/// The boxes of the map show one line of a longer text.
pub(super) fn first_line(text: &str) -> &str {
    text.lines().find(|l| !l.trim().is_empty()).unwrap_or_default().trim()
}

fn effort_of(options: &V) -> String {
    options.as_object().and_then(|o| o.values().next()).map_or(String::new(), |v| s(v).to_owned())
}

fn working(phase: &str) -> bool {
    !matches!(phase, "" | "done" | "stopped" | "approval")
}

impl Now {
    pub fn new() -> Self {
        Self {
            // Screenshots can start on this view.
            on: std::env::var_os("T3_ROUTER_CAPTURE_LIVE").is_some(),
            requests: vec![],
            pinned: None,
            request: V::Null,
            plan: V::Null,
            read: None,
            watch: None,
            watched: String::new(),
            watched_run: V::Null,
            problem: None,
            asking: false,
            asked: None,
        }
    }

    pub fn watched(&mut self, result: Result<live::Watch>) {
        self.asking = false;
        // A late reply must never show the previous model's text on a new task.
        if self.watched != s(&self.request["workspace"]) || self.watched_run != self.request["run"] {
            return;
        }
        self.asked = Some(Instant::now());
        match result {
            Ok(watch) => {
                self.watch = Some(watch);
                self.problem = None;
            }
            Err(e) => {
                self.watch = None;
                self.problem = Some(format!("{e:#}"));
            }
        }
    }

    /// Nothing in T3 runs for a request that was busy a while ago. Unknown until
    /// T3 answers the first time.
    fn quiet(&self) -> bool {
        working(s(&self.request["phase"]))
            && !(self.asking && self.asked.is_none())
            && seconds(&self.request["updated"]).is_none_or(|n| n > QUIET)
            && self.watch.as_ref().is_none_or(|w| w.running.is_empty())
    }

    /// Whether the shown request is being worked on.
    pub fn busy(&self) -> bool {
        working(s(&self.request["phase"])) && !self.quiet()
    }
}

impl App {
    /// Read the latest activity. The router writes it on every tool call.
    pub(super) fn follow(&mut self) {
        let every = if self.now.on { READ } else { Duration::from_secs(2) };
        if self.now.read.is_some_and(|at| at.elapsed() < every) {
            return;
        }
        self.now.read = Some(Instant::now());
        let found = activity::requests(&self.db.root);
        // A read during a write comes back empty. Keep the last state then.
        if !found.is_empty() || !activity::file(&self.db.root).exists() {
            self.now.requests = found;
        }
        let now = &self.now;
        let shown = now
            .pinned
            .as_ref()
            .and_then(|key| now.requests.iter().find(|r| r["workspace"] == key.as_str()))
            .or(now.requests.first())
            .cloned()
            .unwrap_or_default();
        if shown["workspace"] != self.now.request["workspace"] || shown["run"] != self.now.request["run"] {
            self.now.watch = None;
            self.now.asked = None;
            self.now.problem = None;
        }
        self.now.request = shown;
        if !self.now.on {
            // A long task sends no updates of its own, so the badge asks T3.
            if seconds(&self.now.request["updated"]).is_some_and(|n| n > QUIET) {
                self.ask_t3(BADGE);
            }
            return;
        }
        self.now.plan = self.saved_plan().unwrap_or_default();
        self.ask_t3(POLL);
    }

    /// The plan of the shown request. Until a new prompt has one, the saved
    /// plan is still that of the prompt before it.
    fn saved_plan(&self) -> Result<V> {
        if matches!(s(&self.now.request["phase"]), "" | "choosing" | "refused") {
            return Ok(V::Null);
        }
        let project = Store::new(&self.db.root, s(&self.now.request["workspace"]))?;
        let mut saved = project.mission()?;
        if saved.is_null() || store::prompt(&saved) != &self.now.request["prompt"] {
            return Ok(V::Null);
        }
        let (b, r) = &self.original;
        engine::call("router_show", &json!({"workspace":project.key}), &mut b.clone(), r, &mut saved)
    }

    fn ask_t3(&mut self, every: Duration) {
        let phase = s(&self.now.request["phase"]);
        let recent = working(phase) && seconds(&self.now.request["updated"]).is_some_and(|n| n < 6 * 3600);
        if !recent || self.now.asking || self.now.asked.is_some_and(|at| at.elapsed() < every) {
            return;
        }
        let key = s(&self.now.request["workspace"]);
        let project = if key.is_empty() { s(&self.original.0["ProjectId"]) } else { key }.to_owned();
        if project.is_empty() || project.starts_with('-') {
            return;
        }
        self.now.asking = true;
        self.now.watched = key.to_owned();
        self.now.watched_run = self.now.request["run"].clone();
        let (db, tx, target) = (self.db.clone(), self.tx.clone(), self.now.request["run"].clone());
        std::thread::spawn(move || {
            let _ = tx.send(Msg::Watch(live::watch(&db, &project, &target)));
        });
    }

    fn tasks_now(&self) -> Vec<Task> {
        let request = &self.now.request;
        let run = &request["run"];
        let live = request["phase"] == "running";
        rows(&self.now.plan["tasks"])
            .iter()
            .map(|t| {
                let running = live && run["step"] == t["step"];
                let (state, color) = if running {
                    ("Running", MINT)
                } else {
                    match s(&t["state"]) {
                        "Done" => ("Finished", MINT),
                        "Review" => ("Needs review", GOLD),
                        "Skipped" => ("Skipped", DIM),
                        _ => ("Waiting", DIM),
                    }
                };
                let (account, model, effort) = if running {
                    let target = &run["target"];
                    (s(&run["account"]), s(&target["model"]), effort_of(&target["options"]))
                } else if t["ranOn"].is_object() {
                    let on = &t["ranOn"];
                    (s(&on["account"]), s(&on["model"]), s(&on["effort"]).to_owned())
                } else {
                    let next = &t["primary"];
                    (s(&next["account"]), s(&next["model"]), effort_of(&next["delegateTarget"]["options"]))
                };
                Task {
                    number: t["step"].as_u64().unwrap_or(0) as usize,
                    goal: s(&t["goal"]).to_owned(),
                    kind: s(&t["kind"]).to_owned(),
                    state,
                    color,
                    running,
                    model: if model.is_empty() { "No account ready".into() } else { model_name(&self.names, model) },
                    account: if account.is_empty() { String::new() } else { self.label(account) },
                    effort: effort_name(&effort),
                    reason: s(&t["reason"]).trim_start_matches("AI / ").to_owned(),
                }
            })
            .collect()
    }

    /// The phase in a few words, a sentence about it, and its color.
    fn phase(&self, tasks: &[Task]) -> (&'static str, String, Color32) {
        let request = &self.now.request;
        let last = || rows(&request["events"]).last().map_or(String::new(), |e| s(&e["text"]).to_owned());
        if self.now.quiet() {
            let ago = seconds(&request["updated"]).map_or("a while".into(), span);
            let seen = if self.now.watch.is_some() { ", and T3 reports no running chat here" } else { "" };
            return ("Quiet", format!("No update for {ago}{seen}. The chat may have stopped."), GOLD);
        }
        match s(&request["phase"]) {
            "choosing" if request["improving"] == true => {
                ("Improving", "Your chat's AI is improving the prompt and choosing models.".into(), VIOLET)
            }
            "choosing" => ("Choosing", "Your chat's AI is choosing the tasks, accounts and models.".into(), VIOLET),
            "refused" => ("Choosing", "The last choice did not fit your settings. Chat AI is choosing again.".into(), GOLD),
            "planned" => ("Starting", "The plan is ready. The first task starts next.".into(), MINT),
            "approval" => ("Needs you", format!("{}. Answer in the chat.", last().trim_end_matches('.')), GOLD),
            "running" => {
                let text = tasks.iter().find(|t| t.running).map_or("A task is running.".into(), |t| {
                    format!("Task {} of {} is running on {}.", t.number, tasks.len(), t.model)
                });
                ("Working", text, MINT)
            }
            "between" => ("Working", "Passing the result on to the next task.".into(), MINT),
            "switching" => ("Switching", "The limit was reached. The task moves to the next account.".into(), GOLD),
            "done" => ("Finished", "Every task is finished.".into(), MINT),
            _ => ("Stopped", last(), RED),
        }
    }

    /// Short note beside the view switch while a request is being worked on.
    pub(super) fn now_badge(&mut self, ui: &mut Ui) {
        if self.now.busy() && pill(ui, "● Working now", MINT).interact(Sense::click()).on_hover_text("Show it in Real time").clicked() {
            self.now.on = true;
            self.now.read = None;
        }
    }

    pub(super) fn real_time(&mut self, ui: &mut Ui) {
        let busy = self.now.busy();
        ui.ctx().request_repaint_after(Duration::from_millis(if busy { 40 } else { 600 }));
        if self.now.request.is_null() {
            self.nothing_yet(ui);
            return;
        }
        let request = self.now.request.clone();
        let tasks = self.tasks_now();
        self.now_header(ui, &tasks);
        ui.add_space(12.);

        let phase = s(&request["phase"]).to_owned();
        let choosing = matches!(phase.as_str(), "choosing" | "refused");
        let mut map = Drawing::new(ui);
        let mut number = 0;
        let mut next = || {
            number += 1;
            number
        };

        // The prompt, as sent.
        let prompt = s(&request["prompt"]);
        let node = Node::new(MINT)
            .line("Your prompt", 12., DIM)
            .line(format!("“{}”", first_line(prompt)), 14., TEXT)
            .hover(prompt);
        map.step(ui, next(), "PROMPT", &[node], Some(Ports::Center), |ui| {
            ui.horizontal(|ui| {
                small(ui, format!("Received {}", local_time(s(&request["started"]), "%-I:%M:%S %p").unwrap_or_default()));
                small(ui, format!("in {}", folder(s(&request["workspace"]))));
            });
            words(ui, "live prompt", prompt);
        });

        // The improved prompt.
        let improved = s(&request["improved"]);
        if request["improving"] == true || !improved.is_empty() {
            let wait = improved.is_empty();
            let mut node = Node::new(VIOLET);
            node = if wait {
                node.line("Improving it…", 14., VIOLET).ai(true)
            } else {
                node.line("Improved prompt", 12., VIOLET).line(format!("“{}”", first_line(improved)), 14., TEXT).hover(improved)
            };
            node.live = wait && busy;
            map.wire = VIOLET;
            map.moving = vec![node.live];
            map.step(ui, next(), "IMPROVED BY AI", &[node], Some(Ports::Center), |ui| {
                if wait {
                    note(ui, "Chat AI is rewriting the prompt. Your own words stay saved with it.", DIM);
                } else {
                    words(ui, "live improved", improved);
                }
            });
        }

        // Choosing tasks and models.
        let mode = s(&request["mode"]);
        let by_ai = choosing || self.now.plan["aiRouting"] == true;
        let mut node = Node::new(if by_ai { VIOLET } else { MINT });
        node = if choosing {
            node.line("Chat AI is choosing…", 14., VIOLET).line("Tasks, accounts and models", 12., DIM).ai(true)
        } else {
            let count = if tasks.len() == 1 { "1 task".to_owned() } else { format!("{} tasks", tasks.len()) };
            node.line(count, 14., TEXT).line(if by_ai { "Chosen by chat AI" } else { "Chosen by your settings" }, 12., if by_ai { VIOLET } else { DIM })
        };
        node.live = choosing && busy;
        map.wire = if by_ai { VIOLET } else { WIRE };
        map.moving = vec![node.live];
        let refusals: Vec<&V> = rows(&request["events"]).iter().filter(|e| choosing && e["kind"] == "warn").collect();
        // Show the tasks around the current one when there are too many lanes.
        let at = tasks.iter().position(|t| t.running).or(tasks.iter().position(|t| t.state == "Waiting")).unwrap_or(0);
        let from = at.saturating_sub(1).min(tasks.len().saturating_sub(LANES));
        let shown = &tasks[from..(from + LANES).min(tasks.len())];
        map.step(ui, next(), "PLAN", &[node], Some(Ports::Center), |ui| {
            ui.horizontal(|ui| {
                if !mode.is_empty() {
                    pill(ui, &format!("{mode} mode"), DIM);
                }
                if choosing && let Some(n) = seconds(&request["started"]) {
                    small(ui, format!("{} so far", span(n)));
                }
            });
            if choosing {
                note(ui, "The AI in your chat reads the prompt and answers with a task list and a model for each task.", DIM);
            } else {
                note(ui, match mode {
                    "Prompt" => "The whole prompt goes to one model.",
                    "Mission" if self.now.plan["scripted"] == true => "The tasks follow your Mission script.",
                    "Mission" => "The tasks follow the workflow from the Mission tab.",
                    _ => "The prompt was split into the tasks below.",
                }, DIM);
            }
            for e in &refusals {
                note(ui, s(&e["text"]), GOLD);
            }
        });
        if choosing || tasks.is_empty() {
            self.timeline(ui, &request);
            return;
        }

        // The tasks, one lane each.
        let moving: Vec<bool> = shown.iter().map(|t| t.running && busy).collect();
        let nodes: Vec<Node> = shown
            .iter()
            .map(|t| {
                let mut node = Node::new(if t.running || t.state != "Waiting" { t.color } else { WIRE })
                    .line(t.kind.as_str(), 13., TEXT)
                    .line(t.state, 11.5, t.color)
                    .hover(t.goal.as_str());
                node.number = Some(t.number);
                node
            })
            .collect();
        map.moving.clone_from(&moving);
        map.step(ui, next(), "TASKS", &nodes, None, |ui| {
            for t in &tasks {
                ui.horizontal(|ui| {
                    small(ui, format!("{:02}", t.number));
                    pill(ui, t.state, t.color);
                    ui.add(Label::new(first_line(&t.goal)).truncate()).on_hover_text(&t.goal);
                });
            }
        });

        // Who takes each task.
        let nodes: Vec<Node> = shown
            .iter()
            .map(|t| {
                let mut node = Node::new(if t.running || t.state == "Finished" { t.color } else { VIOLET })
                    .line(t.model.as_str(), 13., TEXT)
                    .line(t.account.as_str(), 11.5, DIM)
                    .line(t.effort.as_str(), 11.5, DIM)
                    .hover(format!("{}\n{}\n{}", t.model, t.account, t.effort));
                node.live = t.running && busy;
                node
            })
            .collect();
        map.moving.clone_from(&moving);
        map.step(ui, next(), "WHO TAKES EACH TASK", &nodes, None, |ui| {
            for t in &tasks {
                ui.horizontal(|ui| {
                    small(ui, format!("{:02}", t.number));
                    ui.add(Label::new(RichText::new(&t.model).strong().color(if t.running { MINT } else { TEXT })));
                    let detail = [t.account.as_str(), t.effort.as_str()].into_iter().filter(|v| !v.is_empty()).collect::<Vec<_>>().join(" · ");
                    ui.add(Label::new(RichText::new(detail).color(DIM).size(12.5)).truncate());
                });
                if !t.reason.is_empty() {
                    ui.add_space(-8.);
                    ui.indent(("reason", t.number), |ui| {
                        ui.visuals_mut().widgets.noninteractive.bg_stroke = Stroke::NONE;
                        ui.add(Label::new(RichText::new(&t.reason).color(DIM).size(12.)).truncate()).on_hover_text(&t.reason);
                    });
                }
            }
        });

        // The run itself.
        let current = tasks.iter().find(|t| t.running);
        let finished = tasks.iter().filter(|t| matches!(t.state, "Finished" | "Skipped")).count();
        let (label, text, color) = self.phase(&tasks);
        let mut node = match current {
            Some(t) => Node::new(MINT)
                .line(format!("Task {} is running", t.number), 14., TEXT)
                .line(format!("{} · {}", t.model, seconds(&request["run"]["since"]).map_or(String::new(), span)), 12., MINT),
            None if phase == "done" => Node::new(MINT).line("All tasks finished", 14., TEXT).line("The answer is in your chat", 12., DIM),
            None => Node::new(color).line(label, 14., color).line(format!("{finished} of {} tasks finished", tasks.len()), 12., DIM),
        };
        node.live = busy;
        if phase == "done" {
            map.wire = MINT;
        }
        map.moving = moving;
        let worker = self.now.watch.as_ref().filter(|_| self.now.watched == s(&request["workspace"])).map(|w| w.worker.clone()).unwrap_or_default();
        map.step(ui, next(), if phase == "done" { "RESULT" } else { "RUNNING NOW" }, &[node], Some(Ports::Lanes(shown.len())), |ui| {
            ui.add(ProgressBar::new(finished as f32 / tasks.len() as f32).fill(MINT.gamma_multiply(0.55)).desired_height(8.));
            note(ui, format!("{finished} of {} tasks finished. {text}", tasks.len()), DIM);
            if let Some(t) = current {
                ui.add(Label::new(&t.goal).wrap());
            }
            let said = rows(&worker["messages"]).iter().rev().find(|m| m["role"] == "assistant").map_or("", |m| s(&m["text"]));
            if !said.trim().is_empty() {
                small(ui, "Latest message from the model");
                words(ui, "live answer", said);
            }
        });
        self.timeline(ui, &request);
    }

    /// Phase, time and project of the shown request.
    fn now_header(&mut self, ui: &mut Ui, tasks: &[Task]) {
        let (label, text, color) = self.phase(tasks);
        let request = self.now.request.clone();
        card().stroke(Stroke::new(1_f32, color.gamma_multiply(0.5))).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                pill(ui, label, color);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let key = s(&request["workspace"]);
                    if self.now.requests.len() > 1 {
                        let mut pick = None;
                        combo("live project").width(170.).selected_text(folder(key)).show_ui(ui, |ui| {
                            if ui.selectable_label(self.now.pinned.is_none(), "Latest activity").clicked() {
                                pick = Some(None);
                            }
                            for other in &self.now.requests {
                                let key = s(&other["workspace"]);
                                let on = self.now.pinned.as_deref() == Some(key);
                                if ui.selectable_label(on, folder(key)).on_hover_text(project(other)).clicked() {
                                    pick = Some(Some(key.to_owned()));
                                }
                            }
                        });
                        if let Some(pick) = pick {
                            self.now.pinned = pick;
                            self.now.read = None;
                        }
                    } else {
                        small(ui, folder(key));
                    }
                    let end = if self.now.busy() { None } else { seconds(&request["updated"]) };
                    if let Some(total) = seconds(&request["started"]) {
                        let shown = match end {
                            Some(ago) => format!("Took {}, ended {} ago", span((total - ago).max(0)), span(ago)),
                            None => span(total),
                        };
                        if end.is_none() || matches!(label, "Finished" | "Stopped") {
                            small(ui, shown);
                        }
                    }
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        ui.add(Label::new(&text).truncate()).on_hover_text(&text);
                    });
                });
            });
            if let Some(problem) = self.now.problem.as_ref().filter(|_| working(s(&request["phase"]))) {
                small(ui, format!("T3 did not answer, so only the router's own steps show. {problem}"));
            }
        });
    }

    fn nothing_yet(&mut self, ui: &mut Ui) {
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.set_min_height(220.);
            ui.vertical_centered(|ui| {
                ui.add_space(54.);
                ui.label(RichText::new("Waiting for your next prompt").size(19.).strong());
                ui.add_space(4.);
                ui.label(RichText::new("Send a prompt in T3 Code. Its tasks and the model on each one show up here as they happen.").color(DIM));
                if self.original.0["AutoRoute"] != true {
                    ui.add_space(12.);
                    ui.colored_label(GOLD, "Automatic routing is off, so the router does not see new prompts.");
                    if ui.button("Open the setting").clicked() {
                        self.now.on = false;
                    }
                }
            });
        });
    }

    /// Everything that happened to the shown request, the latest first.
    fn timeline(&self, ui: &mut Ui, request: &V) {
        section(ui, "What happened");
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            for e in rows(&request["events"]).iter().rev() {
                let color = match s(&e["kind"]) {
                    "ai" => VIOLET,
                    "warn" => GOLD,
                    "error" => RED,
                    "prompt" => DIM,
                    _ => MINT,
                };
                ui.horizontal(|ui| {
                    ui.scope(|ui| {
                        ui.set_min_width(84.);
                        small(ui, local_time(s(&e["at"]), "%-I:%M:%S %p").unwrap_or_default());
                    });
                    let (dot, _) = ui.allocate_exact_size(vec2(10., 18.), Sense::hover());
                    ui.painter().circle_filled(dot.center(), 3.5, color);
                    let mut detail = vec![];
                    if !s(&e["model"]).is_empty() {
                        detail.push(model_name(&self.names, s(&e["model"])));
                    }
                    if !s(&e["account"]).is_empty() {
                        detail.push(self.label(s(&e["account"])));
                    }
                    ui.label(s(&e["text"]));
                    ui.add(Label::new(RichText::new(detail.join(" · ")).color(DIM).size(12.5)).truncate());
                });
            }
        });
        let chats = self
            .now
            .watch
            .as_ref()
            .filter(|_| self.now.watched == s(&request["workspace"]) && self.now.busy())
            .map_or(&[][..], |w| &w.running);
        if chats.is_empty() {
            return;
        }
        section(ui, "Chats T3 is running in this project");
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            for chat in chats {
                ui.horizontal(|ui| {
                    ui.spinner();
                    let instance = &chat["providerInstanceId"];
                    let account = rows(&self.b["Accounts"])
                        .iter()
                        .find(|a| a["Instance"] == *instance)
                        .map_or(s(instance).to_owned(), |a| self.label(s(&a["Alias"])));
                    ui.strong(model_name(&self.names, s(&chat["model"])));
                    small(ui, account);
                    ui.add(Label::new(s(&chat["title"])).truncate());
                });
            }
        });
    }
}

/// Text that scrolls once it is long.
fn words(ui: &mut Ui, id: &str, text: &str) {
    ScrollArea::vertical().id_salt(id).max_height(130.).show(ui, |ui| {
        ui.add(Label::new(text).wrap().selectable(true));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_task_is_quiet_only_after_t3_answered() {
        let ago = (chrono::Utc::now() - chrono::TimeDelta::minutes(5)).to_rfc3339();
        let mut now = Now::new();
        now.request = json!({"workspace":"C:\\Orders","phase":"running","updated":ago});
        (now.asking, now.watched) = (true, "C:\\Orders".into());
        assert!(now.busy(), "unknown until T3 answers");
        now.watched(Ok(live::Watch { running: vec![json!({"status":"running"})], worker: V::Null }));
        assert!(now.busy());
        now.watched(Ok(live::Watch { running: vec![], worker: V::Null }));
        assert!(!now.busy());
        // An answer about the project shown before says nothing about this one.
        (now.asking, now.asked, now.watch) = (true, None, None);
        now.watched = "C:\\Other".into();
        now.watched(Ok(live::Watch { running: vec![], worker: V::Null }));
        assert!(now.watch.is_none() && now.asked.is_none() && !now.asking);
    }

    #[test]
    fn a_box_shows_one_line_of_a_longer_text() {
        assert_eq!(first_line("\n Find the cause.\r\n\r\n1. Fix it.\n"), "Find the cause.");
        assert_eq!(first_line(" "), "");
    }
}
