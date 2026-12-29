use crate::{BTreeMap, BTreeSet, Ui, combo};
use chrono::{DateTime, TimeDelta, Utc};
use router::activity::{
    DashboardFilters, DashboardMetric, DashboardPreferences, DashboardRequestState, DashboardSort,
    DashboardSource, DashboardTimeRange, DashboardView, ObservedStatus, RequestId,
};

use super::dashboard_state::{AccountLabels, Entry, STATUSES, Summary, status_index, status_name};

pub(super) const VIEWS: &[(DashboardView, &str)] = &[
    (DashboardView::All, "All activity"),
    (DashboardView::Project, "By project"),
    (DashboardView::Chat, "By chat"),
    (DashboardView::Latest, "Latest activity"),
    (DashboardView::Focus, "Focus mode"),
];

const SORTS: &[(DashboardSort, &str)] = &[
    (DashboardSort::Latest, "Latest activity"),
    (DashboardSort::Oldest, "Oldest activity"),
    (DashboardSort::Start, "Start time"),
    (DashboardSort::Elapsed, "Elapsed time"),
    (DashboardSort::Project, "Project name"),
    (DashboardSort::Chat, "Chat name"),
    (DashboardSort::Status, "Execution status"),
    (DashboardSort::Progress, "Progress"),
];

const SOURCES: &[(DashboardSource, &str)] = &[
    (DashboardSource::Live, "Live"),
    (DashboardSource::History, "History"),
    (DashboardSource::Both, "Both"),
];

const STATES: &[(DashboardRequestState, &str)] = &[
    (DashboardRequestState::All, "All"),
    (DashboardRequestState::Active, "Active"),
    (DashboardRequestState::Completed, "Completed"),
    (DashboardRequestState::Failed, "Failed"),
];

const TIMES: &[(DashboardTimeRange, &str)] = &[
    (DashboardTimeRange::Any, "Any time"),
    (DashboardTimeRange::Hour, "Last hour"),
    (DashboardTimeRange::Day, "Last 24 hours"),
    (DashboardTimeRange::Week, "Last 7 days"),
    (DashboardTimeRange::Month, "Last 30 days"),
];

pub(super) fn pick<T: Copy + PartialEq>(
    ui: &mut Ui,
    title: &str,
    value: &mut T,
    options: &[(T, &str)],
) {
    let text = options
        .iter()
        .find(|(option, _)| option == value)
        .map_or("", |(_, label)| *label);
    combo(title)
        .selected_text(format!("{title} · {text}"))
        .show_ui(ui, |ui| {
            for &(option, label) in options {
                ui.selectable_value(value, option, label);
            }
        });
}

type Options = BTreeMap<String, String>;

fn option(label: &str, value: &str, values: &mut Options) {
    if !value.is_empty() {
        values.insert(value.to_owned(), label.to_owned());
    }
}

fn select(ui: &mut Ui, title: &str, selected: &mut Option<String>, options: &Options) {
    let label = selected.as_ref().and_then(|key| options.get(key)).map_or(
        if selected.is_some() {
            "Unavailable"
        } else {
            "Any"
        },
        String::as_str,
    );
    combo(title)
        .selected_text(format!("{title} · {}", crate::now::preview(label, 30)))
        .height(280.)
        .show_ui(ui, |ui| {
            ui.selectable_value(selected, None, "Any");
            let mut list: Vec<_> = options.iter().collect();
            list.sort_unstable_by(|a, b| a.1.cmp(b.1).then_with(|| a.0.cmp(b.0)));
            for (key, name) in list {
                if ui
                    .selectable_label(selected.as_ref() == Some(key), name)
                    .clicked()
                {
                    *selected = Some(key.clone());
                }
            }
        });
}

pub(super) fn chat_picker(ui: &mut Ui, selected: &mut Option<String>, entries: &[Entry<'_>]) {
    let mut choices = Options::new();
    for entry in entries {
        if let Some(key) = &entry.chat_key {
            option(
                &format!("{} · {}", entry.project, entry.chat),
                key,
                &mut choices,
            );
        }
    }
    select(ui, "Conversation", selected, &choices);
}

pub(super) fn source(ui: &mut Ui, value: &mut DashboardSource) -> bool {
    let old = *value;
    for &(source, name) in SOURCES {
        ui.selectable_value(value, source, name);
    }
    old != *value
}

pub(super) fn sort(ui: &mut Ui, value: &mut DashboardSort) {
    pick(ui, "Sort", value, SORTS);
}

pub(super) fn panel(
    ui: &mut Ui,
    preferences: &mut DashboardPreferences,
    entries: &[Entry<'_>],
    accounts: &AccountLabels,
) {
    let mut projects = Options::new();
    let mut chats = Options::new();
    let mut aliases = Options::new();
    let mut providers = Options::new();
    let mut models = Options::new();
    let mut efforts = Options::new();
    let mut routing = Options::new();
    for entry in entries {
        let workspace = &entry.record.scope.workspace;
        let project_label = if workspace.is_empty() {
            &entry.project
        } else {
            workspace
        };
        option(project_label, &entry.project_key, &mut projects);
        if let Some(key) = &entry.chat_key {
            option(
                &format!("{} · {}", entry.project, entry.chat),
                key,
                &mut chats,
            );
        }
        for route in entry.routes() {
            let provider = accounts.provider(route);
            option(accounts.name(route.account), route.account, &mut aliases);
            option(provider, provider, &mut providers);
            option(route.model, route.model, &mut models);
            option(route.effort, route.effort, &mut efforts);
        }
        if let Some(mode) = &entry.record.routing_mode {
            option(mode, mode, &mut routing);
        }
    }
    let f = &mut preferences.filters;
    ui.horizontal_wrapped(|ui| {
        select(ui, "Project", &mut f.project, &projects);
        select(ui, "Chat", &mut f.chat, &chats);
        select(ui, "Account", &mut f.account, &aliases);
        select(ui, "Provider", &mut f.provider, &providers);
        select(ui, "Model", &mut f.model, &models);
        select(ui, "Reasoning effort", &mut f.effort, &efforts);
        select(ui, "Routing mode", &mut f.routing, &routing);
        let statuses = &mut preferences.statuses;
        let selected = match statuses.as_slice() {
            [] => "Any".into(),
            [status] => status_name(*status).into(),
            _ => format!("{} selected", statuses.len()),
        };
        combo("Execution status")
            .selected_text(format!("Execution status · {selected}"))
            .height(280.)
            .show_ui(ui, |ui| {
                if ui.button("Clear statuses").clicked() {
                    statuses.clear();
                }
                for &(status, label) in STATUSES {
                    let mut enabled = statuses.contains(&status);
                    if ui.checkbox(&mut enabled, label).changed() {
                        if enabled {
                            statuses.push(status);
                        } else {
                            statuses.retain(|v| *v != status);
                        }
                    }
                }
            });
        pick(ui, "Request state", &mut f.request_state, STATES);
        pick(ui, "Time range", &mut f.time_range, TIMES);
    });
}

fn label<T: Copy + PartialEq>(value: T, options: &[(T, &'static str)]) -> &'static str {
    options
        .iter()
        .find(|(option, _)| *option == value)
        .map_or("", |(_, label)| *label)
}

type Clear = fn(&mut DashboardPreferences);

/// Every filter that hides requests, with what removes it.
pub(super) fn active(
    prefs: &DashboardPreferences,
    entries: &[Entry<'_>],
    accounts: &AccountLabels,
) -> Vec<(String, Clear)> {
    let f = &prefs.filters;
    let mut found: Vec<(String, Clear)> = Vec::new();
    if let Some(metric) = f.metric {
        found.push((metric_name(metric).into(), |p| p.filters.metric = None));
    }
    if f.request_state != DashboardRequestState::All {
        found.push((
            format!("{} requests", label(f.request_state, STATES)),
            |p| p.filters.request_state = DashboardRequestState::All,
        ));
    }
    if f.time_range != DashboardTimeRange::Any {
        found.push((label(f.time_range, TIMES).into(), |p| {
            p.filters.time_range = DashboardTimeRange::Any
        }));
    }
    if !prefs.statuses.is_empty() {
        let names: Vec<_> = prefs.statuses.iter().map(|v| status_name(*v)).collect();
        found.push((names.join(", "), |p| p.statuses.clear()));
    }
    let gone = || "unavailable".to_owned();
    if let Some(key) = &f.project {
        let entry = entries.iter().find(|entry| &entry.project_key == key);
        let name = entry.map_or_else(gone, |entry| entry.project.clone());
        found.push((format!("Project {name}"), |p| p.filters.project = None));
    }
    if let Some(key) = &f.chat {
        let entry = entries.iter().find(|entry| entry.chat_key.as_ref() == Some(key));
        let name = entry.map_or_else(gone, |entry| entry.chat.clone());
        found.push((format!("Chat {name}"), |p| p.filters.chat = None));
    }
    if let Some(alias) = &f.account {
        found.push((format!("Account {}", accounts.name(alias)), |p| {
            p.filters.account = None
        }));
    }
    let fields: [(&str, &Option<String>, Clear); 4] = [
        ("Provider", &f.provider, |p| p.filters.provider = None),
        ("Model", &f.model, |p| p.filters.model = None),
        ("Effort", &f.effort, |p| p.filters.effort = None),
        ("Mode", &f.routing, |p| p.filters.routing = None),
    ];
    for (name, value, clear) in fields {
        if let Some(value) = value {
            found.push((format!("{name} {value}"), clear));
        }
    }
    let search = f.search.trim();
    if !search.is_empty() {
        found.push((format!("Search “{search}”"), |p| p.filters.search.clear()));
    }
    found
}

pub(super) fn active_bar(
    ui: &mut Ui,
    prefs: &mut DashboardPreferences,
    entries: &[Entry<'_>],
    accounts: &AccountLabels,
) {
    let found = active(prefs, entries, accounts);
    if found.is_empty() {
        return;
    }
    ui.horizontal_wrapped(|ui| {
        ui.colored_label(crate::look().gold, "Showing only");
        for (name, clear) in found {
            let text = format!("{}  ✖", crate::now::preview(&name, 48));
            if ui.button(text).on_hover_text("Remove this filter").clicked() {
                clear(prefs);
            }
        }
    });
}

fn metric_name(metric: DashboardMetric) -> &'static str {
    use DashboardMetric::*;
    match metric {
        ActiveProjects => "Active projects",
        ActiveChats => "Active chats",
        RunningRequests => "Running requests",
        RunningTasks => "Running tasks",
        QueuedTasks => "Queued tasks",
        AwaitingConfirmation => "Awaiting you",
        CompletedRequests => "Completed requests",
        FailedRequests => "Failed requests",
        ActiveAccounts => "Active accounts",
        TokenUsage => "Tokens",
    }
}

pub(super) fn reset(prefs: &mut DashboardPreferences) {
    prefs.filters = DashboardFilters::default();
    prefs.statuses.clear();
    prefs.project_ids.clear();
    prefs.thread_ids.clear();
    prefs.chat_view = None;
}

pub(super) fn metric_bar(ui: &mut Ui, filter: &mut DashboardFilters, summary: &Summary<'_>) {
    use DashboardMetric::*;
    let metrics = [
        (ActiveProjects, summary.projects.len()),
        (ActiveChats, summary.chats.len()),
        (RunningRequests, summary.running_requests),
        (RunningTasks, summary.running_tasks),
        (QueuedTasks, summary.queued_tasks),
        (AwaitingConfirmation, summary.awaiting),
        (CompletedRequests, summary.completed),
        (FailedRequests, summary.failed),
        (ActiveAccounts, summary.accounts.len()),
    ];
    let usage = &summary.usage;
    let mut hint = super::dashboard_cards::usage_text(usage);
    if summary.requests_without_attempts > 0 {
        hint.push_str(&format!(
            " · {} requests without usage records",
            summary.requests_without_attempts
        ));
    }
    // What a run reported comes first. An estimate only stands in for it.
    let tokens = match (usage.actual, usage.estimated) {
        (Some(n), _) => crate::grouped(n as i64),
        (None, Some(n)) => format!("~{}", crate::grouped(n as i64)),
        _ => "—".into(),
    };
    let width = crate::tile_width(ui, 128., 5);
    ui.horizontal_wrapped(|ui| {
        for (metric, count) in metrics {
            let color = match metric {
                _ if count == 0 => crate::look().dim,
                FailedRequests => crate::look().red,
                AwaitingConfirmation => crate::look().gold,
                RunningRequests | RunningTasks => crate::look().accent,
                _ => crate::look().text,
            };
            metric_tile(ui, filter, metric, width, &count.to_string(), color, "");
        }
        metric_tile(ui, filter, TokenUsage, width, &tokens, crate::look().text, &hint);
    });
}

fn metric_tile(
    ui: &mut Ui,
    filter: &mut DashboardFilters,
    metric: DashboardMetric,
    width: f32,
    value: &str,
    color: crate::Color32,
    hint: &str,
) {
    let active = filter.metric == Some(metric);
    let mut response = crate::tile(ui, width, metric_name(metric), value, color, Some(active));
    if !hint.is_empty() {
        response = response.on_hover_text(hint);
    }
    if response.clicked() {
        filter.metric = (!active).then_some(metric);
        if !active {
            filter.source = match metric {
                DashboardMetric::CompletedRequests | DashboardMetric::FailedRequests => {
                    DashboardSource::Both
                }
                _ => DashboardSource::Live,
            };
            filter.request_state = DashboardRequestState::All;
        }
    }
}

fn is_selected(wanted: &Option<String>, candidate: Option<&str>) -> bool {
    wanted
        .as_deref()
        .is_none_or(|value| candidate == Some(value))
}

pub(super) fn visible(
    entry: &Entry<'_>,
    prefs: &DashboardPreferences,
    query: &str,
    now: DateTime<Utc>,
    accounts: &AccountLabels,
) -> bool {
    let f = &prefs.filters;
    let state = match f.request_state {
        DashboardRequestState::All => true,
        DashboardRequestState::Active => entry.live(),
        DashboardRequestState::Completed => entry.status == ObservedStatus::Completed,
        DashboardRequestState::Failed => entry.status == ObservedStatus::Failed,
    };
    let max_age = match f.time_range {
        DashboardTimeRange::Any => None,
        DashboardTimeRange::Hour => Some(TimeDelta::hours(1)),
        DashboardTimeRange::Day => Some(TimeDelta::days(1)),
        DashboardTimeRange::Week => Some(TimeDelta::days(7)),
        DashboardTimeRange::Month => Some(TimeDelta::days(30)),
    };
    if !state
        || max_age.is_some_and(|age| now - entry.last_activity > age)
        || f.metric.is_some_and(|metric| !entry.metric(metric))
        || !match f.source {
            DashboardSource::Live => !entry.history,
            DashboardSource::History => entry.history,
            DashboardSource::Both => true,
        }
        || !is_selected(&f.project, Some(&entry.project_key))
        || !is_selected(&f.chat, entry.chat_key.as_deref())
        || !is_selected(&f.routing, entry.record.routing_mode.as_deref())
        || (prefs.view == DashboardView::Chat
            && (prefs.chat_view.is_none()
                || !is_selected(&prefs.chat_view, entry.chat_key.as_deref())))
        || (!prefs.statuses.is_empty() && !prefs.statuses.contains(&entry.status))
        || (!prefs.project_ids.is_empty()
            && entry
                .record
                .scope
                .project_id
                .as_ref()
                .is_none_or(|id| !prefs.project_ids.contains(id)))
        || (!prefs.thread_ids.is_empty()
            && entry
                .record
                .scope
                .thread_id
                .as_ref()
                .is_none_or(|id| !prefs.thread_ids.contains(id)))
    {
        return false;
    }
    if [&f.account, &f.provider, &f.model, &f.effort]
        .iter()
        .any(|field| field.is_some())
        && !entry.routes().any(|route| {
            is_selected(&f.account, Some(route.account))
                && is_selected(&f.provider, Some(accounts.provider(route)))
                && is_selected(&f.model, Some(route.model))
                && is_selected(&f.effort, Some(route.effort))
        })
    {
        return false;
    }
    let contains = |text: &str| text.to_lowercase().contains(query);
    query.is_empty()
        || contains(&entry.project)
        || contains(&entry.record.scope.workspace)
        || contains(&entry.chat)
        || entry.record.prompt.as_deref().is_some_and(contains)
        || entry
            .record
            .tasks
            .iter()
            .any(|task| task.description.as_deref().is_some_and(contains))
        || entry.routes().any(|route| {
            contains(route.account)
                || contains(accounts.name(route.account))
                || contains(route.model)
        })
}

pub(super) fn order(
    entries: &[Entry<'_>],
    indexes: &mut [usize],
    sort: DashboardSort,
    pins: &[RequestId],
    frozen: &BTreeMap<RequestId, usize>,
) {
    let pinned: BTreeSet<_> = pins.iter().collect();
    indexes.sort_by(|&a, &b| {
        let (a, b) = (&entries[a], &entries[b]);
        let rank = |entry: &Entry<'_>| frozen.get(entry.id()).copied().unwrap_or(usize::MAX);
        pinned
            .contains(b.id())
            .cmp(&pinned.contains(a.id()))
            .then_with(|| rank(a).cmp(&rank(b)))
            .then_with(|| match sort {
                DashboardSort::Latest => b.last_activity.cmp(&a.last_activity),
                DashboardSort::Oldest => a.last_activity.cmp(&b.last_activity),
                DashboardSort::Start => b.record.started_at.cmp(&a.record.started_at),
                DashboardSort::Elapsed => b.elapsed.cmp(&a.elapsed),
                DashboardSort::Project => a.project.cmp(&b.project),
                DashboardSort::Chat => a.chat.cmp(&b.chat),
                DashboardSort::Status => status_index(a.status).cmp(&status_index(b.status)),
                DashboardSort::Progress => b.progress().total_cmp(&a.progress()),
            })
            .then_with(|| a.id().cmp(b.id()))
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui as eg;

    #[test]
    fn summary_buttons_toggle_the_metric_and_switch_to_the_relevant_source() {
        use DashboardMetric::*;
        for metric in [
            ActiveProjects,
            ActiveChats,
            RunningRequests,
            RunningTasks,
            QueuedTasks,
            AwaitingConfirmation,
            CompletedRequests,
            FailedRequests,
            ActiveAccounts,
            TokenUsage,
        ] {
            let ctx = eg::Context::default();
            let mut filters = DashboardFilters {
                source: DashboardSource::History,
                request_state: DashboardRequestState::Active,
                ..Default::default()
            };
            let click_at = eg::pos2(20., 15.);
            let mut frame = |events| {
                let _ = ctx.run(
                    eg::RawInput {
                        events,
                        ..Default::default()
                    },
                    |ctx| {
                        eg::CentralPanel::default().show(ctx, |ui| {
                            metric_tile(ui, &mut filters, metric, 160., "1", crate::look().text, "");
                        });
                    },
                );
                (filters.metric, filters.source, filters.request_state)
            };
            frame(vec![]);
            let click = || {
                vec![
                    eg::Event::PointerMoved(click_at),
                    eg::Event::PointerButton {
                        pos: click_at,
                        button: eg::PointerButton::Primary,
                        pressed: true,
                        modifiers: eg::Modifiers::NONE,
                    },
                    eg::Event::PointerButton {
                        pos: click_at,
                        button: eg::PointerButton::Primary,
                        pressed: false,
                        modifiers: eg::Modifiers::NONE,
                    },
                ]
            };
            let source = if matches!(metric, CompletedRequests | FailedRequests) {
                DashboardSource::Both
            } else {
                DashboardSource::Live
            };
            assert_eq!(
                frame(click()),
                (Some(metric), source, DashboardRequestState::All)
            );
            assert_eq!(frame(click()), (None, source, DashboardRequestState::All));
        }
    }
}
