//! The Accounts page: switching rules, priority and the limits of each account.
use super::*;

/// One limit of an account as the Accounts page shows it.
pub(super) struct Meter {
    pub(super) quota: router::providers::Quota,
    pub(super) left: f32,
    /// The level routing switches at, if it looks at this limit early.
    pub(super) mark: Option<i64>,
    /// Whether levels per limit are in use, for this limit too, and set.
    pub(super) custom: bool,
    pub(super) editable: bool,
    pub(super) own: bool,
}
/// An account's limits side by side. Returns the levels the user changed, where
/// None goes back to the shared one.
pub(super) fn usage_bars(ui: &mut Ui, alias: &str, meters: &[Meter], reading: bool) -> Vec<(String, Option<i64>)> {
    const INDENT: f32 = 50.;
    let mut changed = vec![];
    if meters.is_empty() {
        ui.horizontal(|ui| {
            ui.add_space(INDENT);
            small(ui, if reading { "Checking limits…" } else { "No limits reported" });
        });
        return changed;
    }
    const GAP: f32 = 18.;
    let space = ui.available_width() - INDENT;
    let columns = (((space + GAP) / (150. + GAP)) as usize).clamp(1, 4).min(meters.len());
    let width = ((space - GAP * (columns - 1) as f32) / columns as f32).floor();
    for line in meters.chunks(columns) {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 0.;
            ui.add_space(INDENT);
            for (i, m) in line.iter().enumerate() {
                if i > 0 {
                    ui.add_space(GAP);
                }
                ui.allocate_ui_with_layout(vec2(width, 0.), Layout::top_down(Align::Min), |ui| {
                    ui.set_width(width);
                    ui.spacing_mut().item_spacing = vec2(8., 0.);
                    ui.spacing_mut().interact_size.y = 16.;
                    if let Some(percent) = usage_bar(ui, alias, m, width) {
                        changed.push((m.quota.id.clone(), percent));
                    }
                });
            }
        });
    }
    changed
}
pub(super) fn usage_bar(ui: &mut Ui, alias: &str, m: &Meter, width: f32) -> Option<Option<i64>> {
    let mut changed = None;
    let reached = !m.quota.third_party && m.left <= m.mark.unwrap_or(0) as f32;
    let color = if reached && m.left > 10. { look().gold } else { level(m.left) };
    let title = m.quota.title();
    let wait = until(&m.quota.reset, chrono::Utc::now());
    ui.horizontal(|ui| {
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let alert = reached || m.left <= 25.;
            ui.label(
                RichText::new(format!("{:.0}% left", m.left))
                    .size(12.)
                    .color(if alert { color } else { look().text }),
            );
            if width > 240. && let Some(wait) = &wait {
                small(ui, format!("resets {wait}"));
            }
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                ui.add(Label::new(RichText::new(&title).size(12.)).truncate());
            });
        });
    });
    let sense = if m.editable { Sense::click_and_drag() } else { Sense::hover() };
    let (rect, response) = ui.allocate_exact_size(vec2(width, 17.), sense);
    let track = Rect::from_center_size(rect.center(), vec2(width, 5.));
    let mut mark = m.mark;
    if m.editable {
        let now = mark.unwrap_or(0);
        let mut next = now;
        if (response.clicked() || response.dragged())
            && let Some(at) = response.interact_pointer_pos()
        {
            next = ((at.x - rect.left()) / width * 100.).round() as i64;
        }
        if response.has_focus() {
            // The arrow keys move the mark, not the focus.
            let keys = EventFilter { horizontal_arrows: true, ..Default::default() };
            ui.memory_mut(|memory| memory.set_focus_lock_filter(response.id, keys));
            next += ui.input(|i| {
                i.num_presses(Key::ArrowRight) as i64 - i.num_presses(Key::ArrowLeft) as i64
            });
        }
        next = next.clamp(0, 99);
        if next != now {
            mark = Some(next);
            changed = Some(Some(next));
        }
        response.widget_info(|| {
            WidgetInfo::slider(true, next as f64, format!("{alias} {title}: switch level"))
        });
    }
    let paint = ui.painter();
    paint.rect_filled(track, round(3), look().line);
    paint.rect_filled(track.with_max_x(track.left() + width * m.left / 100.), round(3), color);
    if let Some(level) = mark {
        let hot = m.editable && (response.hovered() || response.dragged() || response.has_focus());
        let size = match (m.editable, hot) {
            (false, _) => vec2(2., 11.),
            (_, false) => vec2(4., 13.),
            _ => vec2(6., 17.),
        };
        let at = pos2(track.left() + width * level as f32 / 100., track.center().y);
        // A dark edge keeps the mark visible on every bar color.
        let bar = Rect::from_center_size(at, size);
        paint.rect_filled(bar.expand2(vec2(1.5, 0.)), round(2), look().bg);
        paint.rect_filled(bar, round(2), if hot { look().bright } else { look().text });
    }
    let hint = match (&wait, mark) {
        (_, Some(n)) if m.editable => format!("Drag to choose when to switch. Now {}.", switch_text(n)),
        (Some(wait), _) => format!("Resets {wait}"),
        _ => String::new(),
    };
    let hint = match usage::forecast(&m.quota, chrono::Utc::now()) {
        Some((text, _)) => format!("{hint}\n{text}.").trim_start().to_owned(),
        None => hint,
    };
    let response = if m.editable { response.on_hover_cursor(CursorIcon::ResizeHorizontal) } else { response };
    if !hint.is_empty() {
        response.on_hover_text(hint);
    }
    if m.custom {
        ui.horizontal(|ui| {
            let Some(level) = mark.filter(|_| m.editable) else {
                small(ui, if m.quota.third_party { "not used by routing" } else { "uses the shared level" });
                return;
            };
            let own = m.own || changed.is_some();
            let text = RichText::new(switch_text(level)).size(12.);
            ui.label(text.color(if own { look().accent } else { look().dim }));
            if own
                && ui
                    .add(Label::new(RichText::new("use default").size(11.5).underline().color(look().dim)).sense(Sense::click()))
                    .on_hover_cursor(CursorIcon::PointingHand)
                    .on_hover_text("Use the level set in Switch at.")
                    .clicked()
            {
                changed = Some(None);
            }
        });
    }
    changed
}
pub(super) fn switch_text(level: i64) -> String {
    if level == 0 { "use until empty".into() } else { format!("switch at {level}%") }
}
/// When a limit counts as used up: one level for all, or one for each limit.
pub(super) fn switch_level(ui: &mut Ui, b: &mut V, switch: &impl Fn(&mut Ui, &str, &str, bool) -> bool) {
    let on = b["FallbackAtOnePercent"] == true;
    let custom = b["CustomSwitchLevels"] == true;
    let before = b["SwitchAtPercent"].as_i64().unwrap_or(1).clamp(1, 99);
    let mut percent = before;
    let title = match (on, custom) {
        (false, _) => "Switch early".to_owned(),
        (_, true) => format!("Switch at {before}% left, or a custom level"),
        _ => format!("Switch at {before}% left"),
    };
    let effect = if !on {
        "Use an account until one of its limits is empty.".to_owned()
    } else if custom {
        "Leave an account when any of its limits reaches its level.".to_owned()
    } else {
        format!("Leave an account when any of its limits has {before}% or less left.")
    };
    let number = |ui: &mut Ui, percent: &mut i64| {
        ui.add_sized([64., 28.], DragValue::new(percent).speed(0.25).range(1..=99).suffix(" %"))
            .on_hover_text("Drag, or click to type. 1 to 99.");
    };
    let slider = |ui: &mut Ui, percent: &mut i64| {
        ui.spacing_mut().slider_width = 150.;
        ui.add(Slider::new(percent, 1..=99).show_value(false));
    };
    let wide = ui.available_width() > 640.;
    let clicked = if wide {
        row_with(ui, &title, &effect, 320., |ui| {
            let clicked = toggle(ui, on, "Switch early");
            if on {
                number(ui, &mut percent);
                slider(ui, &mut percent);
            }
            clicked
        })
    } else {
        let clicked = switch(ui, &title, &effect, on);
        if on {
            ui.horizontal(|ui| {
                slider(ui, &mut percent);
                number(ui, &mut percent);
            });
        }
        clicked
    };
    if clicked {
        b["FallbackAtOnePercent"] = json!(!on);
    }
    if clicked || percent != before {
        b["SwitchAtPercent"] = json!(percent);
    }
    if !on {
        return;
    }
    let mut own = custom;
    let mut clear = false;
    ui.horizontal_wrapped(|ui| {
        segmented(ui, &mut own, &[
            (false, "All limits", "Every account and limit uses the same level."),
            (true, "Custom per limit", "Sessions, weeks and months of each account can have their own level."),
        ]);
        if custom && rows(&b["Accounts"]).iter().any(|a| a["SwitchLevels"].is_object()) {
            clear = ui.button("Clear custom levels").clicked();
        }
        small(ui, if custom {
            format!("Drag the mark on a usage bar in Accounts. Other limits use {percent}%.")
        } else {
            "Every account and limit uses the same level.".to_owned()
        });
    });
    if own != custom {
        b["CustomSwitchLevels"] = json!(own);
        b["SwitchAtPercent"] = json!(percent);
    }
    if clear {
        for a in b["Accounts"].as_array_mut().into_iter().flatten().filter_map(V::as_object_mut) {
            a.remove("SwitchLevels");
        }
    }
}

impl App {
    pub(super) fn accounts(&mut self, ui: &mut Ui) {
        framed(ui, "switching", |ui| self.account_switching(ui));
        framed(ui, "priority", |ui| self.priority(ui));
    }

    /// How far each account is from its switch levels, and the first one that
    /// new tasks try.
    pub(super) fn next_account(&self, ui: &mut Ui, ranks: &[usize]) {
        let order = rows(&self.b["AccountOrder"]);
        let routed: Vec<_> = ranks
            .iter()
            .filter_map(|i| order.get(*i))
            .filter(|alias| !rows(&self.b["ExcludedAccounts"]).contains(alias))
            .filter_map(|alias| rows(&self.b["Accounts"]).iter().find(|a| a["Alias"] == *alias))
            .collect();
        let anchor = self.first_driver();
        let free = routed.iter().find(|a| {
            (self.b["AllowProviderChange"] == true || a["Driver"] == anchor) && self.skipped(&self.b, a).is_none()
        });
        match free {
            Some(a) if self.b["AccountRouting"] != "Custom" => {
                ui.horizontal(|ui| {
                    small(ui, "First account for new tasks");
                    ui.label(RichText::new(s(&a["Label"])).color(look().accent));
                })
                .response
                .on_hover_text("The AI, if it picks accounts, can choose another one of the same priority.");
            }
            None if !routed.is_empty() => {
                ui.colored_label(look().gold, if self.b["RotationLoop"] == true {
                    "No account is above its switch level. New requests wait for a reset."
                } else {
                    "No account is above its switch level. New requests stop."
                });
            }
            _ => (),
        }
    }

    /// Why routing passes over an account under these settings, if it does.
    pub(super) fn skipped(&self, b: &V, a: &V) -> Option<String> {
        if !router::availability::rerouting(b) {
            return None;
        }
        let report = self.usage.get(s(&a["Instance"])).filter(|u| u.lowest().is_some());
        // The reading on screen decides. A saved record fills in without one.
        match report {
            Some(u) => u
                .reached(|window| router::availability::level(b, a, window))
                .map(|q| format!("{} at {:.0}%", q.title(), q.left().unwrap_or_default())),
            None => self.limited.iter().any(|alias| a["Alias"] == alias.as_str()).then(|| "limit reached".into()),
        }
    }

    pub(super) fn priority(&mut self, ui: &mut Ui) {
        small(
            ui,
            if self.b["AccountRouting"] == "Custom" {
                "Your Custom order in Models comes first. This order covers the kinds of task without one."
            } else {
                "New tasks try High first, then Medium, then Low. Drag rows to order accounts within a tier."
            },
        );
        let order = self.b["AccountOrder"].clone();
        let account = |b: &V, key: &V| {
            rows(&b["Accounts"])
                .iter()
                .find(|a| a["Alias"] == *key)
                .cloned()
                .unwrap_or_default()
        };
        let first = self.first_driver().to_owned();
        let mixed = rows(&order).iter().any(|key| {
            !rows(&self.b["ExcludedAccounts"]).contains(key) && account(&self.b, key)["Driver"] != first.as_str()
        });
        if mixed && self.b["AllowProviderChange"] != true {
            ui.colored_label(
                look().gold,
                format!(
                    "Only {} accounts are used. Turn on Provider change to use the others.",
                    provider(&first).0
                ),
            );
        }
        // The number shows when an account is tried, which depends on its tier.
        let mut ranks = (0..rows(&order).len()).collect::<Vec<_>>();
        ranks.sort_by_key(|i| {
            match account(&self.b, &order[*i])["Priority"].as_str() {
                Some("High") => 0,
                Some("Low") => 2,
                _ => 1,
            }
        });
        self.next_account(ui, &ranks);
        for (i, key) in rows(&order).iter().enumerate() {
            let Some(found) = rows(&self.b["Accounts"])
                .iter()
                .position(|a| a["Alias"] == *key)
            else {
                continue;
            };
            let alias_str = s(key).to_owned();
            let excluded = rows(&self.b["ExcludedAccounts"])
                .iter()
                .any(|v| v == alias_str.as_str());
            let skipped = self.skipped(&self.b, &self.b["Accounts"][found]).filter(|_| !excluded);
            let meters = self.meters(&self.b["Accounts"][found]);
            let a = &mut self.b["Accounts"][found];
            let known = self
                .providers
                .iter()
                .any(|p| p["Instance"] == a["Instance"]);
            let rank = ranks.iter().position(|r| *r == i).unwrap_or(i) + 1;
            let mut mv = None;
            let mut remove = false;
            let mut toggle_excluded = false;
            let row = card()
                .inner_margin(Margin::symmetric(12, 8))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.dnd_drag_source(Id::new(("account", key.to_string())), i, grip);
                        ui.label(
                            RichText::new(format!("{rank:02}"))
                                .monospace()
                                .color(if rank == 1 { look().accent } else { look().dim }),
                        )
                        .on_hover_text("Position in which new tasks try this account.");
                        ui.allocate_ui_with_layout(
                            vec2(150., 36.),
                            Layout::top_down(Align::Min),
                            |ui| {
                                ui.set_width(150.);
                                ui.spacing_mut().item_spacing.y = 2.;
                                ui.add(Label::new(RichText::new(s(&a["Label"])).strong()).truncate());
                                let id = if key == &a["Instance"] {
                                    s(key).to_owned()
                                } else {
                                    format!("{} / {}", s(key), s(&a["Instance"]))
                                };
                                ui.add(
                                    Label::new(RichText::new(&id).color(look().dim).size(12.)).truncate(),
                                )
                                .on_hover_text(format!("Router alias / T3 instance\n{id}"));
                            },
                        );
                        ui.allocate_ui_with_layout(
                            vec2(88., 36.),
                            Layout::left_to_right(Align::Center),
                            |ui| {
                                ui.set_width(88.);
                                badge(ui, a, "");
                            },
                        );
                        if !known {
                            ui.colored_label(look().gold, "Offline")
                                .on_hover_text("No matching enabled T3 instance");
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            remove = ui
                                .add_enabled(rows(&order).len() > 1, step_button("−"))
                                .on_hover_text("Remove from priority. The account stays saved.")
                                .on_disabled_hover_text("Keep at least one account in priority.")
                                .clicked();
                            if ui
                                .add_enabled(i + 1 < rows(&order).len(), step_button("↓"))
                                .on_hover_text("Move down")
                                .clicked()
                            {
                                mv = Some(i + 1)
                            }
                            if ui
                                .add_enabled(i > 0, step_button("↑"))
                                .on_hover_text("Move up")
                                .clicked()
                            {
                                mv = Some(i - 1)
                            }
                            let before = a["SoftTokenBudget"].as_u64().unwrap_or(0);
                            let mut n = before;
                            ui.add_sized(
                                [90., 30.],
                                DragValue::new(&mut n)
                                    .speed(1000.)
                                    .range(0..=50_000_000)
                                    .custom_formatter(|n, _| {
                                        if n < 1. {
                                            "No budget".into()
                                        } else {
                                            grouped(n as i64)
                                        }
                                    })
                                    .custom_parser(|text| {
                                        let digits = text.replace([',', ' ', '_'], "");
                                        if digits.eq_ignore_ascii_case("nobudget") {
                                            return Some(0.);
                                        }
                                        digits.parse().ok()
                                    }),
                            )
                            .on_hover_text(
                                "Local token budget per mission. Drag or click to type. 0 means no budget, otherwise at least 1,000.",
                            );
                            if n != before {
                                // The engine accepts null or at least 1,000 tokens.
                                a["SoftTokenBudget"] = match n {
                                    0 => V::Null,
                                    n => json!(n.max(1000)),
                                };
                            }
                            let mut priority = json!(a["Priority"].as_str().unwrap_or("Medium"));
                            let before = priority.clone();
                            choose(
                                ui,
                                &format!("priority-{key}"),
                                &mut priority,
                                ["High", "Medium", "Low"],
                                92.,
                            );
                            if priority != before {
                                a["Priority"] = priority;
                            }
                            let quiet = excluded || skipped.is_some();
                            let excl_label = match &skipped {
                                _ if excluded => "Excluded".to_owned(),
                                Some(reason) => format!("Skipped: {reason}"),
                                None => "In routing".to_owned(),
                            };
                            let excl_hint = if excluded {
                                "Excluded from automatic routing and rotation. Click to include this account again."
                            } else if skipped.is_some() {
                                "Tasks pass over this account until the limit resets or its switch level is lower. Click to exclude it."
                            } else {
                                "Included in routing and rotation. Click to exclude this account without removing it."
                            };
                            if ui
                                .add(
                                    Button::new(
                                        RichText::new(excl_label)
                                            .size(11.5)
                                            .color(if quiet { look().gold } else { look().accent }),
                                    )
                                    .fill(if quiet {
                                        look().gold.gamma_multiply(0.14)
                                    } else {
                                        look().accent.gamma_multiply(0.12)
                                    })
                                    .stroke(Stroke::new(
                                        1_f32,
                                        if quiet {
                                            look().gold.gamma_multiply(0.6)
                                        } else {
                                            look().accent.gamma_multiply(0.45)
                                        },
                                    )),
                                )
                                .on_hover_text(excl_hint)
                                .clicked()
                            {
                                toggle_excluded = true;
                            }
                        });
                    });
                    if known {
                        ui.add_space(2.);
                        for (window, percent) in usage_bars(ui, &alias_str, &meters, self.reading) {
                            router::availability::set_level(a, &window, percent);
                        }
                    }
                })
                .response;
            if let Some(from) = row.dnd_hover_payload::<usize>()
                && *from != i
            {
                // A row lands after the target when moving down and before it when moving up.
                let y = if *from < i {
                    row.rect.bottom() + 3.
                } else {
                    row.rect.top() - 3.
                };
                ui.painter()
                    .hline(row.rect.x_range(), y, Stroke::new(2_f32, look().accent));
            }
            if let Some(j) = row.dnd_release_payload::<usize>() {
                reorder(&mut self.b["AccountOrder"], *j, i)
            }
            if let Some(j) = mv {
                reorder(&mut self.b["AccountOrder"], i, j)
            }
            if toggle_excluded {
                let mut list: Vec<V> = rows(&self.b["ExcludedAccounts"])
                    .iter()
                    .filter(|v| v.as_str() != Some(alias_str.as_str()))
                    .cloned()
                    .collect();
                if !excluded {
                    list.push(json!(alias_str));
                }
                self.b["ExcludedAccounts"] = json!(list);
            }
            if remove {
                self.b["AccountOrder"].as_array_mut().unwrap().remove(i);
                if self.b["ToolThinking"]["Account"] == *key {
                    self.b
                        .as_object_mut()
                        .expect("valid bindings")
                        .remove("ToolThinking");
                }
            }
        }
        self.available(ui, &order);
    }

    /// An account's limits with the level at which each one moves work on.
    pub(super) fn meters(&self, a: &V) -> Vec<Meter> {
        let early = router::availability::rerouting(&self.b) && self.b["FallbackAtOnePercent"] == true;
        let custom = early && self.b["CustomSwitchLevels"] == true;
        let quota = self.usage.get(s(&a["Instance"])).map_or(&[][..], |u| u.quota.as_slice());
        quota
            .iter()
            .filter_map(|q| {
                let level = router::availability::level(&self.b, a, &q.id);
                Some(Meter {
                    left: q.left()?.clamp(0., 100.),
                    mark: (early && !q.third_party).then_some(level as i64),
                    custom,
                    editable: custom && !q.third_party && !q.id.is_empty(),
                    own: !a["SwitchLevels"][q.id.as_str()].is_null(),
                    quota: q.clone(),
                })
            })
            .collect()
    }

    /// What happens when an account runs out, and where its tasks may go.
    pub(super) fn account_switching(&mut self, ui: &mut Ui) {
        let fallback = !matches!(s(&self.b["Fallback"]), "" | "Off");
        let effect = if fallback {
            "When an account hits its limit, its task can move to the next account."
        } else {
            "When an account hits its limit, the task stops."
        };
        if master(ui, "Account switching", effect, fallback) {
            self.toggle_fallback();
        }
        self.switching_rows(ui, |ui, title, effect, on| {
            row(ui, title, effect, |ui| toggle(ui, on, title))
        });
    }

    pub(super) fn toggle_fallback(&mut self) {
        let on = !matches!(s(&self.b["Fallback"]), "" | "Off");
        let last = s(&self.original.0["Fallback"]);
        self.b["Fallback"] = json!(match last {
            _ if on => "Off",
            "" | "Off" => "Ask",
            previous => previous,
        });
    }

    /// The settings behind account switching, shown in Accounts and General.
    pub(super) fn switching_rows(&mut self, ui: &mut Ui, switch: impl Fn(&mut Ui, &str, &str, bool) -> bool) {
        let first = provider(self.first_driver()).0.to_owned();
        let b = &mut self.b;
        let fallback = !matches!(s(&b["Fallback"]), "" | "Off");
        if fallback {
            let ask = b["Fallback"] == "Ask";
            let effect = if ask {
                "You confirm before a task uses the next account."
            } else {
                "Tasks move to the next account without asking."
            };
            if switch(ui, "Ask before switching", effect, ask) {
                b["Fallback"] = json!(if ask { "Automatic" } else { "Ask" });
            }
            ui.separator();
        }
        let on = router::availability::rerouting(b);
        let effect = match (on, fallback) {
            (true, true) => "Skip accounts that T3 reports as out of quota.",
            (true, false) => "Stop before a task if its account is out of quota.",
            _ => "Ignore reported quota. A limit that stops a run still counts.",
        };
        if switch(ui, "Quota rerouting", effect, on) {
            router::availability::migrate(b);
            b["QuotaRerouting"] = json!(!on);
        }
        ui.separator();
        // Without rerouting the level has no effect.
        if on {
            switch_level(ui, b, &switch);
            ui.separator();
        }
        if on {
            let soon = b["UseExpiringQuota"] == true;
            let effect = if soon {
                "Between equal accounts, one whose weekly quota resets within a day unused goes first."
            } else {
                "Equal accounts keep their order, also when quota is about to expire unused."
            };
            if switch(ui, "Use quota before it expires", effect, soon) {
                b["UseExpiringQuota"] = json!(!soon);
            }
            ui.separator();
        }
        let rot_loop = b["RotationLoop"] == true;
        let rot_effect = if rot_loop {
            "When every account is out of quota, the request waits and continues once one resets."
        } else {
            "The request stops when every account is out of quota."
        };
        if switch(ui, "Wait for a reset", rot_effect, rot_loop) {
            b["RotationLoop"] = json!(!rot_loop);
        }
        ui.separator();
        let before_secs = b["RotationCheckSeconds"].as_u64().unwrap_or(15).clamp(5, 3600);
        let mut secs = before_secs;
        row(
            ui,
            "Limit check interval",
            "How often account limits are read again.",
            |ui| {
                ui.add_sized(
                    [96., 28.],
                    DragValue::new(&mut secs)
                        .speed(1.)
                        .range(5..=3600)
                        .suffix(" s"),
                )
                .on_hover_text("Check interval in seconds (5 to 3600).");
            },
        );
        if secs != before_secs {
            b["RotationCheckSeconds"] = json!(secs);
        }
        ui.separator();
        let on = b["AllowProviderChange"] == true;
        let effect = if on {
            "Tasks can move between ChatGPT, Antigravity, Claude and gateways.".to_owned()
        } else if b["AccountRouting"] == "Custom" {
            "A task stays with the provider of the first account in its list.".to_owned()
        } else {
            format!("Only {first} accounts are used, like the first account in priority.")
        };
        if switch(ui, "Provider change", &effect, on) {
            b["AllowProviderChange"] = json!(!on);
        }
    }

    /// T3 accounts that are not in priority yet, or that have something new to import.
    pub(super) fn available(&mut self, ui: &mut Ui, order: &V) {
        ui.add_space(6.);
        ui.horizontal(|ui| {
            ui.label(bold(ui, "Add accounts from T3", 16.));
            if ui
                .button("Scan again")
                .on_hover_text("Read the latest T3 provider metadata.")
                .clicked()
            {
                match providers::discover() {
                    Ok(p) => {
                        self.info(format!("Found {} enabled T3 accounts", p.len()));
                        self.providers = p;
                    }
                    Err(e) => self.error(e),
                }
            }
        });
        let mut shown = 0;
        for mut p in self.providers.clone() {
            let existing = rows(&self.b["Accounts"])
                .iter()
                .find(|a| a["Instance"] == p["Instance"]);
            let active = existing.is_some_and(|a| rows(order).contains(&a["Alias"]));
            let fresh = existing.map_or(0, |a| {
                providers::listed_models(&p)
                    .filter(|id| a["Models"].get(id).is_none())
                    .count()
            });
            let renamed = existing.is_some_and(|a| a["Label"] != p["Label"]);
            if active && fresh == 0 && !renamed {
                continue;
            }
            shown += 1;
            let listed = providers::listed_models(&p).count();
            let template = providers::has_template(&self.b, &p);
            let manual = existing.is_none() && !template && listed == 0;
            let detail = if active && fresh > 0 {
                format!("{fresh} new models listed in T3")
            } else if active {
                "Renamed in T3".into()
            } else if manual {
                "T3 lists no models for this account yet. Type one model ID from T3's model picker."
                    .into()
            } else if existing.is_some() {
                "Saved earlier. Its models and overrides are kept.".into()
            } else if template {
                format!(
                    "Uses the same models as your other {} accounts",
                    provider(s(&p["Driver"])).0
                )
            } else {
                format!("{listed} models found in T3. Each kind of task gets one when you add the account.")
            };
            ui.push_id(s(&p["Instance"]).to_owned(), |ui| {
                card()
                    .inner_margin(Margin::symmetric(12, 10))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.strong(s(&p["Label"])).on_hover_text(s(&p["Instance"]));
                            badge(ui, &p, s(&p["Label"]));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                let typed = self
                                    .manual_models
                                    .get(s(&p["Instance"]))
                                    .is_some_and(|v| !v.trim().is_empty());
                                let add = ui
                                    .add_enabled(
                                        !manual || typed,
                                        highlight(if active {
                                            "Update"
                                        } else {
                                            "Add to priority"
                                        }),
                                    )
                                    .on_disabled_hover_text("Type a model ID first.")
                                    .clicked();
                                if manual {
                                    let text = self
                                        .manual_models
                                        .entry(s(&p["Instance"]).to_owned())
                                        .or_default();
                                    ui.add(input(text, "Model ID").desired_width(220.));
                                    if add {
                                        p["CustomModels"] = json!([text.trim()]);
                                    }
                                }
                                if add {
                                    match providers::add_priority(&mut self.b, &self.r, &p) {
                                        Ok(()) => {
                                            self.manual_models.remove(s(&p["Instance"]));
                                            self.info(format!(
                                                "{} {}{}. Save changes to use it for new tasks.",
                                                if active { "Updated" } else { "Added" },
                                                s(&p["Label"]),
                                                if listed > 0 { format!(" with {listed} models") } else { String::new() }
                                            ));
                                        }
                                        Err(e) => self.error(e),
                                    }
                                }
                            });
                        });
                        small(ui, detail);
                    });
            });
        }
        // Saved accounts that T3 no longer lists can still be returned to priority.
        for a in rows(&self.b["Accounts"].clone()) {
            if rows(order).contains(&a["Alias"])
                || rows(&self.b["AccountOrder"]).contains(&a["Alias"])
                || self
                    .providers
                    .iter()
                    .any(|p| p["Instance"] == a["Instance"])
            {
                continue;
            }
            shown += 1;
            card()
                .inner_margin(Margin::symmetric(12, 10))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.strong(s(&a["Label"])).on_hover_text(s(&a["Instance"]));
                        ui.colored_label(look().gold, "Offline")
                            .on_hover_text("No matching enabled T3 instance");
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui.button("Add to priority").clicked() {
                                self.b["AccountOrder"]
                                    .as_array_mut()
                                    .unwrap()
                                    .push(a["Alias"].clone());
                            }
                        });
                    });
                });
        }
        if shown == 0 {
            small(
                ui,
                if self.providers.is_empty() {
                    "No enabled T3 accounts found. Enable one in T3 Code under Settings, Providers."
                        .to_owned()
                } else {
                    format!(
                        "All {} enabled T3 accounts are in priority.",
                        self.providers.len()
                    )
                },
            );
        }
    }
}
