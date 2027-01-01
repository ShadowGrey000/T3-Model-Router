//! Questions and windows above the pages.
use super::*;

impl App {
    pub(super) fn dialogs(&mut self, ctx: &eg::Context) {
        if let Some(mut t) = self.editor.take() {
            let mut open = true;
            let mut change = None;
            let title = format!("Edit step {}", t["step"]);
            Window::new(title)
                .id(Id::new("edit task"))
                .open(&mut open)
                .collapsible(false)
                .resizable(false)
                .default_width(540.)
                .pivot(Align2::CENTER_CENTER)
                .default_pos(ctx.screen_rect().center())
                .show(ctx, |ui| {
                    ui.set_width(540.);
                    small(ui, "Goal");
                    let mut goal = s(&t["goal"]).to_string();
                    ScrollArea::vertical().max_height(220.).show(ui, |ui| {
                        ui.add(
                            TextEdit::multiline(&mut goal)
                                .desired_width(f32::INFINITY)
                                .margin(Margin::symmetric(9, 7)),
                        );
                    });
                    t["goal"] = goal.into();
                    let o = &mut t["overrides"];
                    for k in ["pin", "model", "effort"] {
                        if s(&o[k]).is_empty() {
                            o[k] = json!("auto")
                        }
                    }
                    // Offer only what the pinned account supports.
                    let pin = s(&t["overrides"]["pin"]).to_owned();
                    let mut catalog: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
                    for a in rows(&self.b["Accounts"]) {
                        if pin != "auto" && a["Alias"] != pin {
                            continue;
                        }
                        for (id, levels) in a["Models"].as_object().into_iter().flatten() {
                            catalog
                                .entry(id.clone())
                                .or_default()
                                .extend(rows(levels).iter().map(|l| s(l).to_owned()));
                        }
                    }
                    ui.add_space(4.);
                    Grid::new("edit fields")
                        .num_columns(3)
                        .spacing([12., 6.])
                        .show(ui, |ui| {
                            for name in ["Kind", "Task class", "State"] {
                                small(ui, name);
                            }
                            ui.end_row();
                            choose(
                                ui,
                                "kind",
                                &mut t["kind"],
                                rows(&self.r["RulesByKind"]).iter().map(|k| s(&k["Kind"])),
                                150.,
                            );
                            choose(
                                ui,
                                "profile",
                                &mut t["profile"],
                                rows(&self.r["Profiles"]).iter().map(|p| s(&p["Name"])),
                                190.,
                            );
                            choose(
                                ui,
                                "state",
                                &mut t["state"],
                                ["Ready", "Review", "Done", "Skipped"],
                                120.,
                            );
                            ui.end_row();
                            for name in ["Account", "Model", "Effort"] {
                                small(ui, name);
                            }
                            ui.end_row();
                            let o = &mut t["overrides"];
                            choose(
                                ui,
                                "pin",
                                &mut o["pin"],
                                std::iter::once("auto").chain(rows(&self.m["Order"]).iter().map(s)),
                                150.,
                            );
                            choose(
                                ui,
                                "model",
                                &mut o["model"],
                                std::iter::once("auto").chain(catalog.keys().map(String::as_str)),
                                190.,
                            );
                            let model = s(&o["model"]).to_owned();
                            let levels: BTreeSet<&str> = catalog
                                .iter()
                                .filter(|(id, _)| model == "auto" || **id == model)
                                .flat_map(|(_, levels)| levels.iter().map(String::as_str))
                                .collect();
                            let known = [
                                "default", "low", "medium", "high", "xhigh", "max", "ultra",
                                "persistent", "ultrathink",
                            ];
                            if !levels.contains(s(&o["effort"])) {
                                o["effort"] = json!("auto");
                            }
                            choose(
                                ui,
                                "effort",
                                &mut o["effort"],
                                std::iter::once("auto")
                                    .chain(known.into_iter().filter(|l| levels.contains(l))),
                                120.,
                            );
                            ui.end_row();
                        });
                    // A new pin or model can make the old choices impossible.
                    if s(&t["overrides"]["pin"]) != pin {
                        t["overrides"]["model"] = json!("auto");
                        t["overrides"]["effort"] = json!("auto");
                    }
                    small(
                        ui,
                        "Auto follows account priority and the task class. Choosing an account turns off fallback for this step.",
                    );
                    ui.add_space(4.);
                    ui.horizontal(|ui| {
                        if ui
                            .add(highlight("Save task"))
                            .on_hover_text("Apply this task’s edits and routing overrides.")
                            .clicked()
                        {
                            change = Some((
                                "router_override",
                                json!({"step":t["step"],"goal":t["goal"],"state":t["state"],"kind":t["kind"],"profile":t["profile"],"pin":t["overrides"]["pin"],"model":t["overrides"]["model"],"effort":t["overrides"]["effort"]}),
                            ))
                        }
                        if self.view["routingMode"] != "Prompt"
                            && ui
                                .add_enabled(
                                    rows(&self.view["tasks"]).len() > 1,
                                    Button::new("Remove task"),
                                )
                                .on_hover_text("Remove this task from the saved plan.")
                                .on_disabled_hover_text("A mission keeps at least one task.")
                                .clicked()
                        {
                            change = Some((
                                "router_task_edit",
                                json!({"action":"remove","step":t["step"]}),
                            ))
                        }
                    });
                });
            if let Some((tool, args)) = change {
                self.apply(tool, args);
                open = !self.ok
            }
            if open {
                self.editor = Some(t)
            }
        }
        if let Some(t) = self.preview.as_mut() {
            let mut open = true;
            Window::new("Dry run   /   no messages sent")
                .open(&mut open)
                .default_size([760., 500.])
                .show(ctx, |ui| {
                    ScrollArea::both().show(ui, |ui| {
                        ui.monospace(t.as_str());
                    });
                });
            if !open {
                self.preview = None
            }
        }
        if let Some(action) = self.confirm.clone() {
            let modal = Modal::new(Id::new("confirm")).show(ctx, |ui| {
                ui.label(bold(ui, "Send work to T3?", 18.));
                ui.label(format!("{action}    /    {}", s(&self.m["ThreadId"])));
                ui.label("The attached thread may switch models and use provider quota.");
                ui.horizontal(|ui| {
                    if ui.add(highlight("Continue")).clicked() {
                        self.confirm = None;
                        self.start(action)
                    }
                    if ui.button("Cancel").clicked() {
                        self.confirm = None;
                    }
                });
            });
            if modal.should_close() {
                self.confirm = None;
            }
        }
        self.health_window(ctx);
        if self.closing {
            let modal = Modal::new(Id::new("closing")).show(ctx, |ui| {
                ui.set_width(330.);
                ui.label(bold(ui, "Save your changes?", 18.));
                ui.label("Your edits to accounts, models or workflows are not saved yet.");
                ui.add_space(6.);
                ui.horizontal(|ui| {
                    if ui.add(highlight("Save and close")).clicked() {
                        self.save();
                        self.closing = false;
                        if !self.dirty() {
                            ctx.send_viewport_cmd(ViewportCommand::Close);
                        }
                    }
                    if ui.button("Discard").clicked() {
                        (self.b, self.r) = self.original.clone();
                        self.closing = false;
                        ctx.send_viewport_cmd(ViewportCommand::Close);
                    }
                    if ui.button("Keep editing").clicked() {
                        self.closing = false;
                        router::tray::set_quitting(false);
                    }
                });
            });
            if modal.should_close() {
                self.closing = false;
                router::tray::set_quitting(false);
            }
        }
        if let Some((text, tx)) = self.question.clone() {
            let mut answer = None;
            let modal = Modal::new(Id::new("ask")).show(ctx, |ui| {
                ui.set_width(380.);
                ui.add(Label::new(text).wrap());
                ui.add_space(6.);
                ui.horizontal(|ui| {
                    if ui.add(highlight("Continue")).clicked() {
                        answer = Some(true);
                    }
                    if ui.button("Stop").clicked() {
                        answer = Some(false);
                    }
                });
            });
            if modal.should_close() {
                answer = answer.or(Some(false));
            }
            if let Some(answer) = answer {
                let _ = tx.send(answer);
                self.question = None;
            }
        }
    }

    pub(super) fn health_window(&mut self, ctx: &eg::Context) {
        let mut open = self.show_health;
        Window::new("Installation check")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(480.)
            .pivot(Align2::CENTER_CENTER)
            .default_pos(ctx.screen_rect().center())
            .show(ctx, |ui| {
                ui.set_width(480.);
                for check in &self.health {
                    let (mark, color) = match check.state {
                        State::Ok => ("✔", look().accent),
                        State::Note => ("●", look().violet),
                        State::Problem => ("!", look().gold),
                    };
                    ui.horizontal_top(|ui| {
                        ui.allocate_ui(vec2(16., 20.), |ui| ui.colored_label(color, mark));
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 2.;
                            ui.label(bold(ui, check.name, 14.));
                            ui.add(Label::new(RichText::new(&check.detail).color(look().dim).size(12.5)).wrap());
                            if !check.fix.is_empty() {
                                ui.add(Label::new(RichText::new(check.fix).color(color).size(12.5)).wrap());
                            }
                        });
                    });
                    ui.add_space(4.);
                }
                ui.horizontal(|ui| {
                    if ui.add_enabled(!self.checking, Button::new("Check again")).clicked() {
                        self.check_health();
                    }
                    if self.checking {
                        ui.spinner();
                    }
                });
            });
        self.show_health = open;
    }
}
