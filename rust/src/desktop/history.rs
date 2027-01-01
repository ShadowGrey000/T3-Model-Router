//! The History page: past requests and their results.
use super::*;

pub(super) fn project(v: &V) -> &str {
    match s(&v["workspace"]) {
        "" => "Default project",
        path => path,
    }
}
pub(super) fn result(ui: &mut Ui, id: usize, t: &V) {
    if s(&t["handoff"]).is_empty() && s(&t["receipt"]).is_empty() {
        return;
    }
    ui.push_id(("result", id), |ui| {
        ui.collapsing("Result and handoff", |ui| {
            for key in ["handoff", "receipt"] {
                if !s(&t[key]).is_empty() {
                    ui.add(Label::new(RichText::new(s(&t[key])).color(look().dim).size(12.)).wrap());
                }
            }
        })
    });
}

impl App {
    pub(super) fn history(&mut self, ui: &mut Ui) {
        let on = store::keeps_history(&self.b);
        let effect = if on {
            "Past prompts and results are saved on this PC."
        } else {
            "Nothing new is saved. The current request stays until your next prompt."
        };
        if master(ui, "Save history", effect, on) {
            self.b["KeepHistory"] = json!(!on);
        }
        self.request(ui);
        ui.add_space(8.);
        let results = rows(&self.history).len();
        if results > 0 || self.past > 0 {
            ui.horizontal(|ui| {
                if !self.clearing {
                    if ui.button("Delete saved history").clicked() {
                        self.clearing = true;
                    }
                    return;
                }
                ui.label("Delete all finished prompts and results? Requests with work left are kept.");
                if ui.add(Button::new(RichText::new("Delete").color(look().red))).clicked() {
                    match self.db.clear_history() {
                        Ok(()) => self.info("History deleted"),
                        Err(e) => self.error(e),
                    }
                    self.clearing = false;
                    self.refresh(true);
                }
                if ui.button("Keep").clicked() {
                    self.clearing = false;
                }
            });
        }
        if !on {
            small(ui, "History is off. Turn it on to see past requests and results here.");
            return;
        }
        self.past_requests(ui);
        ui.add_space(8.);
        section(ui, "Results and account switches");
        self.results(ui);
    }

    pub(super) fn past_requests(&mut self, ui: &mut Ui) {
        section(ui, "Past requests");
        if self.requests.is_empty() {
            small(
                ui,
                "When you send another prompt, the one above moves here with its results.",
            );
            return;
        }
        small(
            ui,
            "Your last 50 prompts and the latest request in each other project. Stored only on this PC.",
        );
        let requests = std::mem::take(&mut self.requests);
        for (i, v) in requests.iter().enumerate() {
            let tasks = rows(&v["tasks"]);
            let count = |state: &str| tasks.iter().filter(|t| t["state"] == state).count();
            let done = count("Done") + count("Skipped");
            let (status, color) = if count("Review") > 0 {
                ("Needs review".to_owned(), look().gold)
            } else if done == tasks.len() {
                ("Finished".to_owned(), look().accent)
            } else if let Some((label, color)) = past_status(s(&v["status"])) {
                let steps = if done > 0 { format!(" · {done} of {}", tasks.len()) } else { String::new() };
                (format!("{label}{steps}"), color)
            } else if done == 0 {
                ("Not run".to_owned(), look().dim)
            } else {
                (format!("{done} of {} steps", tasks.len()), look().violet)
            };
            card().inner_margin(Margin::symmetric(14, 9)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    pill(ui, &status, color);
                    small(ui, s(&v["mode"]));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        small(
                            ui,
                            local_time(s(&v["at"]), "%b %-d, %-I:%M %p").unwrap_or_default(),
                        );
                        ui.add(
                            Label::new(RichText::new(project(v)).color(look().dim).size(12.)).truncate(),
                        );
                    });
                });
                let objective = s(&v["objective"]);
                let first = objective.lines().find(|l| !l.trim().is_empty());
                ui.add(Label::new(first.unwrap_or_default()).truncate());
                if self.results.verdict(s(&v["id"])).is_some() {
                    ui.horizontal(|ui| self.verdict(ui, s(&v["id"])));
                }
                ui.push_id(("request", s(&v["at"]), i), |ui| {
                    let title = RichText::new("Prompt and steps").size(12.5).color(look().dim);
                    ui.collapsing(title, |ui| {
                        ui.add(Label::new(objective).wrap().selectable(true));
                        if v["improved"].is_string() {
                            small(ui, "Improved by chat AI");
                            ui.add(Label::new(s(&v["improved"])).wrap().selectable(true));
                        }
                        for (n, t) in tasks.iter().enumerate() {
                            ui.separator();
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(format!("{:02}", n + 1))
                                        .monospace()
                                        .color(look().dim),
                                );
                                ui.strong(s(&t["kind"]));
                                pill(ui, s(&t["state"]), state_color(s(&t["state"])));
                                if t["ranOn"].is_object() {
                                    small(ui, self.ran_on(&t["ranOn"]));
                                }
                                if let Some(n) = t["tokens"].as_i64() {
                                    small(ui, format!("{} tokens", grouped(n)));
                                }
                            });
                            if t["goal"] != v["objective"] {
                                ui.add(Label::new(s(&t["goal"])).wrap());
                            }
                            result(ui, n, t);
                        }
                    });
                });
            });
        }
        self.requests = requests;
    }

    pub(super) fn results(&self, ui: &mut Ui) {
        if rows(&self.history).is_empty() {
            small(
                ui,
                "Completed steps and account limit events will appear here after the first run.",
            );
            return;
        }
        small(ui, "The last 500 results across all projects, newest first.");
        let mut day = String::new();
        for v in rows(&self.history).iter().rev() {
            let at = s(&v["at"]);
            let date = local_time(at, "%A, %B %-d").unwrap_or_default();
            if date != day {
                section(ui, &date);
                day = date;
            }
            card().inner_margin(Margin::symmetric(14, 9)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    let (state, color) = match s(&v["outcome"]) {
                        "done" => ("Done", look().accent),
                        "limit" => ("Limit reached", look().gold),
                        "blocked" => ("Blocked", look().gold),
                        "error" => ("Error", look().red),
                        other => (other, look().dim),
                    };
                    pill(ui, state, color);
                    ui.strong(format!("Step {}", v["step"]));
                    ui.label(self.label(s(&v["account"])))
                        .on_hover_text(s(&v["account"]));
                    if v["next"].is_string() {
                        ui.label(format!("→ {}", self.label(s(&v["next"]))));
                    }
                    small(
                        ui,
                        match s(&v["action"]) {
                            "mission_complete" => "Mission complete",
                            "continue" => "",
                            "retry_with_fallback" => "Switched account",
                            "ask_user" => "Waiting for approval",
                            "stop" => "Needs review",
                            other => other,
                        },
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        small(ui, local_time(at, "%-I:%M %p").unwrap_or_else(|| at.into()));
                        if let Some(n) = v["reportedTokens"].as_i64() {
                            small(ui, format!("{} tokens", grouped(n)));
                        } else if let Some(n) = v["estimatedTokens"].as_i64() {
                            small(ui, format!("~{} tokens", grouped(n)))
                        }
                    });
                });
                small(ui, project(v));
            });
        }
    }
}
