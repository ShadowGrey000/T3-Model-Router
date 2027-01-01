//! The Projects page: settings that one project keeps for itself.
use super::*;
use router::project_rules as rules;

/// What a rule can be set to: the saved value and its name.
type Choices = Vec<(V, String)>;

fn presets<T: serde::Serialize>(list: Vec<(T, &str, &str)>) -> Choices {
    list.into_iter().map(|(value, name, _)| (json!(value), name.to_owned())).collect()
}

fn fixed(list: &[(V, &str)]) -> Choices {
    list.iter().map(|(value, name)| (value.clone(), (*name).to_owned())).collect()
}

impl App {
    /// Every project folder the router has seen or has rules for.
    fn projects_seen(&self) -> Vec<String> {
        let saved = self.b[rules::KEY].as_object().into_iter().flatten().map(|(path, _)| path.as_str());
        let used = self.requests.iter().map(|r| s(&r["workspace"])).chain(self.results.runs.iter().map(|r| r.project.as_str()));
        let mut seen = BTreeSet::new();
        // Folders with rules come first, so their own spelling is kept.
        let mut list: Vec<String> = saved
            .chain(Some(s(&self.original.0["Workspace"])).filter(|path| std::path::Path::new(path).is_dir()))
            .chain(used)
            .filter(|path| !path.is_empty())
            .filter(|path| seen.insert(path.replace('/', "\\").trim_end_matches('\\').to_lowercase()))
            .map(str::to_owned)
            .collect();
        list.sort_by_key(|path| (rules::find(&self.b, path).is_none(), insights::short_project(path).to_lowercase()));
        list
    }

    pub(super) fn projects(&mut self, ui: &mut Ui) {
        small(ui, "A project can use its own accounts, models or approval. What you leave as Shared follows the other pages.");
        ui.add_space(2.);
        ui.horizontal(|ui| {
            ui.add(input(&mut self.new_project, "Folder of another project").desired_width(360.));
            let path = PathBuf::from(self.new_project.trim());
            let fits = path.is_absolute() && path.is_dir();
            if ui.add_enabled(fits, Button::new("Add project")).on_disabled_hover_text("Enter the full path of a folder that exists.").clicked() {
                self.added_projects.insert(self.new_project.trim().to_owned());
                self.new_project.clear();
            }
        });
        let mut list = self.projects_seen();
        for path in &self.added_projects {
            if !list.iter().any(|known| known.eq_ignore_ascii_case(path)) {
                list.insert(0, path.clone());
            }
        }
        if list.is_empty() {
            small(ui, "Projects appear here once the router has planned a request in them.");
        }
        for path in list {
            self.project_card(ui, &path);
        }
    }

    fn project_card(&mut self, ui: &mut Ui, path: &str) {
        let own = rules::find(&self.b, path).and_then(|(_, rules)| rules.as_object()).map_or(0, |rules| rules.len());
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            let id = ui.make_persistent_id(("project", path.to_lowercase()));
            eg::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, self.added_projects.contains(path))
                .show_header(ui, |ui| {
                    ui.label(bold(ui, insights::short_project(path), 14.5));
                    if own > 0 {
                        pill(ui, &format!("{own} own"), look().accent).on_hover_text("Settings this project keeps for itself.");
                    }
                    ui.add(Label::new(RichText::new(path).size(12.).color(look().dim)).truncate()).on_hover_text(path);
                })
                .body(|ui| {
                    self.project_rows(ui, path);
                    if own > 0 && ui.button("Use shared settings").on_hover_text("Remove every rule of this project.").clicked() {
                        for field in rules::FIELDS {
                            rules::set(&mut self.b, path, field, V::Null);
                        }
                    }
                });
        });
    }

    fn project_rows(&mut self, ui: &mut Ui, path: &str) {
        let model = serde_json::from_value(self.b["ModelPreset"].clone()).unwrap_or_default();
        let fields: [(&str, &str, &str, Choices); 6] = [
            ("RoutingMode", "How requests run", "As one prompt, split by action, or through the Mission steps.",
                fixed(&[(json!("Prompt"), "Prompt"), (json!("Auto"), "Auto"), (json!("Mission"), "Mission")])),
            ("AutoExecute", "Approval", "Whether a plan waits for you before it runs.",
                fixed(&[(json!("ConfirmFirst"), "Ask first"), (json!("Automatic"), "Run without asking")])),
            ("Fallback", "On a limit", "What happens when an account runs out of quota.",
                fixed(&[(json!("Automatic"), "Switch account"), (json!("Ask"), "Ask before switching"), (json!("Off"), "Stop")])),
            ("AllowProviderChange", "Provider change", "Whether tasks can move between ChatGPT, Claude and others.",
                fixed(&[(json!(true), "Allowed"), (json!(false), "Not allowed")])),
            ("ModelPreset", "Model preset", "Stronger or lighter models than usual.", presets(model_choices(model))),
            ("EffortPreset", "Effort preset", "Deeper or lighter thinking than usual.", presets(effort_choices())),
        ];
        for (field, title, effect, choices) in fields {
            let now = rules::find(&self.b, path).map(|(_, rules)| rules[field].clone()).unwrap_or_default();
            let named = |value: &V| choices.iter().find(|(v, _)| v == value).map_or_else(|| caption(s(value)).to_owned(), |(_, name)| name.clone());
            let shared = match (&self.b[field], field) {
                (V::Null, "RoutingMode") => "Shared: Mission".to_owned(),
                (V::Null, "ModelPreset" | "EffortPreset") => "Shared: Default".to_owned(),
                (V::Null, _) => "Shared".to_owned(),
                (value, _) => format!("Shared: {}", named(value)),
            };
            let mut next = now.clone();
            row_with(ui, title, effect, 230., |ui| {
                let text = if now.is_null() { RichText::new(&shared).color(look().dim) } else { RichText::new(named(&now)) };
                combo((path, field)).width(200.).truncate().selected_text(text).show_ui(ui, |ui| {
                    ui.selectable_value(&mut next, V::Null, &shared);
                    for (value, name) in &choices {
                        ui.selectable_value(&mut next, value.clone(), name);
                    }
                });
            });
            if next != now {
                rules::set(&mut self.b, path, field, next);
            }
            ui.separator();
        }
        self.project_accounts(ui, path);
    }

    /// The accounts of a project, in the order they are tried.
    fn project_accounts(&mut self, ui: &mut Ui, path: &str) {
        let own = rules::find(&self.b, path).map(|(_, rules)| rules["AccountOrder"].clone()).filter(V::is_array);
        let effect = if own.is_some() {
            "Only these accounts work in this project, from top to bottom."
        } else {
            "The accounts and order from the Accounts page."
        };
        if map::switch(ui, "Its own accounts", effect, own.is_some()) {
            let value = if own.is_some() { V::Null } else { self.b["AccountOrder"].clone() };
            rules::set(&mut self.b, path, "AccountOrder", value);
            return;
        }
        let Some(own) = own else { return };
        let mut order: Vec<String> = rows(&own).iter().map(|a| s(a).to_owned()).collect();
        let before = order.clone();
        let mut change = None;
        for (i, alias) in order.iter().enumerate() {
            ui.horizontal(|ui| {
                small(ui, format!("{}", i + 1));
                if ui.add_enabled(i > 0, Button::new("⬆").small()).on_hover_text("Try earlier").clicked() {
                    change = Some((i, Some(i - 1)));
                }
                if ui.add_enabled(i + 1 < before.len(), Button::new("⬇").small()).on_hover_text("Try later").clicked() {
                    change = Some((i, Some(i + 1)));
                }
                if ui.add_enabled(before.len() > 1, Button::new("Remove").small()).on_disabled_hover_text("A project needs at least one account.").clicked() {
                    change = Some((i, None));
                }
                ui.label(self.label(alias));
                if rows(&self.b["ExcludedAccounts"]).iter().any(|a| a == alias.as_str()) {
                    small(ui, "Excluded from routing in Accounts");
                }
            });
        }
        match change {
            Some((from, Some(to))) => order.swap(from, to),
            Some((from, None)) => {
                order.remove(from);
            }
            None => (),
        }
        let rest: Vec<String> = rows(&self.b["Accounts"]).iter().map(|a| s(&a["Alias"]).to_owned()).filter(|a| !order.contains(a)).collect();
        if !rest.is_empty() {
            ui.horizontal_wrapped(|ui| {
                small(ui, "Add:");
                for alias in rest {
                    if ui.small_button(self.label(&alias)).clicked() {
                        order.push(alias);
                    }
                }
            });
        }
        if order != before {
            rules::set(&mut self.b, path, "AccountOrder", json!(order));
        }
    }
}
