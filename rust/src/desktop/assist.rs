//! What the chat AI does for the user: picking models and improving prompts.
use super::*;
use router::engine::{Favor, Style};

/// The prompt improved on request in the app, apart from the automatic step.
#[derive(Default)]
pub struct Enhancer {
    pub busy: bool,
    /// Only needed when this installation has no configured T3 project.
    project: String,
    /// The text it was made from, the improved text and who wrote it.
    pub result: Option<(String, String, String)>,
    /// The target and T3 chat of the last run. The next one continues there.
    chat: Option<(String, String)>,
}

/// A rounded button that stays lit while its option is on.
fn chip(ui: &mut Ui, label: &str, on: bool, hint: &str) -> bool {
    let button = Button::new(RichText::new(label).color(if on { look().text } else { look().dim }))
        .fill(if on { look().deep } else { look().raised.gamma_multiply(0.7) })
        .stroke(Stroke::new(1_f32, if on { look().accent.gamma_multiply(0.7) } else { look().line }))
        .corner_radius(round(14));
    let response = ui.add(button);
    response.widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, true, on, label));
    response.on_hover_text(hint).clicked()
}

/// What a line of settings is about, in a column of its own.
fn name(ui: &mut Ui, width: f32, text: &str) {
    ui.allocate_ui_with_layout(vec2(width, 30.), Layout::left_to_right(Align::Center), |ui| {
        ui.set_min_width(width);
        ui.add(Label::new(RichText::new(text).color(look().dim)).truncate());
    });
}

/// The user's own words for the AI. Written only on an edit, because indexing a
/// missing setting mutably would add an empty one.
fn guidance(ui: &mut Ui, settings: &mut V, group: &str, hint: &str) {
    let mut text = s(&(&*settings)[group]["Notes"]).to_owned();
    let width = ui.available_width() - 4.;
    if ui.add(input(&mut text, hint).desired_width(width).char_limit(600)).changed() {
        settings[group]["Notes"] = json!(text);
    }
}

/// Save one prompt improvement choice. An empty value equals a missing one.
fn set_choice(bindings: &mut V, key: &str, value: &str) {
    let saved = bindings.get("Enhance").and_then(|e| e.get(key));
    if s(saved.unwrap_or(&V::Null)) != value {
        bindings["Enhance"][key] = json!(value);
    }
}

impl App {
    /// Which parts the chat AI picks, and what it goes by.
    pub(super) fn ai_picker(&mut self, ui: &mut Ui) {
        let models = self.b["ModelRouting"] != false;
        let parts = [
            ("AccountRouting", "Ai", "Account", "Pick the account for each task.", true),
            ("ModelPreset", "Auto", "Model", "Pick the model for each task.", models),
            ("EffortPreset", "Auto", "Effort", "Pick how deeply each task is thought through.", models),
        ];
        let on = |b: &V| parts.iter().any(|(key, ai, .., open)| *open && b[*key] == *ai);
        let active = on(&self.b);
        card()
            .stroke(Stroke::new(1_f32, if active { look().violet.gamma_multiply(0.6) } else { look().line }))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                let effect = if active {
                    "Your chat's AI reads each prompt and picks what fits. Choose what it decides and what matters most."
                } else {
                    "Let your chat's AI read each prompt and pick what fits. Your presets below decide until then."
                };
                let clicked = row(ui, "AI model picker", effect, |ui| {
                    let clicked = toggle(ui, active, "AI model picker");
                    pill(ui, if active { "On" } else { "Off" }, if active { look().violet } else { look().dim });
                    clicked
                });
                if clicked {
                    for (key, ai, .., open) in parts {
                        if active {
                            self.leave_ai(key, ai);
                        } else if open && key != "AccountRouting" {
                            self.b[key] = json!(ai);
                        }
                    }
                    if !active && !models {
                        self.b["AccountRouting"] = json!("Ai");
                    }
                }
                if !active {
                    return;
                }
                ui.separator();
                ui.horizontal_wrapped(|ui| {
                    name(ui, 110., "AI decides");
                    for (key, ai, label, hint, open) in parts {
                        let used = self.b[key] == ai;
                        ui.add_enabled_ui(open, |ui| {
                            if chip(ui, label, used && open, hint) {
                                if used {
                                    self.leave_ai(key, ai);
                                } else {
                                    self.b[key] = json!(ai);
                                }
                            }
                        })
                        .response
                        .on_disabled_hover_text("Turn on Model routing first.");
                    }
                });
                let mut favor: Favor =
                    serde_json::from_value(self.b["AiPicker"]["Favor"].clone()).unwrap_or_default();
                ui.horizontal_wrapped(|ui| {
                    name(ui, 110., "What matters");
                    if segmented(ui, &mut favor, &Favor::ALL.map(|f| (f, f.label(), f.hint()))) {
                        self.b["AiPicker"]["Favor"] = json!(favor);
                    }
                    small(ui, favor.hint());
                });
                ui.horizontal(|ui| {
                    name(ui, 110., "Your guidance");
                    guidance(ui, &mut self.b, "AiPicker", "Optional. Example: use Claude for UI work and GPT for tests");
                });
                let learn = self.b["LearnFromResults"] != false;
                if row(ui, "Learn from results", if learn {
                    "The AI sees how often each model did well at each kind of task."
                } else {
                    "The AI picks without looking at past results."
                }, |ui| toggle(ui, learn, "Learn from results")) {
                    self.b["LearnFromResults"] = json!(!learn);
                }
                if models {
                    self.pickable_models(ui);
                }
            });
    }

    /// Hand one part back to the user's settings, as they were before.
    fn leave_ai(&mut self, key: &str, ai: &str) {
        if self.b[key] != ai {
            return;
        }
        let saved = &self.original.0[key];
        self.b[key] = match saved.as_str() {
            Some(value) if value != ai => json!(value),
            _ if key == "AccountRouting" => json!("Off"),
            _ => json!("Default"),
        };
    }

    /// Every model the AI may pick from. A click turns one off or on.
    fn pickable_models(&mut self, ui: &mut Ui) {
        let order: Vec<String> = rows(&self.b["AccountOrder"]).iter().map(|a| s(a).to_owned()).collect();
        let accounts: Vec<V> = order
            .iter()
            .filter_map(|alias| rows(&self.b["Accounts"]).iter().find(|a| a["Alias"] == alias.as_str()))
            .cloned()
            .collect();
        let count = |a: &V| a["Models"].as_object().map_or(0, |m| m.len());
        let skip = self.b["AiPicker"]["Skip"].clone();
        let off = |alias: &V, id: &str| rows(&skip[s(alias)]).iter().any(|m| m == id);
        let all: usize = accounts.iter().map(count).sum();
        let used: usize = accounts
            .iter()
            .map(|a| a["Models"].as_object().map_or(0, |m| m.keys().filter(|id| !off(&a["Alias"], id)).count()))
            .sum();
        let title = if used == all {
            format!("AI can pick from all {all} models")
        } else {
            format!("AI can pick from {used} of {all} models")
        };
        CollapsingHeader::new(RichText::new(title).size(13.)).id_salt("pickable models").show(ui, |ui| {
            for account in &accounts {
                let alias = s(&account["Alias"]);
                let Some(models) = account["Models"].as_object() else { continue };
                ui.horizontal_top(|ui| {
                    name(ui, 150., &self.label(alias));
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(6., 6.);
                        let on = models.keys().filter(|id| !off(&account["Alias"], id)).count();
                        for id in models.keys() {
                            let allowed = !off(&account["Alias"], id);
                            let hint = if allowed && on == 1 {
                                "Keep at least one model on for each account.".to_owned()
                            } else if allowed {
                                format!("{id}\nClick to keep AI from picking it.")
                            } else {
                                format!("{id}\nOff. Click to let AI pick it.")
                            };
                            if chip(ui, &model_name(&self.names, id), allowed, &hint) && !(allowed && on == 1) {
                                let mut list: Vec<V> = rows(&self.b["AiPicker"]["Skip"][alias])
                                    .iter()
                                    .filter(|m| models.contains_key(s(m)) && *m != id.as_str())
                                    .cloned()
                                    .collect();
                                if allowed {
                                    list.push(json!(id));
                                }
                                self.b["AiPicker"]["Skip"][alias] = json!(list);
                            }
                        }
                    });
                });
            }
        });
    }

    /// Drawing the page must not edit the settings, so a choice that was never made is left out.
    fn set_enhance(&mut self, key: &str, value: &str) {
        set_choice(&mut self.b, key, value);
    }

    /// Whether and how the AI improves each prompt, with a trial on the example.
    pub(super) fn improve_settings(&mut self, ui: &mut Ui, sample: &str) {
        let on = self.b["Enhance"]["On"] == true;
        let effect = if on && self.b["RoutingMode"] == "Prompt" {
            "Chat AI rewrites each prompt before it runs. Only the new text is sent. Your own words stay saved with it."
        } else if on {
            "Chat AI rewrites each prompt before it runs. Your own words are kept, and they decide where the two differ."
        } else {
            "Your prompt is used exactly as you type it."
        };
        if map::switch(ui, "Improve prompts with AI", effect, on) {
            self.b["Enhance"]["On"] = json!(!on);
            if !on { self.b["Enhance"]["Manual"] = json!(false); }
        }
        let manual = self.b["Enhance"]["Manual"] == true;
        if map::switch(ui, "Enhance manually", "Show an Enhance prompt button in T3 Code. Improve only when you press it.", manual) {
            self.b["Enhance"]["Manual"] = json!(!manual);
            if !manual { self.b["Enhance"]["On"] = json!(false); }
        }
        let auto_accept = self.b["Enhance"]["AutoAccept"] == true;
        let accept_effect = if auto_accept {
            "Automatically accept and send the enhanced prompt without showing a confirmation in T3 Code."
        } else {
            "After AI enhances a prompt, T3 Code shows it so you can agree or disagree before sending."
        };
        if !manual && map::switch(ui, "Automatically accept enhanced prompts", accept_effect, auto_accept) {
            self.b["Enhance"]["AutoAccept"] = json!(!auto_accept);
        }
        let accounts: Vec<_> = rows(&self.b["Accounts"])
            .iter()
            .filter(|a| rows(&self.b["AccountOrder"]).contains(&a["Alias"]))
            .cloned()
            .collect();
        let mut alias = s(&self.b["Enhance"]["Account"]).to_owned();
        // Menus do not wrap by themselves, so each takes half of the card.
        let half = (ui.available_width() - 13.) / 2.;
        ui.horizontal(|ui| {
            combo("enhance-account").width(half)
                .selected_text(if alias.is_empty() { "Automatic".to_owned() } else { self.label(&alias) })
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut alias, String::new(), "Automatic account");
                    for account in &accounts {
                        ui.selectable_value(&mut alias, s(&account["Alias"]).to_owned(), s(&account["Label"]));
                    }
                });
            self.set_enhance("Account", &alias);
            if let Some(account) = accounts.iter().find(|a| a["Alias"] == alias)
                && let Some(models) = account["Models"].as_object() {
                    let mut model = s(&self.b["Enhance"]["Model"]).to_owned();
                    if !models.contains_key(&model) { model = models.keys().next().cloned().unwrap_or_default(); }
                    if let Some(picked) = model_menu(ui, "enhance", &model, models.keys(), &self.names,
                        account["DefaultModel"].as_str(), half) { model = picked; }
                    self.set_enhance("Model", &model);
                }
        });
        ui.horizontal(|ui| {
            if let Some(account) = accounts.iter().find(|a| a["Alias"] == alias) {
                if let Some(models) = account["Models"].as_object() {
                    let model = s(&self.b["Enhance"]["Model"]).to_owned();
                    let levels = rows(&models[&model]);
                    let mut effort = s(&self.b["Enhance"]["Effort"]).to_owned();
                    combo("enhance-effort").width(half)
                        .selected_text(if effort.is_empty() { "Automatic effort" } else { &effort })
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut effort, String::new(), "Automatic effort");
                            for level in levels { ui.selectable_value(&mut effort, s(level).to_owned(), s(level)); }
                        });
                    self.set_enhance("Effort", &effort);
                }
            } else {
                self.set_enhance("Model", "");
                self.set_enhance("Effort", "");
            }
        });
        let styles: Vec<Style> = rows(&self.b["Enhance"]["Styles"])
            .iter()
            .filter_map(|v| serde_json::from_value(v.clone()).ok())
            .collect();
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 6.;
            for style in Style::ALL {
                // With nothing chosen, clearer wording applies.
                let lit = styles.contains(&style) || styles.is_empty() && style == Style::Clear;
                if chip(ui, style.label(), lit, style.hint()) {
                    let mut next: Vec<Style> =
                        styles.iter().copied().filter(|s| *s != style && !style.excludes(*s)).collect();
                    if !lit {
                        next.push(style);
                    }
                    self.b["Enhance"]["Styles"] = json!(next);
                }
            }
        });
        guidance(ui, &mut self.b, "Enhance", "Optional. Example: always mention which files to touch");
        let configured = live::enhancer_project(&self.original.0);
        if configured.is_none() {
            small(ui, "Where should T3 open the Prompt enhancer chat?");
            let width = ui.available_width() - 4.;
            ui.add_enabled(!self.enhancer.busy, input(&mut self.enhancer.project, "T3 project folder or ID").desired_width(width));
        }
        let project = configured.unwrap_or(&self.enhancer.project).trim().to_owned();
        ui.horizontal_wrapped(|ui| {
            let label = if self.enhancer.busy { "Improving…" } else { "Improve this prompt now" };
            if ui
                .add_enabled(!self.enhancer.busy && !project.is_empty(), Button::new(label))
                .on_hover_text("Uses the prompt improvement account, model and effort. Uses that account's quota.")
                .clicked()
            {
                self.improve(project, sample.to_owned());
            }
            if self.enhancer.busy {
                ui.spinner();
            }
        });
        let Some((from, text, by)) = self.enhancer.result.clone() else { return };
        if from != sample {
            return;
        }
        Frame::new().fill(look().violet.gamma_multiply(0.1)).corner_radius(round(8)).inner_margin(10).show(ui, |ui| {
            ui.set_width(ui.available_width());
            small(ui, format!("Improved by {by}"));
            ScrollArea::vertical().id_salt("improved").max_height(150.).show(ui, |ui| {
                ui.add(Label::new(&text).wrap().selectable(true));
            });
            ui.horizontal(|ui| {
                if ui.button("Copy").clicked() {
                    ui.ctx().copy_text(text.clone());
                    self.info("Improved prompt copied");
                }
                if ui.button("Clear").clicked() {
                    self.enhancer.result = None;
                }
            });
        });
    }

    fn improve(&mut self, project: String, sample: String) {
        self.enhancer.busy = true;
        self.enhancer.result = None;
        self.info("Improving the prompt in T3");
        let instruction = engine::enhance_instruction(&self.b);
        let (db, tx, chat) = (self.db.clone(), self.tx.clone(), self.enhancer.chat.take());
        std::thread::spawn(move || {
            let result = live::improve(&db, &project, &sample, &instruction, chat).map(|mut v| {
                v["from"] = json!(sample);
                v
            });
            let _ = tx.send(Msg::Improved(result));
        });
    }

    pub(super) fn improved(&mut self, result: Result<V>) {
        self.enhancer.busy = false;
        match result {
            Ok(v) => {
                let by = format!("{} on {}", model_name(&self.names, s(&v["model"])), self.label(s(&v["account"])));
                self.enhancer.chat = Some((s(&v["key"]).to_owned(), s(&v["thread"]).to_owned()));
                self.enhancer.result = Some((s(&v["from"]).to_owned(), s(&v["text"]).to_owned(), by));
                self.info("Prompt improved");
            }
            Err(e) => self.error(e),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drawing_the_account_picker_leaves_untouched_settings_alone() {
        let mut fresh = json!({ "AutoRoute": false });
        let before = fresh.clone();
        for key in ["Account", "Model", "Effort"] {
            set_choice(&mut fresh, key, "");
        }
        assert_eq!(fresh, before);

        set_choice(&mut fresh, "Account", "work");
        assert_eq!(fresh["Enhance"]["Account"], "work");
        set_choice(&mut fresh, "Account", "");
        assert_eq!(fresh["Enhance"]["Account"], "");
    }
}
