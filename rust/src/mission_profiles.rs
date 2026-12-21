use crate::store::{Store, rows, s};
use anyhow::{Context, Result, ensure};
use serde_json::{Value as V, json};
use sha2::{Digest, Sha256};

pub const DEFAULT: &str = "Default";

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Mission,
    Models,
}

pub fn style<'a>(b: &'a V, r: &'a V) -> &'a str {
    r["WorkflowStyle"]
        .as_str()
        .unwrap_or_else(|| Kind::Mission.active(b))
}

pub fn steps(b: &V) -> Option<&V> {
    b["MissionProfiles"][Kind::Mission.active(b)].get("steps")
}

fn planning(routes: &V) -> V {
    let mut rules = routes.clone();
    if let Some(obj) = rules.as_object_mut() {
        obj.remove("Profiles");
    }
    rules
}

fn valid_name(input: &str) -> Result<&str> {
    let name = input.trim();
    ensure!(
        !name.is_empty()
            && name.chars().count() <= 32
            && name
                .chars()
                .all(|c| c.is_alphanumeric() || " -_".contains(c)),
        "Use 1–32 letters, numbers, spaces, hyphens or underscores."
    );
    Ok(name)
}

impl Kind {
    fn book(self) -> &'static str {
        match self {
            Self::Mission => "MissionProfiles",
            Self::Models => "ModelProfiles",
        }
    }
    fn key(self) -> &'static str {
        match self {
            Self::Mission => "ActiveMissionProfile",
            Self::Models => "ActiveModelProfile",
        }
    }
    pub fn active(self, b: &V) -> &str {
        b[self.key()].as_str().unwrap_or(DEFAULT)
    }
    pub fn names(self, b: &V) -> Vec<String> {
        let mut list = vec![DEFAULT.to_owned()];
        if let Some(book) = b[self.book()].as_object() {
            list.extend(book.keys().filter(|n| n.as_str() != DEFAULT).cloned());
        }
        list
    }
    pub fn create(self, db: &Store, old: &(V, V), input: &str) -> Result<()> {
        let name = valid_name(input)?;
        let mut b = old.0.clone();
        initialize(&mut b, &old.1);
        ensure!(
            !self
                .names(&b)
                .iter()
                .any(|n| n.to_lowercase() == name.to_lowercase()),
            "That profile already exists."
        );
        let mut routes = old.1.clone();
        if self == Self::Mission {
            routes["WorkflowStyle"] = json!(style(&b, &old.1));
            if let Some(steps) = steps(&b).cloned() {
                b[self.book()][name]["steps"] = steps;
            }
        }
        b[self.key()] = json!(name);
        capture(&mut b, &routes);
        db.settings(old, &b, &routes)
    }
    /// Rename the active profile in place. Its settings and script do not change.
    pub fn rename(self, db: &Store, old: &(V, V), input: &str) -> Result<()> {
        let name = valid_name(input)?;
        let mut b = old.0.clone();
        let mut routes = old.1.clone();
        initialize(&mut b, &routes);
        let current = self.active(&b).to_owned();
        ensure!(current != DEFAULT, "Default cannot be renamed");
        if name == current {
            return Ok(());
        }
        ensure!(
            !self
                .names(&b)
                .iter()
                .any(|n| *n != current && n.to_lowercase() == name.to_lowercase()),
            "That profile already exists."
        );
        // Older profiles take their workflow style from their name.
        if self == Self::Mission {
            routes["WorkflowStyle"] = json!(style(&b, &old.1));
        }
        let book = b[self.book()].as_object_mut().context("Missing profiles")?;
        let saved = book.remove(&current).context("Unknown profile")?;
        book.insert(name.to_owned(), saved);
        b[self.key()] = json!(name);
        capture(&mut b, &routes);
        db.settings(old, &b, &routes)
    }
    pub fn select(self, db: &Store, old: &(V, V), name: &str) -> Result<()> {
        self.activate(db, old, name, false, None)
    }
    pub fn remove_active(self, db: &Store, old: &(V, V)) -> Result<()> {
        ensure!(self.active(&old.0) != DEFAULT, "Default cannot be removed");
        self.activate(db, old, DEFAULT, true, None)
    }
    pub fn switch_desktop(
        self,
        db: &Store,
        old: &(V, V),
        name: Option<&str>,
        mission: &V,
    ) -> Result<()> {
        ensure!(
            name.is_some() || self.active(&old.0) != DEFAULT,
            "Default cannot be removed"
        );
        self.activate(
            db,
            old,
            name.unwrap_or(DEFAULT),
            name.is_none(),
            (self == Self::Mission).then_some(mission),
        )
    }
    fn activate(
        self,
        db: &Store,
        old: &(V, V),
        name: &str,
        remove: bool,
        mission: Option<&V>,
    ) -> Result<()> {
        let (mut b, mut routes) = old.clone();
        initialize(&mut b, &routes);
        if remove {
            b[self.book()]
                .as_object_mut()
                .context("Missing profiles")?
                .remove(self.active(&old.0));
        }
        let selected = b[self.book()].get(name).context("Unknown profile")?.clone();
        match self {
            Self::Mission => {
                let mut rules = selected["routes"].clone();
                ensure!(rules.is_object(), "Invalid mission profile");
                rules["Profiles"] = routes["Profiles"].clone();
                routes = rules;
            }
            Self::Models => {
                ensure!(selected["overrides"].is_object(), "Invalid model profile");
                routes["Profiles"] = selected["models"].clone();
                b["PreferredAccounts"] = selected
                    .get("preferred")
                    .cloned()
                    .unwrap_or_else(|| json!({}));
                for account in b["Accounts"].as_array_mut().context("Missing accounts")? {
                    let custom = &selected["overrides"][s(&account["Alias"])];
                    if custom.is_null() {
                        account
                            .as_object_mut()
                            .context("Invalid account")?
                            .remove("ProfileOverrides");
                    } else {
                        account["ProfileOverrides"] = custom.clone();
                    }
                }
            }
        }
        b[self.key()] = json!(name);
        db.settings_for_mission(old, &b, &routes, mission)
    }
}

// Split each legacy snapshot once, including inactive profiles. Live settings win
// for the active pair so upgrading never changes the current routing choices.
pub fn initialize(b: &mut V, routes: &V) {
    if b.get("ModelProfiles").is_some() {
        return;
    }
    let current = Kind::Mission.active(b).to_owned();
    b["ActiveModelProfile"] = json!(current);
    if let Some(book) = b["MissionProfiles"].as_object().cloned() {
        for (name, old) in book {
            b["ModelProfiles"][&name] =
                json!({"models":old["routes"]["Profiles"],"overrides":old["overrides"]});
            b["MissionProfiles"][&name] = json!({"routes":planning(&old["routes"])});
        }
    }
    capture(b, routes);
}

pub fn capture(b: &mut V, routes: &V) {
    let mission = Kind::Mission.active(b).to_owned();
    let model = Kind::Models.active(b).to_owned();
    let mut overrides = json!({});
    for a in rows(&b["Accounts"]) {
        if a["ProfileOverrides"].is_object() {
            overrides[s(&a["Alias"])] = a["ProfileOverrides"].clone();
        }
    }
    b["ModelProfiles"][model] = json!({"models":routes["Profiles"],"overrides":overrides,
        "preferred":b.get("PreferredAccounts").cloned().unwrap_or_else(||json!({}))});
    b["MissionProfiles"][mission]["routes"] = planning(routes);
}

pub fn summary(b: &V, routes: &V) -> V {
    let active = Kind::Mission.active(b);
    let revision = format!(
        "{:x}",
        Sha256::digest(json!([active, b["MissionProfiles"], planning(routes)]).to_string())
    );
    json!({"active":active,"names":Kind::Mission.names(b),"revision":revision})
}

pub fn starter_script() -> V {
    json!([
        {"Kind":"Inspect","Profile":"Survey","Goal":"Inspect the relevant files and report constraints. Make no changes."},
        {"Kind":"Change","Profile":"Build","Goal":"Implement the requested changes within the user's constraints."},
        {"Kind":"Verify","Profile":"Check","Goal":"Run permitted checks and summarize the result and any gaps."}
    ])
}

/// Install once so renamed, customized or removed presets stay that way.
pub fn seed_examples(b: &mut V, routes: &V) {
    let version = b["MissionExamplesVersion"].as_u64().unwrap_or(0);
    if version >= 2 {
        return;
    }
    initialize(b, routes);
    if !Kind::Mission
        .names(b)
        .iter()
        .any(|n| n.eq_ignore_ascii_case("Three steps"))
    {
        b["MissionProfiles"]["Three steps"] =
            json!({"routes":planning(routes),"steps":starter_script()});
    }
    b["MissionExamplesVersion"] = json!(2);
    if version >= 1 {
        return;
    }
    for (name, cap, overrides) in [
        ("Fast", 5, &[("Change", "Quick"), ("Explain", "Quick")][..]),
        (
            "Advanced",
            18,
            &[
                ("Inspect", "Reason"),
                ("Verify", "Reason"),
                ("Write", "Reason"),
            ][..],
        ),
        (
            "Debugging",
            12,
            &[
                ("Inspect", "Reason"),
                ("Diagnose", "Reason"),
                ("Verify", "Check"),
            ][..],
        ),
        (
            "Design",
            10,
            &[
                ("Design", "Reason"),
                ("Write", "Reason"),
                ("Explain", "Reason"),
            ][..],
        ),
    ] {
        if Kind::Mission
            .names(b)
            .iter()
            .any(|n| n.eq_ignore_ascii_case(name))
        {
            continue;
        }
        let mut r = planning(routes);
        r["WorkflowStyle"] = json!(name);
        r["MaxTasks"] = json!(cap);
        r["AddInspection"] = json!(name != "Fast");
        r["AddVerification"] = json!(true);
        r["AddRiskReview"] = json!(true);
        if let Some(rules) = r["RulesByKind"].as_array_mut() {
            for rule in rules {
                if let Some((_, profile)) = overrides.iter().find(|(kind, _)| rule["Kind"] == *kind)
                    && rows(&routes["Profiles"])
                        .iter()
                        .any(|p| p["Name"] == *profile)
                    {
                        rule["Profile"] = json!(profile);
                    }
            }
        }
        b["MissionProfiles"][name] = json!({"routes":r});
    }
}
#[test]
fn examples_preserve_custom_profiles_and_deletions() {
    let r: V = serde_json::from_str(include_str!("../../routes.json")).unwrap();
    let mut b = json!({"Accounts":[]});
    initialize(&mut b, &r);
    b["MissionProfiles"]["Design"] = json!({"routes":planning(&r)});
    let original = b.clone();
    seed_examples(&mut b, &r);
    assert_eq!(
        b["MissionProfiles"]["Design"],
        original["MissionProfiles"]["Design"]
    );
    assert_eq!(b["ModelProfiles"], original["ModelProfiles"]);
    assert_eq!(
        b["MissionProfiles"]["Fast"]["routes"]["AddInspection"],
        false
    );
    assert!(
        rows(&b["MissionProfiles"]["Fast"]["routes"]["RulesByKind"])
            .iter()
            .any(|r| r["Kind"] == "Change" && r["Profile"] == "Quick")
    );
    b["MissionProfiles"].as_object_mut().unwrap().remove("Fast");
    seed_examples(&mut b, &r);
    assert!(b["MissionProfiles"]["Fast"].is_null());
}
