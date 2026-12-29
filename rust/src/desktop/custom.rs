//! The Custom table in Models: the user's own account order, models and effort
//! for each task class.
use super::*;

/// How much priority an account has where no order is saved for a class.
fn tier(account: &V) -> usize {
    match account["Priority"].as_str() {
        Some("High") => 0,
        Some("Low") => 2,
        _ => 1,
    }
}

impl App {
    /// Accounts for a class, the first with the most priority. Matches dispatch.
    fn class_order(&self, class: &str) -> Vec<String> {
        let saved = rows(&self.b["ClassOrder"][class]);
        let account = |alias: &V| rows(&self.b["Accounts"]).iter().find(|a| a["Alias"] == *alias);
        let mut order: Vec<&V> = rows(&self.b["AccountOrder"]).iter().collect();
        order.sort_by_key(|alias| {
            (
                saved.iter().position(|a| a == *alias).unwrap_or(usize::MAX),
                account(alias).map_or(1, tier),
            )
        });
        order.into_iter().map(|a| s(a).to_owned()).collect()
    }

    pub(super) fn custom(&mut self, ui: &mut Ui) {
        let classes: Vec<String> =
            rows(&self.r["Profiles"]).iter().map(|p| s(&p["Name"]).to_owned()).collect();
        if !classes.contains(&self.selected_profile) {
            self.selected_profile = classes[0].clone();
        }
        let in_use = |b: &V, key: &str| b[key] == "Custom";
        let fixed = self.b["ModelRouting"] == false;
        let parts = [
            ("AccountRouting", "order", in_use(&self.b, "AccountRouting")),
            ("ModelPreset", "models", in_use(&self.b, "ModelPreset") || fixed),
            ("EffortPreset", "effort", in_use(&self.b, "EffortPreset") || fixed),
        ];
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                small(ui, "Kind of task");
                for name in &classes {
                    ui.selectable_value(&mut self.selected_profile, name.clone(), name);
                }
            });
            ui.separator();
            Frame::new()
                .fill(look().accent.gamma_multiply(0.09))
                .corner_radius(round(8))
                .inner_margin(Margin::symmetric(11, 7))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new("Tip").color(look().accent).strong());
                        ui.label("Accounts at the top have more priority. Drag a row, or use its arrows, to move it.");
                    });
                });
            let unused: Vec<_> = parts.iter().filter(|p| !p.2).collect();
            if !unused.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    let list = match unused.as_slice() {
                        [first, second, third] => {
                            format!("{}, {} and {}", first.1, second.1, third.1)
                        }
                        few => few.iter().map(|p| p.1).collect::<Vec<_>>().join(" and "),
                    };
                    small(ui, format!("Not in use yet: {list}. Editing a row turns that part on."));
                    if ui
                        .button("Use all of Custom")
                        .on_hover_text("Use this order, these models and this effort for every task.")
                        .clicked()
                    {
                        for (key, ..) in parts {
                            self.b[key] = json!("Custom");
                        }
                    }
                });
            }
            let class = self.selected_profile.clone();
            self.custom_rows(ui, &class);
        });
    }

    fn custom_rows(&mut self, ui: &mut Ui, class: &str) {
        let order = self.class_order(class);
        let preview = engine::preset_preview(&self.b, &self.r, class).unwrap_or_default();
        let choices = engine::class_choices(&self.b, &self.r, class).unwrap_or_default();
        let mut mv = None;
        for (i, alias) in order.iter().enumerate() {
            let Some(found) =
                rows(&self.b["Accounts"]).iter().position(|a| a["Alias"] == alias.as_str())
            else {
                continue;
            };
            let account = &self.b["Accounts"][found];
            let (current_model, current_effort) = choices.get(alias).cloned().unwrap_or_default();
            let catalog = account["Models"].clone();
            let mut model = json!(current_model);
            let mut effort = json!(current_effort);
            let row = Frame::new()
                .fill(if i == 0 { look().soft } else { look().bg })
                .corner_radius(round(9))
                .stroke(Stroke::new(
                    1_f32,
                    if i == 0 { look().edge } else { look().line },
                ))
                .inner_margin(Margin::symmetric(10, 7))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.dnd_drag_source(Id::new(("custom", class, alias)), i, grip);
                        ui.label(
                            RichText::new((i + 1).to_string())
                                .size(15.)
                                .color(if i == 0 { look().accent } else { look().dim }),
                        )
                        .on_hover_text("1 has the most priority.");
                        ui.allocate_ui_with_layout(
                            vec2(170., 36.),
                            Layout::top_down(Align::Min),
                            |ui| {
                                ui.set_width(170.);
                                ui.spacing_mut().item_spacing.y = 1.;
                                ui.add(
                                    Label::new(RichText::new(s(&account["Label"])).strong())
                                        .truncate(),
                                );
                                let vendor = match family(account) {
                                    "gateway" => "Gateway",
                                    _ => provider(s(&account["Driver"])).0,
                                };
                                let own = format!("{current_model} · {current_effort}");
                                let limited = self.limited.contains(alias);
                                let (text, color) = match preview.get(alias) {
                                    _ if limited => ("Out of quota".to_owned(), look().gold),
                                    Some(now) if *now != own => {
                                        let (id, effort) = now.split_once(" · ").unwrap_or((now, ""));
                                        (format!("Runs {} · {effort}", model_name(&self.names, id)), look().accent)
                                    }
                                    _ => (vendor.to_owned(), look().dim),
                                };
                                ui.add(
                                    Label::new(RichText::new(&text).size(12.).color(color))
                                        .truncate(),
                                )
                                .on_hover_text(preview.get(alias).map_or_else(
                                    || vendor.to_owned(),
                                    |now| format!("{vendor}\nRuns now: {now}"),
                                ));
                            },
                        );
                        let known = catalog.as_object().is_some_and(|m| m.contains_key(&current_model));
                        if !known {
                            model = json!("");
                        }
                        let before = model.clone();
                        if let Some(picked) = model_menu(
                            ui,
                            ("class", alias),
                            s(&model),
                            catalog.as_object().into_iter().flat_map(|m| m.keys()),
                            &self.names,
                            account["DefaultModel"].as_str(),
                            210.,
                        ) {
                            model = json!(picked);
                        }
                        let levels = rows(&catalog[s(&model)]);
                        if model != before && !levels.contains(&effort) {
                            effort = engine::nearest_effort(levels, s(&effort));
                        }
                        if !levels.contains(&effort) {
                            effort = json!("Choose effort");
                        }
                        ui.add_enabled_ui(levels.len() > 1 || effort == "Choose effort", |ui| {
                            choose(
                                ui,
                                &format!("effort-{alias}"),
                                &mut effort,
                                levels.iter().map(s),
                                105.,
                            );
                        })
                        .response
                        .on_hover_text(if levels.iter().all(|l| l == "default") {
                            "This provider sets its own effort in T3."
                        } else {
                            "Reasoning effort. Default lets T3 choose the level."
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui
                                .add_enabled(i + 1 < order.len(), step_button("↓"))
                                .on_hover_text("Less priority")
                                .clicked()
                            {
                                mv = Some((i, i + 1));
                            }
                            if ui
                                .add_enabled(i > 0, step_button("↑"))
                                .on_hover_text("More priority")
                                .clicked()
                            {
                                mv = Some((i, i - 1));
                            }
                        });
                    });
                })
                .response;
            if let Some(from) = row.dnd_hover_payload::<usize>()
                && *from != i
            {
                // A row lands below the target when moving down, above it when moving up.
                let y = if *from < i { row.rect.bottom() + 3. } else { row.rect.top() - 3. };
                ui.painter().hline(row.rect.x_range(), y, Stroke::new(2_f32, look().accent));
            }
            if let Some(from) = row.dnd_release_payload::<usize>()
                && *from != i
            {
                mv = Some((*from, i));
            }
            let valid = rows(&catalog[s(&model)]).contains(&effort);
            let (new_model, new_effort) = (model != current_model, effort != current_effort);
            if valid && (new_model || new_effort) {
                engine::set_profile_override(
                    &mut self.b["Accounts"][found],
                    class,
                    Some((s(&model), s(&effort))),
                );
                // One model per account uses this table under any preset.
                if self.b["ModelRouting"] != false {
                    for (key, changed) in [("ModelPreset", new_model), ("EffortPreset", new_effort)] {
                        if changed {
                            self.b[key] = json!("Custom");
                        }
                    }
                }
            }
        }
        if let Some((from, to)) = mv {
            let mut list = json!(order);
            reorder(&mut list, from, to);
            self.b["ClassOrder"][class] = list;
            self.b["AccountRouting"] = json!("Custom");
        }
        let edited = self.b["ClassOrder"][class].is_array()
            || rows(&self.b["Accounts"]).iter().any(|a| a["ProfileOverrides"][class].is_object());
        ui.horizontal(|ui| {
            if edited
                && ui
                    .button(format!("Reset {class}"))
                    .on_hover_text("Go back to the built-in models and the order from Accounts.")
                    .clicked()
            {
                if let Some(saved) = self.b.get_mut("ClassOrder").and_then(V::as_object_mut) {
                    saved.remove(class);
                }
                for account in self.b["Accounts"].as_array_mut().into_iter().flatten() {
                    engine::set_profile_override(account, class, None);
                }
            }
            if self.b["ModelRouting"] == false && class != "Build" {
                small(ui, "Model routing is off, so every task uses the Build model.");
            }
        });
    }
}
