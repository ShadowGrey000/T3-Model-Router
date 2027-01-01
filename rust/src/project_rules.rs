//! Settings of a single project. They replace the shared ones when a request of
//! that project is planned, and are never written back to them.
use crate::store::{rows, s};
use anyhow::{Context, Result};
use serde_json::{Value as V, json};

/// Where the rules are saved, by project folder.
pub const KEY: &str = "Projects";

/// What a project may set on its own.
pub const FIELDS: [&str; 7] = [
    "AccountOrder", "RoutingMode", "AutoExecute", "Fallback", "AllowProviderChange", "ModelPreset", "EffortPreset",
];

fn same(a: &str, b: &str) -> bool {
    let plain = |path: &str| path.trim_end_matches(['\\', '/']).replace('/', "\\").to_lowercase();
    plain(a) == plain(b)
}

/// The name a project's rules are saved under, and the rules.
pub fn find<'a>(b: &'a V, workspace: &str) -> Option<(&'a String, &'a V)> {
    b[KEY].as_object()?.iter().find(|(key, _)| !workspace.is_empty() && same(key, workspace))
}

/// Set one rule of a project, or return it to the shared setting with null.
pub fn set(b: &mut V, workspace: &str, field: &str, value: V) {
    let key = find(b, workspace).map_or_else(|| workspace.to_owned(), |(key, _)| key.clone());
    if !value.is_null() {
        b[KEY][&key][field] = value;
        return;
    }
    let Some(all) = b.get_mut(KEY).and_then(V::as_object_mut) else { return };
    if let Some(rules) = all.get_mut(&key).and_then(V::as_object_mut) {
        rules.remove(field);
        if rules.is_empty() {
            all.remove(&key);
        }
    }
    if all.is_empty() {
        b.as_object_mut().expect("settings").remove(KEY);
    }
}

/// The settings with this project's rules in place.
pub fn apply(b: &V, workspace: &str) -> V {
    let mut own = b.clone();
    let Some((_, rules)) = find(b, workspace) else {
        return own;
    };
    for field in FIELDS {
        if let Some(value) = rules.get(field) {
            own[field] = value.clone();
        }
    }
    if rules.get("AccountOrder").is_some() {
        // An account that was removed since must not stop the project.
        let known: Vec<&V> = rows(&b["Accounts"]).iter().map(|a| &a["Alias"]).collect();
        let order: Vec<V> = rows(&rules["AccountOrder"]).iter().filter(|alias| known.contains(alias)).cloned().collect();
        own["AccountOrder"] = if order.is_empty() { b["AccountOrder"].clone() } else { json!(order) };
        let thinking = s(&own["ToolThinking"]["Account"]).to_owned();
        if !thinking.is_empty() && !rows(&own["AccountOrder"]).iter().any(|alias| *alias == thinking.as_str()) {
            own.as_object_mut().expect("settings").remove("ToolThinking");
        }
    }
    own
}

/// Check that every project can be planned with its rules.
pub fn validate(b: &V, r: &V) -> Result<()> {
    for project in b[KEY].as_object().into_iter().flat_map(|all| all.keys()) {
        crate::engine::validate(&apply(b, project), r).with_context(|| format!("Rules of project {project}"))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_project_uses_its_own_rules_and_the_shared_ones_stay() {
        let mut b = json!({"Accounts":[{"Alias":"a"},{"Alias":"b"}],"AccountOrder":["a","b"],"Fallback":"Ask",
            "ToolThinking":{"Account":"a"}});
        let shared = b.clone();
        set(&mut b, r"C:\Work\App", "AccountOrder", json!(["b", "gone"]));
        set(&mut b, r"c:\work\app\", "Fallback", json!("Off"));
        assert_eq!(b[KEY].as_object().unwrap().len(), 1);
        let own = apply(&b, "C:/Work/App");
        assert_eq!((&own["AccountOrder"], &own["Fallback"]), (&json!(["b"]), &json!("Off")));
        assert!(own.get("ToolThinking").is_none());
        assert_eq!(apply(&b, r"C:\Work\Other"), b);
        assert_eq!(apply(&b, ""), b);
        // Taking every rule back leaves no trace.
        set(&mut b, r"C:\Work\App", "AccountOrder", V::Null);
        set(&mut b, r"C:\Work\App", "Fallback", V::Null);
        assert_eq!(b, shared);
    }

    #[test]
    fn a_project_whose_accounts_are_all_gone_uses_the_shared_ones() {
        let mut b = json!({"Accounts":[{"Alias":"a"}],"AccountOrder":["a"]});
        set(&mut b, "P", "AccountOrder", json!(["gone"]));
        assert_eq!(apply(&b, "P")["AccountOrder"], json!(["a"]));
    }
}
