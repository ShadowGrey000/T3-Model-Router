//! The General page. It draws what happens to a prompt as a map, with the
//! settings of each step beside it. The map follows edits before they are saved.
//! The Real time view draws request-scoped execution with the same parts.
use super::now::first_line;
use super::{
    dashboard_cards::{self as cards, Detail},
    dashboard_state::{AccountLabels, Entry, running, status_name},
};
use super::*;
use router::activity::{ObservedStatus, TaskRecord};
use router::engine::{Flow, FlowTask};
use std::rc::Rc;

/// More tasks than this share the last lane.
pub(super) const LANES: usize = 4;
const SAMPLE: &str = "Find out why the app freezes, fix it, then update the README.";

type Key = (V, V, String, Vec<String>);
pub type Cache = Option<(Key, Rc<Result<Flow, String>>)>;

pub(super) struct Node {
    lines: Vec<(String, f32, Color32)>,
    border: Color32,
    /// Chat AI fills this in for each prompt.
    open: bool,
    /// Work goes on here right now.
    pub live: bool,
    pub number: Option<usize>,
    identity: Option<Id>,
    hover: String,
    /// The page, and task class, a click opens.
    link: Option<(usize, String)>,
}

impl Node {
    pub fn new(border: Color32) -> Self {
        Self { lines: vec![], border, open: false, live: false, number: None, identity: None, hover: String::new(), link: None }
    }
    pub fn line(mut self, text: impl Into<String>, size: f32, color: Color32) -> Self {
        self.lines.push((text.into(), size, color));
        self
    }
    pub fn hover(mut self, text: impl Into<String>) -> Self {
        self.hover = text.into();
        self
    }
    fn link(mut self, page: usize, class: &str) -> Self {
        self.link = Some((page, class.to_owned()));
        self
    }
    pub fn ai(mut self, ai: bool) -> Self {
        self.open = ai;
        if ai {
            self.border = look().violet;
        }
        self
    }
    fn height(&self) -> f32 {
        20. + self.lines.iter().map(|(_, size, _)| size + 6.).sum::<f32>()
    }
}

/// Where wires enter and leave a node that spans the whole map.
#[derive(Clone, Copy)]
pub(super) enum Ports {
    Center,
    Lanes(usize),
}

pub(super) struct Drawing {
    width: f32,
    pub dim: bool,
    /// Bottom ends of the previous step's nodes.
    ends: Vec<Pos2>,
    task_edges: Option<Vec<(Pos2, usize)>>,
    /// Color of the wires into the next step.
    pub wire: Color32,
    /// Wires into the next step that work moves along, by lane.
    pub moving: Vec<bool>,
    clicked: Option<(usize, String)>,
}

impl Drawing {
    pub fn new(ui: &Ui) -> Self {
        Self {
            width: (ui.available_width() * 0.46).clamp(330., 460.),
            dim: false,
            ends: vec![],
            task_edges: None,
            wire: look().wire,
            moving: vec![],
            clicked: None,
        }
    }

    fn execution(ui: &Ui) -> Self {
        Self { width: (ui.available_width() * 0.44).clamp(115., 460.), ..Self::new(ui) }
    }

    fn shade(&self, color: Color32) -> Color32 {
        if self.dim { color.gamma_multiply(0.38) } else { color }
    }

    fn node(&mut self, ui: &Ui, rect: Rect, node: &Node, id: Id) {
        let paint = ui.painter();
        let border = Stroke::new(1.2_f32, self.shade(node.border));
        paint.rect_filled(rect, round(9), self.shade(look().panel));
        paint.rect_filled(rect, round(9), self.shade(node.border).gamma_multiply(0.07));
        if node.open {
            let r = rect.shrink(0.6);
            let corners =
                [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom(), r.left_top()];
            paint.extend(Shape::dashed_line(&corners, border, 5., 3.5));
        } else {
            paint.rect_stroke(rect, round(9), border, StrokeKind::Inside);
        }
        if node.live {
            let beat = (ui.input(|i| i.time) * 2.6).sin() as f32 * 0.5 + 0.5;
            let glow = node.border.gamma_multiply(0.15 + 0.35 * beat);
            paint.rect_stroke(rect.expand(3.), round(12), Stroke::new(3_f32, glow), StrokeKind::Middle);
        }
        let mut y = rect.top() + 10.;
        for (i, (text, size, color)) in node.lines.iter().enumerate() {
            let mut left = rect.left() + 10.;
            if let Some(n) = node.number.filter(|_| i == 0) {
                let center = pos2(left + 8., y + size / 2. + 2.);
                square(paint, center, 8.5, self.shade(node.border).gamma_multiply(0.22));
                paint.text(
                    center,
                    Align2::CENTER_CENTER,
                    n,
                    FontId::proportional(11.),
                    self.shade(node.border),
                );
                left += 23.;
            }
            let mut job = text::LayoutJob::simple_singleline(
                text.clone(),
                FontId::proportional(*size),
                self.shade(*color),
            );
            job.wrap =
                text::TextWrapping::truncate_at_width((rect.right() - left - 8.).max(10.));
            paint.galley(pos2(left, y), ui.fonts(|f| f.layout_job(job)), *color);
            y += size + 6.;
        }
        let linked = node.link.is_some();
        let response = ui.interact(rect, id, if linked { Sense::click() } else { Sense::hover() });
        let summary = node.lines.iter().map(|l| l.0.as_str()).collect::<Vec<_>>().join(", ");
        response.widget_info(|| {
            WidgetInfo::labeled(
                if linked { WidgetType::Button } else { WidgetType::Label },
                true,
                &summary,
            )
        });
        if linked && (response.hovered() || response.has_focus()) {
            paint.rect_stroke(rect, round(9), Stroke::new(1.6_f32, look().accent), StrokeKind::Inside);
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        if response.clicked() {
            self.clicked.clone_from(&node.link);
        }
        if !node.hover.is_empty() {
            response.on_hover_text(&node.hover);
        }
    }

    fn connect(&self, ui: &Ui, to: &[Pos2]) {
        let paint = ui.painter();
        let color = self.shade(self.wire);
        let pairs: Vec<(Pos2, usize)> = if let Some(edges) = &self.task_edges {
            edges.clone()
        } else if self.ends.len() == to.len() {
            self.ends.iter().copied().enumerate().map(|(lane, from)| (from, lane)).collect()
        } else {
            self.ends.iter().flat_map(|from| (0..to.len()).map(|lane| (*from, lane))).collect()
        };
        for (from, lane) in pairs {
            let to = to[lane];
            let tip = to - vec2(0., 5.);
            let bend = ((tip.y - from.y) * 0.5).max(6.);
            let moving = self.moving.get(lane) == Some(&true);
            let color = if moving { look().accent } else { color };
            let wire = epaint::CubicBezierShape::from_points_stroke(
                [from, from + vec2(0., bend), tip - vec2(0., bend), tip],
                false,
                Color32::TRANSPARENT,
                Stroke::new(1.6_f32, color),
            );
            if moving {
                let time = ui.input(|i| i.time) as f32;
                for part in 0..2 {
                    let at = (time * 0.9 + part as f32 / 2.).fract();
                    square(paint, wire.sample(at), 3.2, look().accent);
                }
            }
            paint.add(wire);
            paint.add(Shape::convex_polygon(
                vec![to, to + vec2(-4., -7.), to + vec2(4., -7.)],
                color,
                Stroke::NONE,
            ));
        }
    }

    /// One step: its nodes on the left, its settings card on the right.
    pub fn step<R>(
        &mut self,
        ui: &mut Ui,
        number: usize,
        title: &str,
        nodes: &[Node],
        ports: Option<Ports>,
        settings: impl FnOnce(&mut Ui) -> R,
    ) -> R {
        const GAP: f32 = 30.;
        let left = ui.cursor().left();
        let tall = nodes.iter().map(Node::height).fold(0., f32::max);
        let width = ui.available_width() - self.width - GAP;
        let row = ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 0.;
            ui.add_space(self.width + GAP);
            card()
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.x = 9.;
                    ui.set_width(width - 30.);
                    ui.set_min_height(tall - 30.);
                    ui.vertical(|ui| {
                        ui.horizontal(|ui| {
                            let (dot, _) = ui.allocate_exact_size(vec2(20., 20.), Sense::hover());
                            square(
                                ui.painter(),
                                dot.center(),
                                10.,
                                look().accent.gamma_multiply(0.18),
                            );
                            ui.painter().text(
                                dot.center(),
                                Align2::CENTER_CENTER,
                                number,
                                FontId::proportional(12.),
                                look().accent,
                            );
                            small(ui, title);
                        });
                        settings(ui)
                    })
                    .inner
                })
                .inner
        });
        let middle = row.response.rect.center().y;
        let slot = self.width / nodes.len() as f32;
        let pad = if nodes.len() > 1 { 4. } else { 0. };
        let rects: Vec<Rect> = nodes
            .iter()
            .enumerate()
            .map(|(i, node)| {
                Rect::from_center_size(
                    pos2(left + slot * (i as f32 + 0.5), middle),
                    vec2(slot - pad * 2., node.height()),
                )
            })
            .collect();
        let xs: Vec<f32> = match ports {
            None => rects.iter().map(|r| r.center().x).collect(),
            Some(Ports::Center) => vec![left + self.width / 2.],
            Some(Ports::Lanes(n)) => {
                (0..n).map(|i| left + self.width * (i as f32 + 0.5) / n as f32).collect()
            }
        };
        let edge = |i: usize| rects[i.min(rects.len() - 1)];
        let tops: Vec<_> =
            xs.iter().enumerate().map(|(i, x)| pos2(*x, edge(i).top())).collect();
        self.connect(ui, &tops);
        ui.painter().extend(Shape::dashed_line(
            &[
                pos2(left + self.width + 3., middle),
                pos2(left + self.width + GAP - 3., middle),
            ],
            Stroke::new(1_f32, self.shade(look().wire).gamma_multiply(0.7)),
            3.,
            3.,
        ));
        for (i, node) in nodes.iter().enumerate() {
            let id = node.identity.unwrap_or_else(|| ui.make_persistent_id(("map", number, i)));
            self.node(ui, rects[i], node, id);
        }
        self.ends = xs.iter().enumerate().map(|(i, x)| pos2(*x, edge(i).bottom())).collect();
        self.wire = look().wire;
        self.task_edges = None;
        self.moving.clear();
        ui.add_space(10.);
        row.inner
    }
}

/// A setting with its switch on the right.
pub(super) fn execution(ui: &mut Ui, entry: &Entry<'_>, accounts: &AccountLabels, detail: Detail) {
    ui.push_id(("execution", entry.id(), detail), |ui| match detail {
        Detail::Map => execution_map(ui, entry, accounts),
        Detail::Tasks => task_details(ui, entry, accounts),
        Detail::History => event_history(ui, entry),
    });
}

fn words(ui: &mut Ui, id: &str, value: &str) {
    ScrollArea::vertical()
        .id_salt(id)
        .max_height(105.)
        .show(ui, |ui| {
            ui.add(Label::new(value).wrap().selectable(true));
        });
}

fn execution_map(ui: &mut Ui, entry: &Entry<'_>, accounts: &AccountLabels) {
    let request = entry.record;
    let mut draw = Drawing::execution(ui);
    let mut step = 0;
    let mut next = || {
        step += 1;
        step
    };
    let prompt = request
        .prompt
        .as_deref()
        .unwrap_or("Original prompt unavailable");
    let node = Node::new(look().accent).line(first_line(prompt), 14., look().text);
    draw.step(
        ui,
        next(),
        "Original prompt",
        &[node],
        Some(Ports::Center),
        |ui| {
            words(ui, "original prompt", prompt);
        },
    );
    if let Some(improved) = &request.improved_prompt {
        let node = Node::new(look().violet)
            .line(first_line(improved), 14., look().text)
            .ai(true);
        draw.wire = look().violet;
        draw.step(
            ui,
            next(),
            "Improved prompt",
            &[node],
            Some(Ports::Center),
            |ui| {
                words(ui, "improved prompt", improved);
            },
        );
    } else if entry.status == ObservedStatus::ImprovingPrompt {
        let mut node = Node::new(look().violet)
            .line("Improving prompt", 14., look().violet)
            .ai(true);
        node.live = true;
        draw.step(
            ui,
            next(),
            "Prompt improvement",
            &[node],
            Some(Ports::Center),
            |ui| {
                small(ui, "Waiting for the revised prompt.");
            },
        );
    }
    if !request.thinking_threads.is_empty()
        || request
            .events
            .iter()
            .any(|event| event.status == ObservedStatus::Thinking)
        || entry.status == ObservedStatus::Thinking
    {
        let mut node = Node::new(look().violet)
            .line("Initial thinking", 14., look().violet)
            .ai(true);
        node.live = entry.status == ObservedStatus::Thinking;
        draw.step(
            ui,
            next(),
            "Initial thinking",
            &[node],
            Some(Ports::Center),
            |ui| {
                if request.thinking_threads.is_empty() {
                    small(ui, "Thinking thread unavailable");
                }
                for worker in request.thinking_threads.iter().take(6) {
                    ui.add(Label::new(worker).truncate()).on_hover_text(worker);
                }
            },
        );
    }
    let mode = request
        .routing_mode
        .as_deref()
        .unwrap_or("Routing mode unknown");
    let mut node = Node::new(look().violet).line(mode, 14., look().text).line(
        format!("{} generated tasks", request.tasks.len()),
        12.,
        look().dim,
    );
    node.live = matches!(
        entry.status,
        ObservedStatus::Planning
            | ObservedStatus::SelectingAccount
            | ObservedStatus::SelectingModel
    );
    draw.step(
        ui,
        next(),
        "Routing decisions",
        &[node],
        Some(Ports::Center),
        |ui| {
            cards::status_badge(ui, entry.status, entry.live());
            if request.mission["Scripted"] == true {
                small(ui, "Sequential mission script");
            } else if request
                .tasks
                .iter()
                .any(|task| !task.dependencies.is_empty() || task.parent_task_id.is_some())
            {
                small(ui, "Tasks follow their recorded dependencies.");
            }
            if request.mission["AiRouting"] == true {
                small(ui, "AI routing");
            }
            if entry.running > 1 && entry.live() {
                small(ui, format!("{} tasks executing in parallel", entry.running));
            }
        },
    );

    let task_count = request.tasks.len();
    if task_count != 0 {
        let spread = if ui.available_width() >= 880. { 3 } else { 1 };
        let stages = task_stages(entry);
        let mut endpoints = BTreeMap::new();
        let mut count = 0;
        for stage in &stages {
            for lane_group in stage.chunks(spread) {
                if count >= 12 {
                    break;
                }
                let mut edges = Vec::new();
                for (lane, &index) in lane_group.iter().enumerate() {
                    let task = &request.tasks[index];
                    for dependency in task.dependencies.iter().chain(&task.parent_task_id) {
                        if let Some(end) = endpoints.get(dependency) {
                            edges.push((*end, lane));
                        }
                    }
                    if count == 0 && task.dependencies.is_empty() && task.parent_task_id.is_none() {
                        edges.push((draw.ends[0], lane));
                    }
                }
                draw.task_edges = Some(edges);
                let nodes: Vec<_> = lane_group
                    .iter()
                    .map(|&i| {
                        let task = &request.tasks[i];
                        let status = task_status(entry, task.status);
                        let route = entry.route(i);
                        let mut node = Node::new(cards::status_color(status))
                            .line(task_title(entry, i), 13., look().text)
                            .line(status_name(status), 12., cards::status_color(status));
                        if !route.model.is_empty() {
                            node = node.line(route.model, 12., look().dim);
                        }
                        node.number = Some(i + 1);
                        node.identity = Some(ui.make_persistent_id(("task node", &task.task_id)));
                        node.live = entry.live() && running(status);
                        node
                    })
                    .collect();
                draw.moving = nodes.iter().map(|node| node.live).collect();
                let title = if stage.len() > 1 {
                    "Independent lanes in this stage"
                } else {
                    "Task"
                };
                draw.step(ui, next(), title, &nodes, None, |ui| {
                    for &index in lane_group {
                        let task = &request.tasks[index];
                        ui.push_id(&task.task_id, |ui| {
                            let text = task
                                .description
                                .as_deref()
                                .unwrap_or("Description unavailable");
                            ui.add(Label::new(first_line(text)).truncate())
                                .on_hover_text(text);
                            let route = cards::route_text(entry.route(index), accounts);
                            if !route.is_empty() {
                                small(ui, route);
                            }
                            if let Some(estimate) = entry.estimate(index) {
                                small(ui, format!("Estimated {} tokens", grouped(estimate as i64)));
                            }
                            if task.attempts.len() > 1 {
                                small(ui, format!("{} recorded attempts", task.attempts.len()));
                            }
                            dependencies(ui, entry, task);
                        });
                    }
                });
                endpoints.extend(
                    lane_group
                        .iter()
                        .zip(&draw.ends)
                        .map(|(&index, &end)| (request.tasks[index].task_id.clone(), end)),
                );
                count += lane_group.len();
            }
            if count >= 12 {
                break;
            }
        }
        if count < task_count {
            small(
                ui,
                format!(
                    "Showing {count} of {task_count} map nodes. Full task details lists every task."
                ),
            );
        }
    }
    for fallback in request.fallbacks.iter().rev().take(3) {
        small(
            ui,
            format!(
                "{} → {}{}",
                task_reference(entry, &fallback.task_id),
                accounts.name(&fallback.next_account),
                if fallback.requires_confirmation {
                    " · Confirmation required"
                } else {
                    ""
                }
            ),
        );
    }
    let title = if entry.status.is_terminal() {
        "Final results"
    } else {
        "Execution progress"
    };
    let node =
        Node::new(cards::status_color(entry.status)).line(status_name(entry.status), 14., look().text);
    draw.step(ui, next(), title, &[node], Some(Ports::Center), |ui| {
        cards::progress(ui, entry);
        if let Some(task) = request
            .tasks
            .iter()
            .rev()
            .find(|task| task.result.is_some())
        {
            small(
                ui,
                if entry.status.is_terminal() {
                    "Latest recorded result"
                } else {
                    "Latest task result"
                },
            );
            words(
                ui,
                "latest result",
                task.result.as_deref().unwrap_or_default(),
            );
        } else if entry.status.is_terminal() {
            small(ui, "No result text recorded.");
        }
    });
}

// Only known dependency edges move a task to a later stage. Keep unresolved or
// cyclic records visible too, with their original dependency labels intact.
fn task_stages(entry: &Entry<'_>) -> Vec<Vec<usize>> {
    let mut pending: Vec<_> = (0..entry.record.tasks.len()).collect();
    let mut assigned = BTreeSet::new();
    let known: BTreeSet<_> = entry
        .record
        .tasks
        .iter()
        .map(|task| &task.task_id)
        .collect();
    let mut stages = Vec::new();
    while !pending.is_empty() {
        let (ready, waiting): (Vec<_>, Vec<_>) = pending.into_iter().partition(|&index| {
            let task = &entry.record.tasks[index];
            task.dependencies
                .iter()
                .chain(&task.parent_task_id)
                .all(|id| assigned.contains(id) || !known.contains(id))
        });
        if ready.is_empty() {
            stages.extend(waiting.into_iter().map(|index| vec![index]));
            break;
        }
        assigned.extend(
            ready
                .iter()
                .map(|&index| &entry.record.tasks[index].task_id),
        );
        stages.push(ready);
        if assigned.len() >= 12 {
            break;
        }
        pending = waiting;
    }
    stages
}

fn task_status(entry: &Entry<'_>, status: ObservedStatus) -> ObservedStatus {
    if !entry.history && entry.status == ObservedStatus::Stale && running(status) {
        ObservedStatus::Stale
    } else {
        status
    }
}

fn task_title(entry: &Entry<'_>, index: usize) -> String {
    entry.mission_task(index)["Kind"]
        .as_str()
        .filter(|kind| !kind.is_empty())
        .map_or_else(|| format!("Task {}", index + 1), str::to_owned)
}

fn task_reference(entry: &Entry<'_>, task: &router::activity::TaskId) -> String {
    entry
        .task_index(task)
        .map_or_else(|| task.to_string(), |index| format!("Task {}", index + 1))
}

fn dependencies(ui: &mut Ui, entry: &Entry<'_>, task: &TaskRecord) {
    if let Some(parent) = &task.parent_task_id {
        small(ui, format!("Parent · {}", task_reference(entry, parent)));
    }
    if !task.dependencies.is_empty() {
        let dependencies = task
            .dependencies
            .iter()
            .map(|id| task_reference(entry, id))
            .collect::<Vec<_>>();
        small(ui, format!("After {}", dependencies.join(", ")));
    }
}

fn task_details(ui: &mut Ui, entry: &Entry<'_>, accounts: &AccountLabels) {
    let tasks = &entry.record.tasks;
    if tasks.is_empty() {
        small(ui, "No tasks recorded.");
        return;
    }
    for (index, task) in tasks.iter().enumerate() {
        CollapsingHeader::new(format!(
            "{} · {} · {}",
            index + 1,
            task_title(entry, index),
            status_name(task_status(entry, task.status))
        ))
        .id_salt(&task.task_id)
        .show(ui, |ui| {
            if let Some(description) = &task.description {
                words(ui, "task description", description);
            }
            dependencies(ui, entry, task);
            let route = cards::route_text(entry.route(index), accounts);
            if !route.is_empty() {
                small(ui, route);
            }
            if let Some(estimate) = entry.estimate(index) {
                small(ui, format!("Estimated {} tokens", grouped(estimate as i64)));
            }
            if let Some(reason) = entry.mission_task(index)["Reason"]
                .as_str()
                .filter(|reason| !reason.is_empty())
            {
                small(ui, reason);
            }
            for (i, attempt) in task.attempts.iter().enumerate() {
                ui.push_id(&attempt.attempt_id, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        small(
                            ui,
                            format!(
                                "{} {} · {}",
                                if i == 0 { "Attempt" } else { "Retry" },
                                i + 1,
                                cards::timestamp(attempt.started_at)
                            ),
                        );
                        cards::status_badge(ui, task_status(entry, attempt.status), entry.live());
                        small(
                            ui,
                            cards::route_text(
                                super::dashboard_state::Route::from_attempt(attempt),
                                accounts,
                            ),
                        );
                    });
                    if let Some(usage) = attempt.usage {
                        small(ui, format!("{:?} {} tokens", usage.kind, grouped(usage.tokens as i64)));
                    }
                    if let Some(outcome) = &attempt.outcome {
                        small(ui, format!("Outcome · {outcome}"));
                    }
                    if let Some(action) = &attempt.result_action {
                        small(ui, format!("Action · {action}"));
                    }
                });
            }
            for fallback in entry
                .record
                .fallbacks
                .iter()
                .filter(|decision| decision.task_id == task.task_id)
            {
                small(
                    ui,
                    format!(
                        "Fallback · {} · {}{}",
                        accounts.name(&fallback.next_account),
                        cards::timestamp(fallback.observed_at),
                        if fallback.requires_confirmation {
                            " · Confirmation required"
                        } else {
                            ""
                        }
                    ),
                );
            }
            if let Some(result) = &task.result {
                small(ui, "Task result");
                words(ui, "task result", result);
            }
        });
    }
}

fn event_history(ui: &mut Ui, entry: &Entry<'_>) {
    let mut events: Vec<_> = entry.record.events.iter().collect();
    if events.is_empty() {
        small(ui, "No execution events recorded.");
        return;
    }
    events.sort_unstable_by(|a, b| b.at.cmp(&a.at).then_with(|| b.event_id.cmp(&a.event_id)));
    ScrollArea::vertical()
        .id_salt("event history")
        .max_height(320.)
        .auto_shrink([false, true])
        .show_rows(ui, 23., events.len(), |ui, range| {
            for index in range {
                let event = events[index];
                ui.push_id(&event.event_id, |ui| {
                    ui.horizontal(|ui| {
                        small(ui, cards::timestamp(event.at));
                        cards::status_badge(ui, event.status, false);
                        if let Some(task) = &event.task_id {
                            small(ui, task_reference(entry, task));
                        }
                        small(ui, format!("{:?}", event.source));
                    });
                });
            }
        });
}

pub(super) fn switch(ui: &mut Ui, title: &str, effect: &str, on: bool) -> bool {
    ui.horizontal(|ui| {
        let width = ui.available_width() - 52.;
        ui.vertical(|ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing.y = 2.;
            ui.label(bold(ui, title, 14.));
            note(ui, effect, look().dim);
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| toggle(ui, on, title))
            .inner
    })
    .inner
}

/// A setting with a group of choices beside its name.
fn choice<T: Copy + PartialEq>(
    ui: &mut Ui,
    title: &str,
    effect: &str,
    value: &mut T,
    options: &[(T, &str, &str)],
    enabled: bool,
) -> bool {
    let changed = ui
        .horizontal(|ui| {
            ui.label(bold(ui, title, 14.));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_enabled_ui(enabled, |ui| segmented(ui, value, options)).inner
            })
            .inner
        })
        .inner;
    note(ui, effect, look().dim);
    changed
}

/// An effort level as a label.
pub(super) fn effort_name(effort: &str) -> String {
    let mut letters = effort.chars();
    letters.next().map_or(String::new(), |c| c.to_uppercase().chain(letters).collect())
}

pub(super) fn note(ui: &mut Ui, text: impl Into<String>, color: Color32) {
    ui.add(Label::new(RichText::new(text).color(color).size(12.5)).wrap());
}

fn preset_menu<T: Copy + PartialEq + serde::Serialize>(
    ui: &mut Ui,
    title: &str,
    current: T,
    options: Vec<(T, &str, &str)>,
) -> Option<V> {
    let mut value = current;
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 3.;
        small(ui, title);
        let shown = options.iter().find(|o| o.0 == current).map_or("Default", |o| o.1);
        combo(title).width(130.).selected_text(shown).show_ui(ui, |ui| {
            for (option, label, hint) in &options {
                ui.selectable_value(&mut value, *option, *label).on_hover_text(*hint);
            }
        });
    });
    (value != current).then(|| json!(value))
}

impl App {
    /// The plan for the example prompt under the settings on screen.
    fn flow(&mut self) -> Rc<Result<Flow, String>> {
        let limited = if router::availability::rerouting(&self.b) {
            self.limited.clone()
        } else {
            vec![]
        };
        if let Some((key, flow)) = &self.map
            && key.0 == self.b
            && key.1 == self.r
            && key.2 == self.sample
            && key.3 == limited
        {
            return flow.clone();
        }
        let prompt = if self.sample.trim().is_empty() { SAMPLE } else { &self.sample };
        let flow = Rc::new(
            engine::flow(&self.b, &self.r, prompt, &limited).map_err(|e| format!("{e:#}")),
        );
        let key = (self.b.clone(), self.r.clone(), self.sample.clone(), limited);
        self.map = Some((key, flow.clone()));
        flow
    }

    /// Open the Custom table in Models, on a task class if one is given.
    fn open_custom(&mut self, class: &str) {
        self.page = MODELS;
        self.model_view = ModelView::Custom;
        if !class.is_empty() {
            self.selected_profile = class.to_owned();
        }
    }

    pub(super) fn general(&mut self, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            segmented(ui, &mut self.now.on, &[
                (false, "Default", "What happens to your next prompt, with the settings for every step."),
                (true, "Real time", "Follow router requests across chats and projects."),
            ]);
            if !self.now.on {
                self.now_badge(ui);
            }
            small(ui, if self.now.on {
                "Follows your prompts while the router works on them."
            } else {
                "What happens to your next prompt under these settings."
            });
        });
        ui.add_space(6.);
        if self.now.on {
            self.real_time(ui);
        } else {
            ScrollArea::both().id_salt("general settings map").auto_shrink([false, false]).show(ui, |ui| {
                ui.set_width(ui.available_width().max(727.) - 8.);
                self.settings_map(ui);
            });
        }
    }

    fn settings_map(&mut self, ui: &mut Ui) {
        let flow = self.flow();
        let names: BTreeMap<String, String> = rows(&self.b["Accounts"])
            .iter()
            .map(|a| (s(&a["Alias"]).to_owned(), self.label(s(&a["Alias"]))))
            .collect();
        let label = |alias: &str| names.get(alias).map_or(alias, String::as_str).to_owned();
        let on = self.b["AutoRoute"] == true;
        ui.horizontal_wrapped(|ui| {
            for (text, color) in [
                ("Chat AI decides", look().violet),
                ("Your settings decide", look().accent),
                ("Needs you, or hits a limit", look().gold),
            ] {
                let (dot, _) = ui.allocate_exact_size(vec2(10., 18.), Sense::hover());
                square(ui.painter(), dot.center(), 4., color);
                small(ui, text);
                ui.add_space(6.);
            }
        });
        ui.add_space(4.);
        let mut map = Drawing::new(ui);
        let plan = (*flow).as_ref().ok();
        let ai = plan.map(|f| f.ai).unwrap_or_default();
        let tasks: &[FlowTask] = plan.map(|f| f.tasks.as_slice()).unwrap_or_default();
        let shown = if tasks.len() > LANES { LANES - 1 } else { tasks.len() };
        let hidden = tasks.len() - shown;
        let lanes = (shown + usize::from(hidden > 0)).max(1);
        // One node per task, plus one for the tasks that do not fit.
        let per_task = |build: &dyn Fn(usize, &FlowTask) -> Node| -> Vec<Node> {
            let mut nodes: Vec<_> =
                tasks[..shown].iter().enumerate().map(|(i, t)| build(i, t)).collect();
            if hidden > 0 {
                let goals: Vec<_> = tasks[shown..].iter().map(|t| t.goal.as_str()).collect();
                nodes.push(
                    Node::new(look().wire)
                        .line(format!("+{hidden} more"), 13.5, look().dim)
                        .hover(goals.join("\n")),
                );
            }
            if nodes.is_empty() {
                nodes.push(Node::new(look().gold).line("No plan for this prompt", 13., look().gold));
            }
            nodes
        };

        // 1. The prompt.
        let prompt = match self.sample.trim() {
            "" => SAMPLE.to_owned(),
            text => text.to_owned(),
        };
        let mut node = Node::new(if on { look().accent } else { look().gold })
            .line("Your prompt", 12., look().dim)
            .line(format!("“{prompt}”"), 14., look().text)
            .hover(&prompt);
        if !on {
            node = node.line("Router is off. Your chat model answers directly.", 12.5, look().gold);
        }
        map.step(ui, 1, "YOU SEND A PROMPT", &[node], Some(Ports::Center), |ui| {
            let effect = if on {
                "T3 chats send new coding requests through the router, except chats where you turned it off."
            } else {
                "The router only runs in chats where you turned it on, or when you ask for it."
            };
            if switch(ui, "Automatic routing", effect, on) {
                self.b["AutoRoute"] = json!(!on);
            }
            ui.separator();
            small(ui, "Example prompt. Type your own to see its path.");
            ui.add(input(&mut self.sample, SAMPLE).desired_width(ui.available_width() - 4.));
        });
        map.dim = !on;

        // 2. The AI improves it.
        let improves = self.b["Enhance"]["On"] == true;
        let result = self.enhancer.result.as_ref().filter(|(from, ..)| *from == prompt);
        let node = match result {
            Some((_, text, _)) => {
                Node::new(look().violet).line("Improved", 12., look().violet).line(format!("“{}”", first_line(text)), 14., look().text).hover(text)
            }
            None if improves => {
                Node::new(look().violet).line("AI improves it", 14., look().violet).line("Before anything else sees it", 12., look().dim).ai(true)
            }
            None => Node::new(look().wire).line("Used as you typed it", 14., look().text).line("AI does not change it", 12., look().dim),
        };
        if improves {
            map.wire = look().violet;
        }
        map.step(ui, 2, "IMPROVE THE PROMPT", &[node], Some(Ports::Center), |ui| {
            self.improve_settings(ui, &prompt)
        });

        // 3. Tasks.
        let whole = self.b["RoutingMode"] == "Prompt";
        let nodes = per_task(&|i, t| {
            let mut node = Node::new(look().accent)
                .line(if whole { "Whole prompt" } else { &t.kind }, 13.5, look().text)
                .line(format!("{} class", t.class), 12., look().dim)
                .hover(format!("{}\n\nTask class: {}", t.goal, t.class))
                .ai(ai.tasks);
            node.number = Some(i + 1);
            node
        });
        if ai.tasks {
            map.wire = look().violet;
        }
        map.step(ui, 3, "SPLIT IT INTO TASKS", &nodes, None, |ui| self.split_settings(ui, plan));

        // 4. Accounts.
        let custom = self.b["AccountRouting"] == "Custom";
        let pickable: Vec<String> =
            plan.map(|f| f.pickable.iter().map(|a| label(a)).collect()).unwrap_or_default();
        let nodes = per_task(&|_, t| {
            if ai.account && !t.pinned {
                let mut node = Node::new(look().violet).line("AI picks from", 12., look().violet);
                let fits = if pickable.len() > 3 { 2 } else { pickable.len() };
                for name in &pickable[..fits] {
                    node = node.line(name, 13., look().text);
                }
                if pickable.len() > fits {
                    node = node.line(format!("+{} more", pickable.len() - fits), 12., look().dim);
                }
                return node
                    .ai(true)
                    .hover(format!("Chat AI picks one for each task:\n{}", pickable.join("\n")))
                    .link(ACCOUNTS, "");
            }
            let Some(first) = t.runs.first() else {
                return Node::new(look().gold)
                    .line("No account", 13.5, look().gold)
                    .line("Check limits", 12., look().dim)
                    .hover("No account can run this task. Check the order, models and limits.");
            };
            let why = if t.pinned {
                "Set in your script"
            } else if custom {
                "Top of your list"
            } else {
                "First in order"
            };
            Node::new(look().accent)
                .line(label(&first.account), 13.5, look().text)
                .line(why, 12., look().dim)
                .hover(format!("{}\n{why} for {}", label(&first.account), t.class))
                .link(if custom { MODELS } else { ACCOUNTS }, &t.class)
        });
        if ai.account {
            map.wire = look().violet;
        }
        map.step(ui, 4, "PICK AN ACCOUNT", &nodes, None, |ui| {
            self.account_settings(ui, &pickable)
        });

        // 5. Models.
        let fixed = self.b["ModelRouting"] == false;
        let preset = |key: &str| self.b[key].as_str().unwrap_or("Default").to_owned();
        let (model_preset, effort_preset) = (preset("ModelPreset"), preset("EffortPreset"));
        let nodes = per_task(&|_, t| {
            let first = t.runs.first();
            let ai_model = ai.model && !t.pinned;
            let ai_effort = ai.effort && !t.pinned;
            let ai_account = ai.account && !t.pinned;
            let mut node = Node::new(look().accent);
            node = if ai_model {
                node.line("AI picks model", 13., look().violet)
            } else if ai_account {
                // The model depends on which account the AI picks.
                let text = if fixed {
                    "Its one model".to_owned()
                } else {
                    format!("{model_preset} model")
                };
                node.line(text, 13.5, look().text)
            } else {
                node.line(first.map_or("No model".into(), |r| model_name(&self.names, &r.model)), 13.5, look().text)
            };
            node = if ai_effort {
                node.line("AI picks effort", 12., look().violet)
            } else if ai_account || ai_model {
                let text = if fixed {
                    "and effort".to_owned()
                } else {
                    format!("{effort_preset} effort")
                };
                node.line(text, 12., look().dim)
            } else {
                node.line(
                    first.map_or(String::new(), |r| format!("{} effort", effort_name(&r.effort))),
                    12.,
                    look().dim,
                )
            };
            let each: Vec<_> = t
                .runs
                .iter()
                .map(|r| format!("{}: {} · {}", label(&r.account), r.model, caption(&r.effort)))
                .collect();
            node.ai(ai_model || ai_effort)
                .hover(if ai_model || ai_effort {
                    format!("Chat AI picks for each task. It starts from:\n{}", each.join("\n"))
                } else {
                    format!("{} on each account:\n{}", t.class, each.join("\n"))
                })
                .link(MODELS, if fixed { "Build" } else { &t.class })
        });
        if ai.model || ai.effort {
            map.wire = look().violet;
        }
        map.step(ui, 5, "PICK A MODEL AND EFFORT", &nodes, None, |ui| self.model_settings(ui));

        // 6. Approval.
        let start = self.b["AutoExecute"] == "Automatic";
        let node = if start {
            Node::new(look().accent)
                .line("Starts right away", 13.5, look().text)
                .line("No approval needed", 12., look().dim)
        } else {
            Node::new(look().gold)
                .line("Waits for you", 13.5, look().gold)
                .line("You approve the plan in the chat", 12., look().dim)
        };
        map.step(ui, 6, "APPROVE THE PLAN", &[node], Some(Ports::Lanes(lanes)), |ui| {
            let effect = if start {
                "New plans start right away."
            } else {
                "You approve each new plan before it runs."
            };
            if switch(ui, "Run without asking", effect, start) {
                self.b["AutoExecute"] = json!(if start { "ConfirmFirst" } else { "Automatic" });
            }
        });

        // 7. Runs and limits.
        let ask = self.b["Fallback"] == "Ask";
        let nodes = per_task(&|i, t| {
            let next: Vec<_> = t.runs.iter().skip(1).map(|r| label(&r.account)).collect();
            let run = |border, limit: &str| {
                Node::new(border)
                    .line(format!("Runs task {}", i + 1), 13.5, look().text)
                    .line(limit, 12., look().dim)
            };
            if next.is_empty() {
                return run(look().red, "On a limit").line("it stops", 12.5, look().red).hover(if t.pinned {
                    "This step is set to one account."
                } else {
                    "No other account can take this task."
                });
            }
            let more = if next.len() > 1 { format!(" +{}", next.len() - 1) } else { String::new() };
            let order: Vec<_> = t.runs.iter().map(|r| label(&r.account)).collect();
            run(look().gold, if ask { "On a limit, asks" } else { "On a limit, uses" })
                .line(
                    if ai.account { "the next account".into() } else { format!("{}{more}", next[0]) },
                    12.5,
                    look().gold,
                )
                .hover(format!("Accounts, in order:\n{}", order.join("\n")))
        });
        map.step(ui, 7, "RUN THE TASKS, ONE AT A TIME", &nodes, None, |ui| {
            self.limit_settings(ui)
        });

        // 8. Results.
        let node = Node::new(look().accent)
            .line("Results in your chat", 14., look().text)
            .line("Each task passes its notes to the next", 12., look().dim);
        map.step(ui, 8, "GET THE RESULTS", &[node], Some(Ports::Center), |ui| {
            note(
                ui,
                "History lists every prompt with its tasks. Usage shows what each account has left.",
                look().dim,
            );
            note(ui, "Changes here apply from your next prompt, once you save them.", look().dim);
        });
        if let Err(e) = &*flow {
            ui.colored_label(look().gold, e);
        }
        match map.clicked {
            Some((MODELS, class)) => self.open_custom(&class),
            Some((page, _)) => self.page = page,
            None => {}
        }
    }

    fn split_settings(&mut self, ui: &mut Ui, plan: Option<&Flow>) {
        let mode = self.b["RoutingMode"].as_str().unwrap_or("Mission").to_owned();
        let mut selected = mode.as_str();
        let effect = match selected {
            "Prompt" if self.b["Enhance"]["On"] == true => "The improved prompt goes to one account and model.",
            "Prompt" => "Your original text goes to one account and model.",
            "Auto" => "Each separate action becomes its own task.",
            _ => "Tasks follow the script or workflow from the Mission tab.",
        };
        let options = [
            ("Prompt", "Prompt", "One task with the whole prompt."),
            ("Auto", "Auto", "One task per action you ask for."),
            ("Mission", "Mission", "The steps from the Mission tab."),
        ];
        if choice(ui, "How requests run", effect, &mut selected, &options, true) {
            self.b["RoutingMode"] = json!(selected);
        }
        if mode == "Prompt" {
            return;
        }
        ui.separator();
        if plan.is_some_and(|p| p.scripted) {
            ui.horizontal(|ui| {
                note(ui, "Your script sets the tasks.", look().dim);
                if ui.button("Edit script").clicked() {
                    self.page = MISSION;
                }
            });
            return;
        }
        let forced = {
            let mut other = self.b.clone();
            other["AiRouting"] = json!(false);
            engine::uses_ai(&other)
        };
        let mut ai = forced || self.b["AiRouting"] == true;
        let effect = if forced {
            if self.b["Enhance"]["On"] == true {
                "Chat AI splits it too, because it improves the prompt above."
            } else {
                "Chat AI splits it too, because it picks the account, model or effort below."
            }
        } else if ai {
            "Your T3 chat model reads the prompt and splits it."
        } else {
            "Keywords and risk terms split it, on this PC."
        };
        let options = [(true, "AI decides", ""), (false, "Local rules", "")];
        if choice(ui, "Who splits the prompt", effect, &mut ai, &options, !forced) {
            self.b["AiRouting"] = json!(ai);
        }
        if !ai {
            ui.separator();
            let on = self.b["AskAiWhenUnsure"] == true;
            let effect = if on {
                "When the local rules recognize nothing in a prompt, your T3 chat model splits it."
            } else {
                "A prompt the local rules do not recognize runs as one task."
            };
            if switch(ui, "Ask AI when unsure", effect, on) {
                self.b["AskAiWhenUnsure"] = json!(!on);
            }
        }
    }

    fn account_settings(&mut self, ui: &mut Ui, pickable: &[String]) {
        let routing = self.b["AccountRouting"].as_str().unwrap_or("Off").to_owned();
        let on = routing != "Off";
        let effect = if on {
            "Each task gets the account that suits it."
        } else {
            "Every task starts on the first free account from the Accounts tab."
        };
        if switch(ui, "Route between accounts", effect, on) {
            let last = s(&self.original.0["AccountRouting"]);
            self.b["AccountRouting"] = json!(match last {
                _ if on => "Off",
                "Custom" => "Custom",
                _ => "Ai",
            });
        }
        if on {
            let mut custom = routing == "Custom";
            ui.horizontal_wrapped(|ui| {
                if segmented(ui, &mut custom, &[
                    (false, "AI decides", "Your T3 chat model picks the account for each task."),
                    (true, "Adjustable", "You order the accounts for each kind of task."),
                ]) {
                    self.b["AccountRouting"] = json!(if custom { "Custom" } else { "Ai" });
                }
                if custom {
                    if ui.button("Edit order").on_hover_text("Open Models, Custom.").clicked() {
                        self.open_custom("");
                    }
                } else if ui.button("Priorities").on_hover_text("Open Accounts.").clicked() {
                    self.page = ACCOUNTS;
                }
            });
            if custom {
                note(
                    ui,
                    "Each kind of task follows your own list. The top account has the most priority.",
                    look().dim,
                );
            } else {
                note(
                    ui,
                    format!(
                        "AI picks between accounts with the same priority. Now: {}.",
                        pickable.join(", ")
                    ),
                    look().dim,
                );
            }
        }
        let skipped: Vec<_> = self
            .limited
            .iter()
            .filter(|a| rows(&self.b["AccountOrder"]).iter().any(|o| s(o) == a.as_str()))
            .map(|a| self.label(a))
            .collect();
        if !skipped.is_empty() && router::availability::rerouting(&self.b) {
            note(ui, format!("Out of quota, skipped for now: {}.", skipped.join(", ")), look().gold);
        }
    }

    fn model_settings(&mut self, ui: &mut Ui) {
        let on = self.b["ModelRouting"] != false;
        let effect = if on {
            "Each task gets a model and effort that suit it."
        } else {
            "Every task uses the one model set for its account."
        };
        if switch(ui, "Route between models", effect, on) {
            self.b["ModelRouting"] = json!(!on);
        }
        if !on {
            if ui.button("Choose each account's model").clicked() {
                self.open_custom("Build");
            }
            return;
        }
        let was = self.b["ModelPreset"] == "Auto" || self.b["EffortPreset"] == "Auto";
        let mut ai = was;
        ui.horizontal_wrapped(|ui| {
            if segmented(ui, &mut ai, &[
                (true, "AI decides", "Your T3 chat model picks the model and effort."),
                (false, "Adjustable", "You choose with presets, or set every model yourself."),
            ]) {
                for key in ["ModelPreset", "EffortPreset"] {
                    let saved = &self.original.0[key];
                    if ai {
                        self.b[key] = json!("Auto");
                    } else if self.b[key] == "Auto" {
                        self.b[key] = if saved.is_string() && *saved != "Auto" {
                            saved.clone()
                        } else {
                            json!("Custom")
                        };
                    }
                }
            }
            if was {
                if ui.button("Picker options").on_hover_text("Open the AI model picker in Models.").clicked() {
                    self.page = MODELS;
                }
            } else if ui.button("Edit models").on_hover_text("Open Models, Custom.").clicked() {
                self.open_custom("");
            }
        });
        ui.horizontal(|ui| {
            let model = serde_json::from_value(self.b["ModelPreset"].clone()).unwrap_or_default();
            if let Some(value) = preset_menu(
                ui,
                "Model preset",
                model,
                model_choices(model),
            ) {
                self.b["ModelPreset"] = value;
            }
            let effort = serde_json::from_value(self.b["EffortPreset"].clone()).unwrap_or_default();
            if let Some(value) = preset_menu(
                ui,
                "Effort preset",
                effort,
                effort_choices(),
            ) {
                self.b["EffortPreset"] = value;
            }
        });
    }

    fn limit_settings(&mut self, ui: &mut Ui) {
        let fallback = !matches!(s(&self.b["Fallback"]), "" | "Off");
        let effect = if fallback {
            "When an account hits its limit, its task can move to the next one."
        } else {
            "When an account hits its limit, the task stops."
        };
        if switch(ui, "Account switching", effect, fallback) {
            self.toggle_fallback();
        }
        ui.separator();
        self.switching_rows(ui, switch);
    }
}
