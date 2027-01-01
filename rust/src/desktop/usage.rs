//! The Usage page: what is left of each provider limit.
use super::*;

pub(super) fn usage_group(driver: &str) -> &'static str {
    match driver {
        "codex" => "ChatGPT",
        "antigravity" => "Antigravity",
        "claudeAgent" => "Claude",
        _ => "Other accounts",
    }
}

/// Where a limit is heading, and whether that needs attention.
pub(super) fn forecast(quota: &providers::Quota, now: chrono::DateTime<chrono::Utc>) -> Option<(String, bool)> {
    use router::forecast::Outlook;
    match quota.outlook(now)? {
        Outlook::RunsOut { at, early } => {
            let at = chrono::DateTime::from_timestamp_millis(at)?.with_timezone(&chrono::Local);
            let minutes = early / 60_000;
            let early = match (minutes / 1440, minutes / 60 % 24, minutes % 60) {
                (0, 0, m) => format!("{m}m"),
                (0, h, _) => format!("{h}h"),
                (d, h, _) => format!("{d}d {h}h"),
            };
            Some((format!("At this pace it runs out {}, {early} before the reset", at.format("%a %-I:%M %p")), true))
        }
        // A session limit refills all day, so leftovers there mean little.
        Outlook::Unused(left) if left >= 10. && quota.minutes? >= 7 * 24 * 60 => {
            Some((format!("At this pace about {left:.0}% stays unused"), false))
        }
        Outlook::Unused(_) => None,
    }
}

impl App {
    pub(super) fn usage(&mut self, ui: &mut Ui) {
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
    pub(super) fn usage_summary(&self, ui: &mut Ui, accounts: &[V]) {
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
    pub(super) fn used_up(&self, a: &V) -> bool {
        match self.usage.get(s(&a["Instance"])).filter(|u| u.lowest().is_some()) {
            Some(u) => u.reached(|window| router::availability::level(&self.original.0, a, window)).is_some(),
            None => self.limited.iter().any(|alias| a["Alias"] == alias.as_str()),
        }
    }

    /// One account's limits. Returns true when the user puts it back into use.
    pub(super) fn usage_card(&self, ui: &mut Ui, a: &V) -> bool {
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
                if let Some((text, soon)) = forecast(q, chrono::Utc::now()) {
                    ui.label(RichText::new(text).size(12.).color(if soon { look().gold } else { look().dim }));
                }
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
}
