use crate::{
    Color32, Label, ProgressBar, Ui, card, pill, small, look,
};
use chrono::{DateTime, Local, Utc};
use router::activity::{ObservedStatus, UsageTotals};

use super::{
    dashboard_state::{AccountLabels, Entry, Route, readable, running, status_name},
    now::preview,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(super) enum Detail {
    #[default]
    Map,
    Tasks,
    History,
}

pub(super) enum Action {
    Expand,
    Pin,
    Open,
    Copy,
    Show(Detail),
    Focus,
}

pub(super) fn status_color(status: ObservedStatus) -> Color32 {
    use ObservedStatus::*;
    match status {
        Completed | Executing | Delegating | Verifying => look().accent,
        Analyzing | ImprovingPrompt | Planning | SelectingAccount | SelectingModel | Thinking
        | Reviewing => look().violet,
        WaitingForConfirmation
        | WaitingForUserInput
        | SwitchingAccounts
        | Retrying
        | Paused
        | Stale
        | Disconnected => look().gold,
        Failed | Blocked => look().red,
        Queued | Canceled | Unknown => look().dim,
    }
}

pub(super) fn status_badge(ui: &mut Ui, status: ObservedStatus, animate: bool) {
    let color = status_color(status);
    let active = animate && running(status);
    let label = if active {
        format!("● {}", status_name(status))
    } else {
        status_name(status).into()
    };
    let response = pill(ui, &label, color);
    if active && ui.is_rect_visible(response.rect) {
        let beat = 0.5 + 0.5 * (ui.input(|i| i.time) * 2.6).sin() as f32;
        ui.painter().rect_stroke(
            response.rect,
            crate::round(10),
            crate::Stroke::new(1_f32, color.gamma_multiply(0.14 + 0.3 * beat)),
            crate::StrokeKind::Inside,
        );
        ui.ctx()
            .request_repaint_after(crate::Duration::from_millis(95));
    }
}

pub(super) fn usage_text(usage: &UsageTotals) -> String {
    let mut parts = Vec::new();
    if let Some(actual) = usage.actual {
        parts.push(format!("Actual {}", crate::grouped(actual as i64)));
    }
    if let Some(estimated) = usage.estimated {
        parts.push(format!("Estimated {}", crate::grouped(estimated as i64)));
    }
    if usage.unknown_attempts != 0 {
        parts.push(format!("{} unreported", usage.unknown_attempts));
    }
    if parts.is_empty() {
        "Unknown".into()
    } else {
        parts.join(" · ")
    }
}

pub(super) fn timestamp(time: DateTime<Utc>) -> String {
    time.with_timezone(&Local)
        .format("%b %-d, %-I:%M:%S %p")
        .to_string()
}

fn span(seconds: i64) -> String {
    if seconds >= 3600 {
        format!("{}h {:02}m", seconds / 3600, seconds / 60 % 60)
    } else if seconds >= 60 {
        format!("{}m {:02}s", seconds / 60, seconds % 60)
    } else {
        format!("{seconds}s")
    }
}

pub(super) fn route_text(route: Route<'_>, accounts: &AccountLabels) -> String {
    [
        accounts.name(route.account),
        accounts.provider(route),
        route.model,
        route.effort,
    ]
    .into_iter()
    .filter(|item| !item.is_empty())
    .collect::<Vec<_>>()
    .join(" · ")
}

/// The count sits beside the bar, where a thin bar cannot clip it.
pub(super) fn progress(ui: &mut Ui, entry: &Entry<'_>) {
    let total = entry.record.tasks.len();
    if total == 0 {
        small(
            ui,
            if entry.live() {
                "No tasks planned yet"
            } else {
                "No tasks recorded"
            },
        );
        return;
    }
    ui.horizontal(|ui| {
        small(ui, format!("{} / {total} tasks", entry.done));
        let width = ui.available_width();
        ui.add(
            ProgressBar::new(entry.progress())
                .desired_width(width)
                .desired_height(6.)
                .fill(look().accent.gamma_multiply(0.60)),
        );
    });
}

pub(super) struct Presentation {
    pub compact: bool,
    pub pinned: bool,
    pub expanded: bool,
    pub focus: bool,
    pub opening: bool,
    pub detail: Detail,
}

pub(super) fn show(
    ui: &mut Ui,
    entry: &Entry<'_>,
    accounts: &AccountLabels,
    view: &Presentation,
    details: impl FnOnce(&mut Ui),
) -> Option<Action> {
    let mut action = None;
    card().show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal_wrapped(|ui| {
            small(ui, &entry.project);
            small(ui, if entry.history { "History" } else { "Live" });
            status_badge(ui, entry.status, entry.live());
            if entry.chat_key.is_none() {
                pill(ui, "No linked chat", look().dim)
                    .on_hover_text("This request did not come from a chat that T3 Code identified.");
            }
        });
        ui.add(Label::new(crate::bold(ui, &entry.chat, 16.)).truncate())
            .on_hover_text(&entry.chat);
        if let Some(prompt) = &entry.record.prompt {
            let excerpt = preview(&readable(prompt), if view.compact { 105 } else { 280 });
            // A short prompt is already the title of a card without a chat.
            if excerpt != entry.chat {
                ui.add(Label::new(excerpt).wrap());
            }
        } else {
            small(ui, "Original prompt unavailable");
        }
        if let Some(task) = entry.current.and_then(|task| task.description.as_deref()) {
            small(
                ui,
                format!(
                    "Current task · {}",
                    preview(task, if view.compact { 78 } else { 160 })
                ),
            );
        }
        progress(ui, entry);
        let route = route_text(entry.current_route(), accounts);
        let mode = entry.record.routing_mode.as_deref().unwrap_or("Unknown");
        small(
            ui,
            format!(
                "Route · {} · {mode}",
                if route.is_empty() {
                    "Unassigned"
                } else {
                    &route
                }
            ),
        );
        let mut workers = std::collections::BTreeSet::new();
        let mut delegated = std::collections::BTreeSet::new();
        for attempt in entry.active_attempts() {
            if let Some(worker) = &attempt.worker_thread_id {
                workers.insert(worker);
                if Some(worker) != entry.record.scope.thread_id.as_ref() {
                    delegated.insert(worker);
                }
            } else if let Some(run) = &attempt.run_id {
                workers.insert(run);
            }
        }
        let usage = usage_text(&entry.record.usage());
        // Leave out what is empty, so a card shows only what happened.
        let mut facts = Vec::new();
        if !workers.is_empty() {
            facts.push(format!("Workers {} · Delegated {}", workers.len(), delegated.len()));
        }
        if usage != "Unknown" {
            facts.push(format!("Tokens · {usage}"));
        }
        if view.compact && !view.expanded {
            ui.horizontal_wrapped(|ui| {
                small(ui, format!("{} elapsed", span(entry.elapsed)));
                for fact in &facts {
                    small(ui, fact);
                }
            })
            .response
            .on_hover_text(format!(
                "Started {}\nLast activity {}",
                timestamp(entry.record.started_at),
                timestamp(entry.last_activity)
            ));
        } else {
            ui.horizontal_wrapped(|ui| {
                small(
                    ui,
                    format!("Started {}", timestamp(entry.record.started_at)),
                );
                small(ui, format!("{} elapsed", span(entry.elapsed)));
                small(
                    ui,
                    format!("Last activity {}", timestamp(entry.last_activity)),
                );
            });
            if !facts.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    for fact in &facts {
                        small(ui, fact);
                    }
                });
            }
        }
        if let Some(fallback) = entry.record.fallbacks.last() {
            pill(
                ui,
                &format!("Fallback · {}", accounts.name(&fallback.next_account)),
                look().gold,
            )
            .on_hover_text(if fallback.requires_confirmation {
                "Confirmation required"
            } else {
                "Automatic fallback"
            });
        }
        ui.horizontal_wrapped(|ui| {
            if !view.focus
                && ui
                    .button(if view.expanded { "Collapse" } else { "Expand" })
                    .clicked()
            {
                action = Some(Action::Expand);
            }
            if ui
                .button(if view.pinned { "Unpin" } else { "Pin" })
                .clicked()
            {
                action = Some(Action::Pin);
            }
            let open = ui
                .add_enabled(
                    !view.opening && entry.chat_key.is_some(),
                    crate::Button::new(if view.opening {
                        "Resolving chat…"
                    } else {
                        "Open chat"
                    }),
                )
                .on_disabled_hover_text("A verified T3 chat identity is required.");
            if open.clicked() {
                action = Some(Action::Open);
            }
            if ui
                .add_enabled(
                    entry.record.prompt.is_some(),
                    crate::Button::new("Copy prompt"),
                )
                .clicked()
            {
                action = Some(Action::Copy);
            }
            for (detail, label) in [
                (Detail::Tasks, "Tasks"),
                (Detail::History, "Timeline"),
            ] {
                if ui
                    .selectable_label(view.expanded && view.detail == detail, label)
                    .clicked()
                {
                    action = Some(Action::Show(detail));
                }
            }
            if !view.focus && ui.button("Focus").clicked() {
                action = Some(Action::Focus);
            }
        });
        if view.expanded {
            ui.separator();
            if ui
                .selectable_label(view.detail == Detail::Map, "Execution map")
                .clicked()
            {
                action = Some(Action::Show(Detail::Map));
            }
            details(ui);
        }
    });
    action
}
