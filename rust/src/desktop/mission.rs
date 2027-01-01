//! The Mission page, and the saved request with its steps.
use super::*;

/// An ordered script with the steps the selected workflow would add around one
/// change: enabled checks only, custom step prompts as goals, classes from the workflow.
pub(super) fn workflow_script(b: &V, r: &V) -> V {
    let style = profiles::style(b, r);
    let class = |kind: &str| {
        rows(&r["RulesByKind"])
            .iter()
            .find(|rule| rule["Kind"] == kind)
            .map_or("Build", |rule| s(&rule["Profile"]))
            .to_owned()
    };
    let step = |p: &engine::StepPrompt| {
        let custom = r["StepPrompts"][style][p.slot].as_str().map(str::trim).unwrap_or("");
        let goal = if custom.is_empty() { p.default } else { custom };
        // A script step always runs, so there is no matched risk term to insert.
        let goal = goal.replace("{risk} ", "").replace("{risk}", "");
        json!({"Kind":p.kind,"Profile":class(p.kind),"Goal":goal})
    };
    let prompts = engine::step_prompts(style);
    let enabled = |p: &&engine::StepPrompt| r[p.switch] == true && p.slot != "Fix";
    let mut steps: Vec<V> = prompts
        .iter()
        .filter(enabled)
        .filter(|p| matches!(p.slot, "Inspect" | "Plan"))
        .map(step)
        .collect();
    steps.push(json!({"Kind":"Change","Profile":class("Change"),
        "Goal":"Implement the requested changes within the user's constraints."}));
    steps.extend(
        prompts
            .iter()
            .filter(enabled)
            .filter(|p| matches!(p.slot, "Verify" | "Review"))
            .map(step),
    );
    json!(steps)
}

impl App {
    pub(super) fn script_editor(&mut self, ui: &mut Ui) {
        let name = profiles::Kind::Mission.active(&self.b).to_owned();
        if profiles::steps(&self.b).is_none() {
            let script = workflow_script(&self.b, &self.r);
            let steps = rows(&script).iter().map(|t| s(&t["Kind"])).collect::<Vec<_>>().join(" → ");
            card().show(ui, |ui| {
                ui.set_width(ui.available_width());
                let edit = row(ui, "Steps", &steps, |ui| {
                    ui.button("Edit the prompts")
                        .on_hover_text("Show these steps and their prompts as an editable script. Save changes to use it.")
                        .clicked()
                });
                if edit {
                    self.b["MissionProfiles"][&name]["steps"] = script.clone();
                }
            });
            return;
        }
        let order = self.b["AccountOrder"].clone();
        let accounts = self.b["Accounts"].clone();
        let steps = &mut self.b["MissionProfiles"][&name]["steps"];
        if !steps.is_array() {
            ui.colored_label(look().gold, "Invalid script.");
            if ui.button("Reset script").clicked() {
                self.b["MissionProfiles"][&name]["steps"] = profiles::starter_script();
            }
            return;
        }
        let count = rows(steps).len();
        let mut move_to = None;
        let mut remove = None;
        let mut use_rules = false;
        ui.horizontal_wrapped(|ui| {
            ui.strong(format!("Ordered script · {count} steps"));
            if ui
                .add_enabled(count < 18, Button::new("+ Add step"))
                .clicked()
            {
                steps
                    .as_array_mut()
                    .unwrap()
                    .push(json!({"Goal":"","Kind":"Change","Profile":"Build"}));
            }
            if ui
                .button("Use workflow rules")
                .on_hover_text("Remove this script when you save. Discard edits to undo.")
                .clicked()
            {
                use_rules = true;
            }
        });
        let count = rows(steps).len();
        small(
            ui,
            "Each step receives the original prompt and earlier results. Choose a class or pin an account and model.",
        );
        for (i, step) in steps.as_array_mut().unwrap().iter_mut().enumerate() {
            ui.push_id(("script", i), |ui| {
                card().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal_wrapped(|ui| {
                        ui.colored_label(look().accent, format!("{:02}", i + 1));
                        choose(
                            ui,
                            "kind",
                            &mut step["Kind"],
                            rows(&self.r["RulesByKind"]).iter().map(|k| s(&k["Kind"])),
                            110.,
                        );
                        ui.label("Class");
                        choose(
                            ui,
                            "class",
                            &mut step["Profile"],
                            rows(&self.r["Profiles"]).iter().map(|p| s(&p["Name"])),
                            115.,
                        );
                        if ui.add_enabled(i > 0, Button::new("↑")).clicked() {
                            move_to = Some((i, i - 1));
                        }
                        if ui.add_enabled(i + 1 < count, Button::new("↓")).clicked() {
                            move_to = Some((i, i + 1));
                        }
                        if ui.add_enabled(count > 1, Button::new("Remove")).clicked() {
                            remove = Some(i);
                        }
                    });
                    let mut goal = s(&step["Goal"]).to_owned();
                    if ui
                        .add(
                            TextEdit::multiline(&mut goal)
                                .hint_text("What should this step do?")
                                .margin(Margin::symmetric(9, 7))
                                .desired_width(f32::INFINITY)
                                .desired_rows(2),
                        )
                        .changed()
                    {
                        step["Goal"] = json!(goal);
                    }
                    ui.horizontal_wrapped(|ui| {
                        ui.label("Account");
                        let mut pin = step["Pin"].clone();
                        if optional_choice(ui, "pin", &mut pin, rows(&order).iter().map(s), 132.) {
                            step["Pin"] = pin;
                            step["Model"] = json!("");
                            step["Effort"] = json!("");
                        }
                        if let Some(account) =
                            rows(&accounts).iter().find(|a| a["Alias"] == step["Pin"])
                        {
                            let models = account["Models"].as_object().unwrap();
                            let mut model = step["Model"].clone();
                            ui.label("Model");
                            if optional_choice(ui, "model", &mut model, models.keys(), 160.) {
                                step["Model"] = model;
                                step["Effort"] = json!("");
                            }
                            if let Some(levels) = models.get(s(&step["Model"])) {
                                ui.label("Effort");
                                let mut effort = step["Effort"].clone();
                                if optional_choice(
                                    ui,
                                    "effort",
                                    &mut effort,
                                    rows(levels).iter().map(s),
                                    95.,
                                ) {
                                    step["Effort"] = effort;
                                }
                            }
                        } else {
                            small(ui, "Auto uses the model class and account priority.");
                        }
                    });
                })
            });
        }
        if let Some((from, to)) = move_to {
            reorder(steps, from, to);
        }
        if use_rules {
            self.b["MissionProfiles"][&name]
                .as_object_mut()
                .unwrap()
                .remove("steps");
        } else if let Some(i) = remove {
            steps.as_array_mut().unwrap().remove(i);
        }
    }

    /// The commands a prompt runs through in Mission mode.
    pub(super) fn mission(&mut self, ui: &mut Ui) {
        let mode = self.b["RoutingMode"].as_str().unwrap_or("Mission").to_owned();
        let on = mode == "Mission";
        let effect = if !on {
            format!("Not used in {mode} mode. Turn on to run each prompt through these steps.")
        } else if self.b["AutoRoute"] == true {
            "Each new prompt runs through the steps below.".into()
        } else {
            "Used when you ask for the router. Automatic routing is off in General.".into()
        };
        if master(ui, "Mission workflow", &effect, on) {
            let previous = self.original.0["RoutingMode"].as_str().unwrap_or("Mission");
            self.b["RoutingMode"] = json!(match previous {
                _ if !on => "Mission",
                "Mission" => "Auto",
                previous => previous,
            });
        }
        self.profile_bar(ui);
        self.script_editor(ui);
        framed(ui, "while it runs", |ui| {
            for (key, title, on_text, off_text) in [
                ("EscalateOnFailure", "Try again with a stronger model",
                    "When a check finds problems, they are fixed once with a stronger model or more effort, then checked again.",
                    "When a check finds problems, the request stops and waits for you."),
                ("ParallelReadOnly", "Run read-only steps together",
                    "Steps that only read can run side by side when you route through MCP tools. In a T3 chat, steps still run in order.",
                    "Steps run one after another."),
            ] {
                let on = self.b[key] == true;
                if map::switch(ui, title, if on { on_text } else { off_text }, on) {
                    self.b[key] = json!(!on);
                }
                if key == "EscalateOnFailure" {
                    ui.separator();
                }
            }
        });
    }

    /// The latest request, its progress and everything that edits or runs it.
    pub(super) fn request(&mut self, ui: &mut Ui) {
        ui.label(bold(ui, "Current request", 16.));
        ui.add_space(5.);
        if self.m.is_null() {
            small(
                ui,
                "Send a prompt in T3 Code with Router on. It appears here with its steps when the router creates a plan.",
            );
            return;
        }
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ScrollArea::vertical().max_height(120.).show(ui, |ui| {
                ui.add(Label::new(s(store::prompt(&self.m))).wrap().selectable(true));
                if self.m["OriginalPrompt"].is_string() {
                    ui.separator();
                    small(ui, "Improved by chat AI");
                    ui.add(Label::new(s(&self.m["Objective"])).wrap().selectable(true));
                }
            });
        });
        let profile = self.view["missionProfile"].as_str().unwrap_or("Default");
        let mode = self.view["routingMode"].as_str().unwrap_or("Mission");
        let mut facts = vec![if mode == "Mission" {
            format!("Mission · {profile}")
        } else {
            format!("Routing · {mode}")
        }];
        facts.extend(local_time(s(&self.view["plannedAt"]), "%b %-d, %-I:%M %p"));
        if self.view["modelRouting"] == false {
            facts.push("Model routing off".into());
        }
        small(ui, facts.join("   ·   "));
        if mode == "Mission" && profile != profiles::Kind::Mission.active(&self.original.0) {
            ui.colored_label(
                look().gold,
                "Current tasks kept. The workflow selected in Mission applies to new requests.",
            );
        }
        if self.busy
            && ui
                .button("Stop after current task")
                .on_hover_text("Let the current run finish before stopping.")
                .clicked()
        {
            self.stop.store(true, Ordering::Relaxed);
            self.info("Stopping after this task");
        }
        ui.add_enabled_ui(!self.busy, |ui| {
            let tools = eg::collapsing_header::CollapsingState::load_with_default_open(
                ui.ctx(),
                ui.id().with("request_tools"),
                false,
            );
            self.steps(ui, tools.is_open());
            ui.add_space(10.);
            tools
                .show_header(ui, |ui| {
                    ui.strong("Edit, preview and run").on_hover_text(
                        "Add or reorder steps, preview the plan, change its policy or run it in a T3 thread.",
                    );
                })
                .body(|ui| self.request_tools(ui));
        });
    }

    pub(super) fn steps(&mut self, ui: &mut Ui, editing: bool) {
        let tasks = self.view["tasks"].clone();
        let n = rows(&tasks).len();
        let done = rows(&tasks)
            .iter()
            .filter(|t| matches!(s(&t["state"]), "Done" | "Skipped"))
            .count();
        section(ui, &format!("Progress     {done} / {n}"));
        ui.add(
            ProgressBar::new(done as f32 / n.max(1) as f32)
                .fill(look().accent)
                .desired_height(5.),
        )
        .on_hover_text("Finished and skipped steps as a share of the request.");
        for (i, t) in rows(&tasks).iter().enumerate() {
            let p = &t["primary"];
            let target = &p["delegateTarget"];
            let effort = target["options"]
                .as_object()
                .and_then(|v| v.values().next())
                .map(s)
                .unwrap_or("default");
            let finished = matches!(s(&t["state"]), "Done" | "Skipped");
            card().inner_margin(10).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!("{:02}", i + 1))
                            .monospace()
                            .color(look().dim),
                    );
                    ui.strong(s(&t["kind"]));
                    pill(ui, s(&t["state"]), state_color(s(&t["state"])));
                    if editing {
                        if let Some(n) = t["estimatedAtCompletion"]
                            .as_i64()
                            .filter(|_| t["state"] != "Ready")
                        {
                            let reported = t["reportedTokens"]
                                .as_i64()
                                .map(|v| format!("   ·   {} reported", grouped(v)))
                                .unwrap_or_default();
                            small(ui, format!("~{} estimated{reported}", grouped(n)));
                        } else if let Some(n) = p["estimatedTokens"].as_i64() {
                            small(ui, format!("~{} tokens", grouped(n)));
                        }
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if (editing || !finished)
                            && ui
                                .button("Edit")
                                .on_hover_text(
                                    "Edit this task’s goal, classification, or routing assignment.",
                                )
                                .clicked()
                        {
                            self.editor = Some(t.clone());
                        }
                        if !editing {
                            return;
                        }
                        for (label, to, hint) in [("↓", i + 2, "Move down"), ("↑", i, "Move up")] {
                            if ui
                                .add_enabled(to > 0 && to <= n, Button::new(label))
                                .on_hover_text(hint)
                                .clicked()
                            {
                                self.apply(
                                    "router_task_edit",
                                    json!({"action":"move","step":i+1,"toStep":to}),
                                );
                            }
                        }
                    });
                });
                ui.label(s(&t["goal"]));
                if t["ranOn"].is_object() {
                    small(ui, format!("Ran on {}", self.ran_on(&t["ranOn"])));
                } else if !finished && p.is_null() {
                    ui.colored_label(
                        look().gold,
                        "No compatible account. Check priority, limits and Models.",
                    );
                } else if !finished {
                    small(
                        ui,
                        format!(
                            "{} · {} · {effort}",
                            self.label(s(&p["account"])),
                            model_name(&self.names, s(&target["model"]))
                        ),
                    );
                }
                let chosen = &t["aiRoute"];
                if chosen.is_object() {
                    small(
                        ui,
                        format!("Why: {}", s(&t["reason"]).trim_start_matches("AI / ")),
                    );
                    if !finished && p.is_object() && chosen["account"] != p["account"] {
                        ui.colored_label(look().gold, format!("Rerouted from {}", self.ran_on(chosen)));
                    }
                }
                result(ui, i, t);
            });
        }
    }

    pub(super) fn ran_on(&self, v: &V) -> String {
        format!(
            "{} · {} · {}",
            self.label(s(&v["account"])),
            model_name(&self.names, s(&v["model"])),
            s(&v["effort"])
        )
    }

    pub(super) fn request_tools(&mut self, ui: &mut Ui) {
            ui.collapsing("Estimates and routing preview",|ui|{
        let analysis=&self.view["projectAnalysis"];
        if analysis.is_object(){
            small(ui,format!("{} project files{}   ·   {} reported samples",analysis["files"],if analysis["partial"]==true{" (partial scan)"}else{""},analysis["reportedSamples"]));
        }
        for b in rows(&self.view["accountBudgets"]).iter().filter(|b|b["pendingTasks"].as_u64().unwrap_or(0)>0) {
            let percent=b["averageTaskPercent"].as_f64().map(|n|format!("{n:.2}% of local budget per task")).unwrap_or_else(||"limit % unavailable".into());
            small(ui,format!("{}   ·   ~{} tokens remaining work   ·   ~{} per task   ·   {percent}",self.label(s(&b["account"])),grouped(b["pendingTokens"].as_i64().unwrap_or(0)),grouped(b["averageTaskTokens"].as_i64().unwrap_or(0))));
        }
            if ui.button("Dry run").on_hover_text("Preview assignments without running tasks.").clicked(){match router::cli::dry(&self.db,true,None){Ok(v)=>self.preview=Some(serde_json::to_string_pretty(&v).unwrap()),Err(e)=>self.error(e)}}
            });
        if self.view["routingMode"]!="Prompt" {ui.horizontal(|ui|{ui.add(input(&mut self.add,"New task goal").desired_width(400.));if ui.add_enabled(!self.add.trim().is_empty(),Button::new("+ Add task")).on_hover_text("Append a new step to this request.").on_disabled_hover_text("Describe the task first.").clicked(){self.apply("router_task_edit",json!({"action":"add","goal":self.add}));if self.ok{self.add.clear()}}});
        }
        ui.collapsing("Request policy",|ui|{
            ui.label(format!("{}   ·   Fallback: {}",rows(&self.m["Order"]).iter().map(|a|self.label(s(a))).collect::<Vec<_>>().join(" → "),s(&self.m["Fallback"])));
            ui.horizontal_wrapped(|ui|{
                if ui.button("Use saved defaults").on_hover_text("Copy the current account and routing defaults into this request.").clicked(){let b=&self.original.0;self.apply("router_policy",json!({"order":b["AccountOrder"],"fallback":b["Fallback"],"allowProviderChange":b["AllowProviderChange"],"autoRoute":b["AutoRoute"],"autoExecute":b["AutoExecute"]}));}
                if ui.button("Clear limits").on_hover_text("Clear this request’s manual limits and its shared automatic limit records. T3 can report exhausted accounts again.").clicked(){self.apply("router_policy",json!({"clearLimited":true}));}
                if ui.button("Reset estimates").on_hover_text("Clear the request’s recorded token totals.").clicked(){self.apply("router_policy",json!({"resetTokens":true}));}
            });
        });
        if self.db.key.is_empty(){
            ui.collapsing("Live T3 thread",|ui|{
            ui.horizontal_wrapped(|ui|{
                if ui.button("Find idle threads").on_hover_text("Find T3 threads available for mission planning or execution.").clicked(){self.start("threads".into());}
                small(ui,if s(&self.m["ThreadId"]).is_empty(){"No thread attached"}else{s(&self.m["ThreadId"])});
            });
            for t in self.threads.clone(){
                if ui.button(format!("Attach   /   {}",t["title"].as_str().unwrap_or(s(&t["threadId"])))).clicked(){self.start(format!("attach {}",s(&t["threadId"])));self.threads.clear();break}
            }
            ui.add_enabled_ui(!s(&self.m["ThreadId"]).is_empty(),|ui|{ui.horizontal(|ui|{
                for (title,action) in [("Suggest plan","suggest-plan"),("Run next","step"),("Run all","run")]{
                    if action == "suggest-plan" && self.original.0["AiRouting"] != true && self.original.0["ModelPreset"] != "Auto" && (self.view["routingMode"] != "Mission" || self.view["scripted"] == true || self.view["aiRouting"] == true) {continue;}
                    if ui.button(title).clicked(){self.confirm=Some(action.into())}
                }
            });});
            });
        }else{small(ui,"This workspace runs through T3 Chat. Live CLI controls use the default project's attached thread.");}
    }
}
