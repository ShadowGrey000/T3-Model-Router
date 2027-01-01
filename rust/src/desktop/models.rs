//! The Models page: presets, profiles, classes and tool thinking.
use super::*;

pub(super) fn model_choices(
    current: engine::ModelPreset,
) -> Vec<(engine::ModelPreset, &'static str, &'static str)> {
    // Medium moves effort only, which the effort preset now covers.
    engine::ModelPreset::ALL
        .into_iter()
        .filter(|p| *p != engine::ModelPreset::Medium || *p == current)
        .map(|p| (p, p.label(), p.hint(true)))
        .collect()
}
pub(super) fn effort_choices() -> Vec<(engine::EffortPreset, &'static str, &'static str)> {
    engine::EffortPreset::ALL.map(|p| (p, p.label(), p.hint())).into()
}
/// Model and effort presets. They apply to every task class.
pub(super) fn presets(ui: &mut Ui, b: &mut V) {
    let current: engine::ModelPreset =
        serde_json::from_value(b["ModelPreset"].clone()).unwrap_or_default();
    let mut model = current;
    ui.label(bold(ui, "Model preset", 14.));
    small(ui, current.hint(true));
    if segmented(ui, &mut model, &model_choices(current)) {
        b["ModelPreset"] = json!(model);
    }
    ui.add_space(4.);
    ui.separator();
    let mut effort: engine::EffortPreset =
        serde_json::from_value(b["EffortPreset"].clone()).unwrap_or_default();
    ui.label(bold(ui, "Effort preset", 14.));
    small(ui, effort.hint());
    if segmented(ui, &mut effort, &effort_choices()) {
        b["EffortPreset"] = json!(effort);
    }
}
/// Provider group for a saved account, as the engine names it.
pub(super) fn family(account: &V) -> &str {
    engine::provider_family(
        s(&account["Driver"]),
        account["Models"].as_object().into_iter().flat_map(|m| m.keys()).map(String::as_str),
    )
}

impl App {
    pub(super) fn profile_bar(&mut self, ui: &mut Ui) {
        let tab = usize::from(self.page == MISSION);
        let (kind, title, help) = (
                profiles::Kind::Mission,
                "Workflow",
                if profiles::steps(&self.b).is_some() {
                    "This script runs in the saved order for each new request."
                } else { match profiles::style(&self.b, &self.r) {
                    "Fast"=>"Small changes with fewer steps. Skips the initial inspection.",
                    "Advanced"=>"Complex work with deeper inspection and verification.",
                    "Debugging"=>"Investigate a problem, make a fix and check the result.",
                    "Design"=>"Plan interfaces and reason through design and writing tasks.",
                    _=>"Switching workflows rebuilds untouched plans. Edited or started tasks are kept.",
                }},
        );
        let current = kind.active(&self.original.0).to_owned();
        let dirty = self.b != self.original.0 || self.r != self.original.1;
        let mut selected = current.clone();
        let mut result = None;
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            let locked = dirty || self.busy;
            ui.horizontal_wrapped(|ui| {
                ui.strong(title);
                ui.add_enabled_ui(!locked, |ui| {
                    combo(("profile", tab))
                        .width(185.)
                        .selected_text(&current)
                        .show_ui(ui, |ui| {
                            for name in kind.names(&self.original.0) {
                                ui.selectable_value(&mut selected, name.clone(), name);
                            }
                        });
                    self.profile_buttons(ui, tab, kind, &current, &mut result);
                });
            });
            if let Some((_, rename)) = self.naming_profile.filter(|(t, _)| *t == tab && !locked) {
                ui.horizontal_wrapped(|ui| {
                    let name = ui.add(
                        input(&mut self.new_profile[tab], "Name")
                            .desired_width(185.)
                            .char_limit(32),
                    );
                    let ready = !self.new_profile[tab].trim().is_empty();
                    let enter = name.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                    if ui
                        .add_enabled(ready, highlight(if rename { "Rename" } else { "Save copy" }))
                        .clicked()
                        || (ready && enter)
                    {
                        let name = &self.new_profile[tab];
                        result = Some(if rename {
                            kind.rename(&self.db, &self.original, name)
                        } else {
                            kind.create(&self.db, &self.original, name)
                        });
                    }
                    if ui.button("Cancel").clicked() {
                        self.naming_profile = None;
                    }
                });
            }
            if dirty {
                small(ui, "Save or discard your edits before switching profiles.");
            } else {
                small(ui, help);
            }
        });
        if selected != current {
            result = Some(kind.switch_desktop(&self.db, &self.original, Some(&selected), &self.m));
        }
        match result {
            Some(Ok(())) => {
                self.new_profile[tab].clear();
                self.removing_profile = None;
                self.naming_profile = None;
                self.info(format!("{title} · {}", kind.active(&self.original.0)));
            }
            Some(Err(e)) => self.error(e),
            None => {}
        }
        ui.add_space(6.);
    }

    /// New, Rename and Remove beside a profile picker.
    pub(super) fn profile_buttons(
        &mut self,
        ui: &mut Ui,
        tab: usize,
        kind: profiles::Kind,
        current: &str,
        result: &mut Option<Result<()>>,
    ) {
        if ui
            .button("New")
            .on_hover_text("Save a copy of this profile under a new name.")
            .clicked()
        {
            self.naming_profile = Some((tab, false));
            self.new_profile[tab].clear();
            self.removing_profile = None;
        }
        if current == profiles::DEFAULT {
            return;
        }
        if ui
            .button("Rename")
            .on_hover_text("Change this profile's name. Its settings stay the same.")
            .clicked()
        {
            self.naming_profile = Some((tab, true));
            self.new_profile[tab] = current.to_owned();
            self.removing_profile = None;
        }
        if self.removing_profile.as_ref() == Some(&(tab, current.to_owned())) {
            if ui
                .add(Button::new(RichText::new("Confirm remove").color(look().red)))
                .clicked()
            {
                *result = Some(kind.switch_desktop(&self.db, &self.original, None, &self.m));
            }
            if ui.button("Keep").clicked() {
                self.removing_profile = None;
            }
        } else if ui
            .button("Remove")
            .on_hover_text("Remove this profile and return to Default.")
            .clicked()
        {
            self.removing_profile = Some((tab, current.to_owned()));
            self.naming_profile = None;
        }
    }

    pub(super) fn profiles(&mut self, ui: &mut Ui) {
        self.thinking(ui);
        ui.add_space(4.);
        self.ai_picker(ui);
        ui.add_space(4.);
        let on = self.b["ModelRouting"] != false;
        let effect = if on {
            "Each task gets a model and effort that suit it."
        } else {
            "Every task uses its account's Build model and effort. Presets are off."
        };
        if master(ui, "Model routing", effect, on) {
            self.b["ModelRouting"] = json!(!on);
        }
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.add_enabled_ui(on, |ui| presets(ui, &mut self.b));
        });
        ui.add_space(4.);
        segmented(ui, &mut self.model_view, &[
            (ModelView::All, "All classes", "What every account runs for each task class."),
            (ModelView::Custom, "Custom", "Your own account order, models and effort for each task class."),
        ]);
        ui.add_space(2.);
        match self.model_view {
            ModelView::All => self.all_classes(ui),
            ModelView::Custom => self.custom(ui),
        }
        for (name, accounts) in engine::preset_table(&self.b, &self.r).unwrap_or_default() {
            let missing = rows(&self.b["AccountOrder"])
                .iter()
                .map(s)
                .filter(|alias| !accounts.contains_key(*alias))
                .map(|alias| self.label(alias))
                .collect::<Vec<_>>();
            if !missing.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    ui.colored_label(
                        look().gold,
                        format!("{name} has no model on {}", missing.join(", ")),
                    );
                    if ui.small_button(format!("Set {name}")).clicked() {
                        self.selected_profile = name.clone();
                        self.model_view = ModelView::Custom;
                    }
                });
            }
        }
    }

    /// The chat AI, not the table, makes the first choice for each task.
    pub(super) fn suggested(&self) -> bool {
        self.b["ModelRouting"] != false
            && (self.b["ModelPreset"] == "Auto" || self.b["EffortPreset"] == "Auto")
    }

    /// The final model and effort of every account and class, after presets.
    pub(super) fn all_classes(&mut self, ui: &mut Ui) {
        let table = match engine::preset_table(&self.b, &self.r) {
            Ok(table) => table,
            Err(e) => {
                ui.colored_label(look().gold, format!("{e:#}"));
                return;
            }
        };
        let mut open = None;
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            let gap = 10.;
            let name = 128.;
            let cell = ((ui.available_width() - name) / table.len() as f32 - gap).max(84.);
            let text = |ui: &mut Ui, text: RichText| {
                ui.add(Label::new(text).truncate().selectable(false));
            };
            Grid::new("all classes").spacing([gap, 12.]).show(ui, |ui| {
                small(ui, "Account");
                for (class, _) in &table {
                    small(ui, class);
                }
                ui.end_row();
                for alias in rows(&self.b["AccountOrder"]).iter().map(s) {
                    ui.vertical(|ui| {
                        ui.set_width(name);
                        ui.spacing_mut().item_spacing.y = 1.;
                        text(ui, RichText::new(self.label(alias)).strong());
                        let driver = rows(&self.b["Accounts"])
                            .iter()
                            .find(|a| a["Alias"] == alias)
                            .map_or("", |a| match family(a) {
                                "gateway" => "Gateway",
                                _ => provider(s(&a["Driver"])).0,
                            });
                        text(ui, RichText::new(driver).size(12.).color(look().dim));
                    });
                    for (class, accounts) in &table {
                        let response = ui
                            .vertical(|ui| {
                                ui.set_width(cell);
                                ui.spacing_mut().item_spacing.y = 1.;
                                let Some(target) = accounts.get(alias) else {
                                    text(ui, RichText::new("Not available").size(12.).color(look().gold));
                                    return;
                                };
                                let color = |changed, usual| if changed { look().accent } else { usual };
                                let model = model_name(&self.names, &target.model);
                                text(ui, RichText::new(model).size(12.5).color(color(target.model_changed, look().text)));
                                text(ui, RichText::new(caption(&target.effort)).size(12.).color(color(target.effort_changed, look().dim)));
                            })
                            .response
                            .interact(Sense::click())
                            .on_hover_cursor(CursorIcon::PointingHand)
                            .on_hover_text(accounts.get(alias).map_or_else(
                                || format!("Choose a model for {class}"),
                                |t| format!("{} · {}\nClick to change {class}", t.model, caption(&t.effort)),
                            ));
                        if response.clicked() {
                            open = Some(class.clone());
                        }
                    }
                    ui.end_row();
                }
            });
        });
        small(
            ui,
            if self.b["ModelRouting"] == false {
                "Model routing is off, so every class uses the Build model."
            } else if self.suggested() {
                "Chat AI reads this as a guide and can pick differently. The accent color shows what a preset changed."
            } else {
                "The accent color shows what a preset changed. Click a model to change it."
            },
        );
        if let Some(class) = open {
            self.selected_profile = class;
            self.model_view = ModelView::Custom;
        }
    }

    pub(super) fn thinking(&mut self, ui: &mut Ui) {
        let accounts: Vec<_> = rows(&self.b["Accounts"])
            .iter()
            .filter(|a| rows(&self.b["AccountOrder"]).contains(&a["Alias"]))
            .cloned()
            .collect();
        let mut alias = s(&self.b["ToolThinking"]["Account"]).to_owned();
        let shown = if alias.is_empty() { "Automatic".to_owned() } else { self.label(&alias) };
        let frame = card()
            .fill(look().bg.lerp_to_gamma(look().violet, 0.1))
            .stroke(Stroke::new(1_f32, look().violet.gamma_multiply(0.6)));
        frame.show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(bold(ui, "Tool thinking", 16.));
                pill(ui, "Separate thinking runs", look().violet);
            });
            small(ui, "The account and model used when a task thinks in its own run. Planning still starts in your chat.");
            ui.horizontal_wrapped(|ui| {
                combo("thinking-account")
                    .width(190.)
                    .selected_text(&shown)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut alias, String::new(), "Automatic");
                        for account in &accounts {
                            ui.selectable_value(&mut alias, s(&account["Alias"]).to_owned(), s(&account["Label"]));
                        }
                    })
                    .response
                    .on_hover_text("Choose an account from routing priority. Automatic uses ordinary Reason routing.");
                if let Some(account) = accounts.iter().find(|a| a["Alias"] == alias) {
                    let models = account["Models"].as_object().expect("validated account");
                    let mut model = s(&self.b["ToolThinking"]["Model"]).to_owned();
                    if self.b["ToolThinking"]["Account"] != alias || !models.contains_key(&model) {
                        model = models.keys().next().cloned().unwrap_or_default();
                    }
                    let usual = account["DefaultModel"].as_str();
                    if let Some(picked) =
                        model_menu(ui, "thinking", &model, models.keys(), &self.names, usual, 230.)
                    {
                        model = picked;
                    }
                    self.b["ToolThinking"] = json!({"Account":alias,"Model":model});
                } else if alias.is_empty() {
                    self.b.as_object_mut().expect("valid bindings").remove("ToolThinking");
                }
            });
        });
    }
}
