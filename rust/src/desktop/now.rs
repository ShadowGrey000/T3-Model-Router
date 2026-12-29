use super::*;
use crate::{
    activity_sync::{Command, DashboardSnapshot, Monitor, PlannedRoute, Update},
    dashboard_cards::{self as cards, Action, Detail, Presentation},
    dashboard_filters as filters,
    dashboard_state::{self as state, AccountLabels, Entry, Summary},
};
use chrono::Utc;
use router::{
    activity::{DashboardPreferences, DashboardSource, DashboardView, RequestId},
    live::ChatOpenTarget,
};

pub(super) fn first_line(text: &str) -> &str {
    text.lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or_default()
}

pub(super) fn preview(text: &str, chars: usize) -> String {
    let mut characters = text
        .split_whitespace()
        .flat_map(|word| word.chars().chain(std::iter::once(' ')));
    let mut snippet: String = characters.by_ref().take(chars).collect();
    snippet.truncate(snippet.trim_end().len());
    if characters.any(|ch| ch != ' ') {
        snippet.push('…');
    }
    snippet
}

struct Notice {
    message: String,
    tone: Color32,
    thread_id: Option<String>,
    expires: Instant,
}

pub struct Now {
    pub on: bool,
    monitor: Monitor,
    snapshot: DashboardSnapshot,
    prefs: DashboardPreferences,
    last_saved: Option<DashboardPreferences>,
    before_focus: DashboardView,
    details: BTreeMap<RequestId, Detail>,
    heights: BTreeMap<RequestId, f32>,
    row_heights: BTreeMap<RequestId, f32>,
    plans: BTreeMap<RequestId, (u64, Vec<PlannedRoute>)>,
    latest_collapsed: Option<RequestId>,
    frozen: BTreeMap<RequestId, usize>,
    layout_width: f32,
    configured_project: Option<String>,
    opening: Option<RequestId>,
    notice: Option<Notice>,
    show_filters: bool,
    loaded: bool,
}

impl Now {
    pub fn new(db: Store, ctx: &eg::Context) -> Self {
        Self {
            on: false,
            monitor: Monitor::start(db, ctx.clone()),
            snapshot: DashboardSnapshot::default(),
            prefs: DashboardPreferences::default(),
            last_saved: None,
            before_focus: DashboardView::All,
            details: BTreeMap::new(),
            heights: BTreeMap::new(),
            row_heights: BTreeMap::new(),
            plans: BTreeMap::new(),
            latest_collapsed: None,
            frozen: BTreeMap::new(),
            layout_width: 0.,
            configured_project: None,
            opening: None,
            notice: None,
            show_filters: false,
            loaded: false,
        }
    }

    /// Whether the first snapshot has arrived, so a screenshot shows real content.
    pub fn ready(&self) -> bool {
        !self.on || self.loaded
    }

    pub fn shutdown(&self) {
        self.monitor.shutdown();
    }

    fn notice(&mut self, message: impl Into<String>, tone: Color32, thread_id: Option<String>) {
        self.notice = Some(Notice {
            message: message.into(),
            tone,
            thread_id,
            expires: Instant::now() + Duration::from_secs(8),
        });
    }

    pub fn apply_updates(&mut self, ctx: &eg::Context, bindings: &V) {
        let project = bindings["ProjectId"]
            .as_str()
            .filter(|value| !value.is_empty())
            .map(str::to_owned);
        if project != self.configured_project {
            let _ = self
                .monitor
                .commands
                .send(Command::Configure(project.clone()));
            self.configured_project = project;
        }
        let keep_history = store::keeps_history(bindings);
        while let Ok(update) = self.monitor.updates.try_recv() {
            match update {
                Update::Preferences(prefs) => {
                    self.last_saved = Some((*prefs).clone());
                    self.prefs = *prefs;
                    // A clicked counter is a quick look, not a lasting choice.
                    self.prefs.filters.metric = None;
                    if !keep_history {
                        self.prefs.filters.search.clear();
                    }
                }
                Update::Problem(message) => self.notice(message, look().gold, None),
                Update::Plan(id, revision, routes) => {
                    if let Some((pending, cache)) = self.plans.get_mut(&id)
                        && *pending == revision
                    {
                        *cache = routes;
                    }
                }
                Update::Chat(result) => {
                    self.opening = None;
                    match result {
                        Ok(ChatOpenTarget::ThreadLink(link)) => {
                            ctx.open_url(eg::OpenUrl::new_tab(link));
                            self.notice(
                                "Sent the verified T3 Code chat link to your browser.",
                                look().accent,
                                None,
                            );
                        }
                        Ok(ChatOpenTarget::ProjectFallback {
                            workspace,
                            thread_id,
                        }) => {
                            let project = state::project_name(&workspace, None);
                            self.notice(format!("Chat link unavailable. Open {project} in T3 Code and look for the chat ID."),
                                look().gold, Some(thread_id));
                        }
                        Err(err) => {
                            self.notice(format!("Could not open T3 Code chat: {err}"), look().gold, None)
                        }
                    }
                }
            }
        }
        if let Some(snapshot) = self.monitor.take_snapshot() {
            self.replace_snapshot(snapshot);
        }
        if self
            .notice
            .as_ref()
            .is_some_and(|notice| notice.thread_id.is_none() && notice.expires <= Instant::now())
        {
            self.notice = None;
        }
        if !keep_history
            && self
                .last_saved
                .as_ref()
                .is_some_and(|saved| !saved.filters.search.is_empty())
        {
            self.save_preferences(false);
        }
    }

    fn replace_snapshot(&mut self, snapshot: DashboardSnapshot) {
        let ids: BTreeSet<_> = snapshot.records().map(|record| &record.request_id).collect();
        self.details.retain(|id, _| ids.contains(id));
        self.heights.retain(|id, _| ids.contains(id));
        self.row_heights.retain(|id, _| ids.contains(id));
        self.plans.retain(|id, _| ids.contains(id));
        self.snapshot = snapshot;
        self.loaded = true;
    }

    fn save_preferences(&mut self, keep_history: bool) {
        let mut saved = self.prefs.clone();
        saved.filters.metric = None;
        if !keep_history {
            saved.filters.search.clear();
        }
        if self.last_saved.as_ref().is_some_and(|old| saved != *old)
            && self
                .monitor
                .commands
                .send(Command::Save(Box::new(saved.clone())))
                .is_ok()
        {
            self.last_saved = Some(saved);
        }
    }

    fn select_view(&mut self, view: DashboardView, prior: DashboardView) {
        if view == DashboardView::Focus {
            self.before_focus = prior;
            self.prefs.focus = None;
        } else if view == DashboardView::Chat && self.prefs.chat_view.is_none() {
            self.prefs.filters.source = DashboardSource::Both;
        } else if view == DashboardView::Latest
            && self.prefs.filters.source == DashboardSource::Live
        {
            self.prefs.filters.source = DashboardSource::Both;
        }
        self.prefs.view = view;
    }

    fn act(&mut self, ctx: &eg::Context, id: &RequestId, action: Action) {
        let record = self
            .snapshot
            .records()
            .find(|record| &record.request_id == id);
        match action {
            Action::Expand => {
                if self.prefs.view == DashboardView::Latest {
                    self.latest_collapsed =
                        (self.latest_collapsed.as_ref() != Some(id)).then_some(id.clone());
                } else if self.prefs.expanded.contains(id) {
                    self.prefs.expanded.retain(|item| item != id);
                } else {
                    self.prefs.expanded.push(id.clone());
                }
                self.heights.remove(id);
            }
            Action::Pin => {
                if self.prefs.pinned.contains(id) {
                    self.prefs.pinned.retain(|item| item != id);
                } else {
                    self.prefs.pinned.push(id.clone());
                }
            }
            Action::Show(detail) => {
                self.details.insert(id.clone(), detail);
                self.latest_collapsed = None;
                if !self.prefs.expanded.contains(id) && self.prefs.view != DashboardView::Focus {
                    self.prefs.expanded.push(id.clone());
                }
            }
            Action::Focus => {
                self.select_view(DashboardView::Focus, self.prefs.view);
                self.prefs.focus = Some(id.clone());
            }
            Action::Copy => {
                if let Some(prompt) = record.and_then(|record| record.prompt.as_ref()) {
                    ctx.copy_text(prompt.clone());
                    self.notice("Original prompt copied.", look().accent, None);
                }
            }
            Action::Open => {
                if let Some(record) = record
                    && self
                        .monitor
                        .commands
                        .send(Command::Open(record.scope.clone()))
                        .is_ok()
                {
                    self.opening = Some(id.clone());
                }
            }
        }
    }

    fn render(&mut self, ui: &mut Ui, bindings: &V) {
        let now = Utc::now();
        let prior_view = self.prefs.view;
        let prior_sort = self.prefs.sort;
        let prior_density = self.prefs.compact;
        let mut view = prior_view;

        ui.horizontal_wrapped(|ui| {
            filters::pick(ui, "View", &mut view, filters::VIEWS);
            ui.selectable_value(&mut self.prefs.compact, true, "Compact");
            ui.selectable_value(&mut self.prefs.compact, false, "Detailed");
            ui.toggle_value(&mut self.prefs.freeze_order, "Freeze order")
                .on_hover_text("Keep existing cards in place while activity updates. New requests are appended.");
        });
        if view != prior_view {
            self.select_view(view, prior_view);
        }
        let entries = state::entries(
            &self.snapshot.current,
            &self.snapshot.history,
            now,
            &self.plans,
        );
        let accounts = AccountLabels::new(bindings);
        let summary = Summary::collect(&entries);
        ui.add_space(5.);
        let prior_metric = self.prefs.filters.metric;
        filters::metric_bar(ui, &mut self.prefs.filters, &summary);
        if self.prefs.filters.metric.is_some() && self.prefs.filters.metric != prior_metric {
            self.prefs.view = DashboardView::All;
        }
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            if filters::source(ui, &mut self.prefs.filters.source) {
                self.prefs.filters.metric = None;
            }
            ui.add(
                input(&mut self.prefs.filters.search, "Search activity")
                    .desired_width(175.)
                    .char_limit(512),
            );
            filters::sort(ui, &mut self.prefs.sort);
            ui.toggle_value(&mut self.show_filters, "Filters");
            if ui.button("Reset filters").clicked() {
                filters::reset(&mut self.prefs);
            }
        });
        if self.prefs.view == DashboardView::Chat {
            if self.prefs.chat_view.is_none() && prior_view != DashboardView::Chat {
                self.prefs.chat_view = entries
                    .iter()
                    .filter(|entry| entry.chat_key.is_some())
                    .max_by_key(|entry| entry.last_activity)
                    .and_then(|entry| entry.chat_key.clone());
            }
            filters::chat_picker(ui, &mut self.prefs.chat_view, &entries);
        }
        if self.show_filters {
            filters::panel(ui, &mut self.prefs, &entries, &accounts);
        }
        filters::active_bar(ui, &mut self.prefs, &entries, &accounts);

        if let Some(notice) = &self.notice {
            let mut close = false;
            ui.horizontal_wrapped(|ui| {
                ui.colored_label(notice.tone, &notice.message);
                if let Some(thread) = &notice.thread_id {
                    ui.label(thread);
                    if ui.button("Copy chat ID").clicked() {
                        ui.ctx().copy_text(thread.clone());
                    }
                }
                close = ui.button("Dismiss").clicked();
            });
            if close {
                self.notice = None;
            }
        }
        if let Some(issue) = self.snapshot.current.issues.first() {
            ui.colored_label(
                look().gold,
                format!(
                    "Activity storage issues · {}",
                    self.snapshot.current.issues.len()
                ),
            )
            .on_hover_text(format!("{}\n{}", issue.message, issue.path.display()));
        }
        ui.add_space(7.);

        if !self.prefs.freeze_order || self.prefs.sort != prior_sort {
            self.frozen.clear();
        }
        let query = self.prefs.filters.search.trim().to_lowercase();
        let mut ordered: Vec<_> = (0..entries.len()).collect();
        filters::order(
            &entries,
            &mut ordered,
            self.prefs.sort,
            &self.prefs.pinned,
            &self.frozen,
        );
        if self.prefs.freeze_order {
            let mut rank = self.frozen.values().max().map_or(0, |rank| rank + 1);
            let current: BTreeSet<_> = entries.iter().map(Entry::id).collect();
            self.frozen.retain(|id, _| current.contains(id));
            for &index in &ordered {
                self.frozen
                    .entry(entries[index].id().clone())
                    .or_insert_with(|| {
                        let old = rank;
                        rank += 1;
                        old
                    });
            }
        }
        ordered.retain(|&index| {
            filters::visible(&entries[index], &self.prefs, &query, now, &accounts)
        });
        if self.prefs.view == DashboardView::Latest {
            let latest = ordered.into_iter().max_by(|&a, &b| {
                entries[a]
                    .last_activity
                    .cmp(&entries[b].last_activity)
                    .then_with(|| entries[b].id().cmp(entries[a].id()))
            });
            ordered = latest.into_iter().collect();
        }
        let focus = self.prefs.view == DashboardView::Focus;
        if focus {
            if ui.button("← Back to dashboard").clicked() {
                self.prefs.view = self.before_focus;
                return;
            }
            let selected = if let Some(id) = &self.prefs.focus {
                entries.iter().position(|entry| entry.id() == id)
            } else {
                ordered.first().copied()
            };
            ordered = selected.into_iter().collect();
            if let Some(index) = selected {
                self.prefs.focus = Some(entries[index].id().clone());
            }
        }

        let mut requested_plans = Vec::new();
        let action = if ordered.is_empty() {
            small(
                ui,
                if entries.is_empty() {
                    "Router requests will appear here as they start."
                } else if focus {
                    "Select a request from the dashboard to open Focus mode."
                } else if self.prefs.view == DashboardView::Chat && self.prefs.chat_view.is_none() {
                    "Choose a conversation to see all of its requests together."
                } else {
                    "No requests match this view and its filters."
                },
            );
            None
        } else {
            let mut layout = CardLayout {
                entries: &entries,
                accounts: &accounts,
                prefs: &self.prefs,
                details: &self.details,
                opening: self.opening.as_ref(),
                latest_collapsed: self.latest_collapsed.as_ref(),
                requested_plans: &mut requested_plans,
            };
            let width = ui.available_width();
            if (self.layout_width - width).abs() > 2. || self.prefs.compact != prior_density {
                self.heights.clear();
                self.row_heights.clear();
                self.layout_width = width;
            }
            let scroll_key = (
                "real time cards",
                view_key(self.prefs.view),
                if focus {
                    self.prefs.focus.as_ref()
                } else {
                    None
                },
                if self.prefs.view == DashboardView::Chat {
                    self.prefs.chat_view.as_ref()
                } else {
                    None
                },
            );
            ScrollArea::vertical()
                .id_salt(scroll_key)
                .auto_shrink([false, false])
                .show_viewport(ui, |ui, viewport| {
                    let origin = ui.cursor().top();
                    let mut action = None;
                    let groups = group(&entries, ordered, self.prefs.view);
                    for (project, indexes) in groups {
                        if let Some(project) = project {
                            ui.label(RichText::new(project).strong().color(look().accent))
                                .on_hover_text(&entries[indexes[0]].record.scope.workspace);
                        }
                        if let Some(next) = layout.group(
                            ui,
                            &indexes,
                            viewport.translate(vec2(0., origin)),
                            &mut self.heights,
                            &mut self.row_heights,
                        ) {
                            action = Some(next);
                        }
                        ui.add_space(6.);
                    }
                    action
                })
                .inner
        };
        for (id, revision) in requested_plans {
            if self
                .plans
                .get(&id)
                .is_none_or(|(cached, _)| *cached != revision)
                && self
                    .monitor
                    .commands
                    .send(Command::Plan(id.clone(), revision))
                    .is_ok()
            {
                self.plans.insert(id, (revision, Vec::new()));
            }
        }
        if let Some((id, action)) = action {
            self.act(ui.ctx(), &id, action);
        }
    }
}

fn view_key(view: DashboardView) -> &'static str {
    match view {
        DashboardView::All => "all",
        DashboardView::Project => "project",
        DashboardView::Chat => "chat",
        DashboardView::Latest => "latest",
        DashboardView::Focus => "focus",
    }
}

fn group<'a>(
    entries: &'a [Entry<'_>],
    ordered: Vec<usize>,
    view: DashboardView,
) -> Vec<(Option<&'a str>, Vec<usize>)> {
    if view != DashboardView::Project {
        return vec![(None, ordered)];
    }
    let mut groups: Vec<(Option<&str>, Vec<usize>)> = Vec::new();
    let mut keys = BTreeMap::<&str, usize>::new();
    for index in ordered {
        let entry = &entries[index];
        let group = *keys.entry(&entry.project_key).or_insert_with(|| {
            groups.push((Some(&entry.project), Vec::new()));
            groups.len() - 1
        });
        groups[group].1.push(index);
    }
    groups
}

struct CardLayout<'a> {
    entries: &'a [Entry<'a>],
    accounts: &'a AccountLabels,
    prefs: &'a DashboardPreferences,
    details: &'a BTreeMap<RequestId, Detail>,
    opening: Option<&'a RequestId>,
    latest_collapsed: Option<&'a RequestId>,
    requested_plans: &'a mut Vec<(RequestId, u64)>,
}

impl CardLayout<'_> {
    fn expanded(&self, entry: &Entry<'_>) -> bool {
        match self.prefs.view {
            DashboardView::Focus => true,
            DashboardView::Latest => self.latest_collapsed != Some(entry.id()),
            _ => self.prefs.expanded.contains(entry.id()),
        }
    }

    fn show(&mut self, ui: &mut Ui, index: usize) -> Option<(RequestId, Action)> {
        let entry = &self.entries[index];
        let view = Presentation {
            compact: self.prefs.compact,
            expanded: self.expanded(entry),
            focus: self.prefs.view == DashboardView::Focus,
            pinned: self.prefs.pinned.contains(entry.id()),
            opening: self.opening == Some(entry.id()),
            detail: self.details.get(entry.id()).copied().unwrap_or_default(),
        };
        if view.expanded
            && entry.live()
            && entry.record.mission.is_object()
            && entry
                .record
                .tasks
                .iter()
                .any(|task| task.attempts.is_empty())
        {
            self.requested_plans
                .push((entry.id().clone(), entry.record.revision));
        }
        ui.push_id(entry.id(), |ui| {
            cards::show(ui, entry, self.accounts, &view, |ui| {
                map::execution(ui, entry, self.accounts, view.detail);
            })
        })
        .inner
        .map(|action| (entry.id().clone(), action))
    }

    fn group(
        &mut self,
        ui: &mut Ui,
        indexes: &[usize],
        viewport: Rect,
        heights: &mut BTreeMap<RequestId, f32>,
        row_heights: &mut BTreeMap<RequestId, f32>,
    ) -> Option<(RequestId, Action)> {
        let mut action = None;
        let width = ui.available_width();
        let columns = if width >= 1480. {
            3
        } else if width >= 900. {
            2
        } else {
            1
        };
        let mut row = 0;
        while row < indexes.len() {
            let index = indexes[row];
            let entry = &self.entries[index];
            let top = ui.cursor().top();
            let outside =
                |height| top > viewport.bottom() + 180. || top + height < viewport.top() - 180.;
            if self.expanded(entry) {
                let height = heights.get(entry.id()).copied().unwrap_or(650.);
                if outside(height) {
                    ui.allocate_space(vec2(width, height));
                } else {
                    let response = ui.vertical(|ui| self.show(ui, index));
                    heights.insert(entry.id().clone(), response.response.rect.height());
                    action = response.inner.or(action);
                }
                row += 1;
            } else {
                let row_len = indexes[row..]
                    .iter()
                    .take(columns)
                    .take_while(|&&index| !self.expanded(&self.entries[index]))
                    .count();
                let height = row_heights.get(entry.id()).copied().unwrap_or(210.);
                if outside(height) {
                    ui.allocate_space(vec2(width, height));
                } else {
                    let response = ui.horizontal_top(|ui| {
                        let gap = ui.spacing().item_spacing.x;
                        let column_width = (width - gap * (columns - 1) as f32) / columns as f32;
                        for &index in &indexes[row..row + row_len] {
                            let response = ui.allocate_ui_with_layout(
                                vec2(column_width, 0.),
                                Layout::top_down(Align::Min),
                                |ui| {
                                    ui.set_width(column_width);
                                    self.show(ui, index)
                                },
                            );
                            if let Some(next) = response.inner {
                                action = Some(next);
                            }
                        }
                    });
                    row_heights.insert(entry.id().clone(), response.response.rect.height());
                }
                row += row_len;
            }
            ui.add_space(6.);
        }
        action
    }
}

impl App {
    pub(super) fn now_badge(&mut self, ui: &mut Ui) {
        let now = Utc::now();
        if self
            .now
            .snapshot
            .current
            .live
            .iter()
            .any(|request| state::running(request.effective_status(now, state::STALE_AFTER)))
            && ui.selectable_label(false, "● Working now").clicked()
        {
            self.now.on = true;
        }
    }

    pub(super) fn real_time(&mut self, ui: &mut Ui) {
        if self.now.last_saved.is_none() {
            ui.spinner();
            return;
        }
        if !store::keeps_history(&self.original.0) {
            let mut turn_on = false;
            ui.horizontal_wrapped(|ui| {
                ui.colored_label(
                    look().gold,
                    "Save history is off. New requests disappear from here when they finish.",
                );
                turn_on = ui
                    .button("Turn on Save history")
                    .on_hover_text("Keep the prompts and results of new requests on this PC.")
                    .clicked();
            });
            ui.add_space(4.);
            if turn_on {
                self.save_one("KeepHistory", json!(true), "Save history is on");
            }
        }
        self.now.render(ui, &self.original.0);
        self.now
            .save_preferences(store::keeps_history(&self.original.0));
    }
}

#[cfg(test)]
#[path = "now_tests.rs"]
mod tests;
