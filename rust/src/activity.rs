//! What the router is doing now, for the Live view. Each tool call adds to the
//! latest request of its project. The caller holds the root lock.
use crate::store::{Store, atomic, prompt, read, rows, s};
use anyhow::Result;
use serde_json::{Value as V, json};
use std::path::{Path, PathBuf};

const PROJECTS: usize = 12;
const EVENTS: usize = 60;

pub fn file(root: &Path) -> PathBuf {
    root.join("missions").join("live.local.json")
}

/// The latest request of each project, the most recently active first.
pub fn requests(root: &Path) -> Vec<V> {
    read(&file(root)).ok().map(|v| rows(&v["requests"]).to_vec()).unwrap_or_default()
}

pub(crate) fn record(st: &Store, name: &str, args: &V, result: &Result<V>) {
    if !matches!(
        name,
        "router_plan" | "router_next_dispatch" | "router_record_result" | "router_override" | "router_task_edit"
    ) {
        return;
    }
    let write = || -> Result<()> {
        let mut list = requests(&st.root);
        let at = list.iter().position(|r| r["workspace"] == st.key.as_str());
        let mut request = at.map_or(V::Null, |i| list.remove(i));
        let saved = if name == "router_plan" { V::Null } else { st.mission().unwrap_or_default() };
        // A plan from an older version, or one pushed out by other projects. An edit
        // can change the prompt of a plan that has a record.
        let edit = matches!(name, "router_override" | "router_task_edit");
        let missing = request.is_null() || !edit && request["prompt"] != *prompt(&saved);
        if missing && saved.is_object() && result.is_ok() {
            request = resume(&saved);
        }
        let now = json!(chrono::Local::now().to_rfc3339());
        if !step(&mut request, name, args, result, &now) {
            return Ok(());
        }
        request["workspace"] = json!(st.key);
        if request["run"].is_object() {
            request["run"]["thread"] = saved["ThreadId"].clone();
        }
        request["updated"] = now;
        if let Some(events) = request["events"].as_array_mut() {
            events.drain(..events.len().saturating_sub(EVENTS));
        }
        list.insert(0, request);
        list.truncate(PROJECTS);
        // Long prompts can reach the shared file size limit before that.
        while list.len() > 1 && serde_json::to_vec_pretty(&list)?.len() > 900_000 {
            list.pop();
        }
        std::fs::create_dir_all(st.root.join("missions"))?;
        atomic(&file(&st.root), &json!({"requests":list}))
    };
    if let Err(e) = write() {
        eprintln!("Live view not updated: {e:#}");
    }
}

fn event(request: &mut V, now: &V, kind: &str, text: impl Into<String>, step: &V) {
    if !request["events"].is_array() {
        request["events"] = json!([]);
    }
    request["events"]
        .as_array_mut()
        .expect("just set")
        .push(json!({"at":now,"kind":kind,"text":text.into(),"step":step}));
}

/// Follow a saved plan that has no record of its own yet.
fn resume(saved: &V) -> V {
    let mut request = json!({"started":saved["PlannedAt"],"mode":saved["RoutingMode"],"events":[],
        "phase":if saved["AutoExecute"] == "ConfirmFirst" { "approval" } else { "planned" }});
    words(&mut request, &saved["OriginalPrompt"], &saved["Objective"]);
    request
}

/// The prompt as the user sent it, and as the AI improved it.
fn words(request: &mut V, original: &V, objective: &V) {
    let improved = original.is_string();
    request["prompt"] = if improved { original } else { objective }.clone();
    request["improved"] = if improved { objective.clone() } else { V::Null };
    request["improving"] = json!(false);
}

/// Start over for a new prompt. The same prompt keeps its events, so a second
/// planning call continues the first.
fn begin(request: &mut V, args: &V, now: &V) {
    let text = &args["mission"];
    if request["prompt"] == *text && matches!(s(&request["phase"]), "choosing" | "refused") {
        return;
    }
    *request = json!({"prompt":text,"started":now,"events":[]});
    event(request, now, "prompt", "Prompt received", &V::Null);
}

/// Returns false when the call says nothing about progress.
fn step(request: &mut V, name: &str, args: &V, result: &Result<V>, now: &V) -> bool {
    let result = match result {
        Ok(result) => result,
        Err(e) => {
            // A refused choice is part of planning. Other errors change nothing.
            if name != "router_plan" || !args["mission"].is_string() {
                return false;
            }
            begin(request, args, now);
            request["phase"] = json!("refused");
            event(request, now, "warn", format!("{e:#}"), &V::Null);
            return true;
        }
    };
    let number = &args["step"];
    match name {
        "router_plan" => {
            begin(request, args, now);
            if result["action"] == "choose_routes" {
                let improve = result["improvePrompt"].is_string();
                request["phase"] = json!("choosing");
                request["improving"] = json!(improve);
                let text = if improve {
                    "Chat AI is improving the prompt and choosing models"
                } else {
                    "Chat AI is choosing tasks, accounts and models"
                };
                event(request, now, "ai", text, &V::Null);
                return true;
            }
            let tasks = rows(&result["tasks"]).len();
            let waits = result["autoExecute"] == "ConfirmFirst";
            words(request, &result["originalPrompt"], &result["objective"]);
            if result["originalPrompt"].is_string() {
                event(request, now, "ai", "Chat AI improved the prompt", &V::Null);
            }
            request["mode"] = result["routingMode"].clone();
            request["phase"] = json!(if waits { "approval" } else { "planned" });
            let count = if tasks == 1 { "1 task".to_owned() } else { format!("{tasks} tasks") };
            let next = if waits { ". Waiting for your approval in the chat" } else { "" };
            event(request, now, "plan", format!("Plan ready: {count}{next}"), &V::Null);
        }
        "router_next_dispatch" => {
            if result["finished"] == true {
                request["phase"] = json!("done");
                return true;
            }
            let run = json!({"step":result["step"],"account":result["account"],"target":result["delegateTarget"],"since":now});
            let same = |key: &str| request["run"][key] == run[key];
            if request["phase"] == "running" && same("step") && same("account") && same("target") {
                return false;
            }
            request["phase"] = json!("running");
            event(request, now, "run", format!("Task {} started", result["step"]), &result["step"]);
            let events = request["events"].as_array_mut().expect("just added");
            let last = events.last_mut().expect("just added");
            last["account"] = run["account"].clone();
            last["model"] = run["target"]["model"].clone();
            request["run"] = run;
        }
        "router_record_result" => {
            let action = s(&result["action"]);
            let outcome = s(&args["outcome"]).to_ascii_lowercase();
            let (kind, text) = match outcome.as_str() {
                "done" => ("done", format!("Task {number} finished")),
                "limit" => ("warn", format!("Task {number} hit a usage limit")),
                "blocked" => ("warn", format!("Task {number} is blocked and needs you")),
                _ => ("error", format!("Task {number} failed")),
            };
            event(request, now, kind, text, number);
            let events = request["events"].as_array_mut().expect("just added");
            events.last_mut().expect("just added")["account"] = args["account"].clone();
            request["phase"] = json!(match action {
                "continue" => "between",
                "mission_complete" => "done",
                "retry_with_fallback" => "switching",
                "ask_user" => "approval",
                _ => "stopped",
            });
            if result["nextAccount"].is_string() {
                let verb = if action == "ask_user" { "Asks to move" } else { "Moving" };
                event(request, now, "plan", format!("{verb} task {number} to the next account"), number);
                let events = request["events"].as_array_mut().expect("just added");
                events.last_mut().expect("just added")["account"] = result["nextAccount"].clone();
            }
            request["run"] = V::Null;
            if action == "mission_complete" {
                event(request, now, "done", "All tasks finished", &V::Null);
            }
        }
        _ => {
            // In Prompt mode an edit changes the prompt itself.
            if result["objective"].is_string() {
                words(request, &result["originalPrompt"], &result["objective"]);
            }
            event(request, now, "plan", "Plan edited", number);
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn play(calls: &[(&str, V, Result<V>)]) -> V {
        let mut request = V::Null;
        for (name, args, result) in calls {
            step(&mut request, name, args, result, &json!("now"));
        }
        request
    }
    fn texts(request: &V) -> Vec<&str> {
        rows(&request["events"]).iter().map(|e| s(&e["text"])).collect()
    }

    #[test]
    fn a_request_is_followed_from_the_prompt_to_the_last_result() {
        let ask = json!({"mission":"Fix it"});
        let target = |instance| json!({"providerInstanceId":instance,"model":"m"});
        let calls = [
            ("router_plan", ask.clone(), Ok(json!({"action":"choose_routes","improvePrompt":"…"}))),
            ("router_plan", ask.clone(), Err(anyhow::anyhow!("Ineligible"))),
            ("router_plan", ask, Ok(json!({"tasks":[{},{}],"objective":"Fix the bug","originalPrompt":"Fix it","routingMode":"Auto","autoExecute":"Automatic"}))),
            ("router_next_dispatch", json!({}), Ok(json!({"step":1,"account":"a","delegateTarget":target("a")}))),
            ("router_next_dispatch", json!({}), Ok(json!({"step":1,"account":"a","delegateTarget":target("a")}))),
            ("router_record_result", json!({"step":1,"account":"a","outcome":"limit"}), Ok(json!({"action":"retry_with_fallback","nextAccount":"b"}))),
        ];
        let request = play(&calls);
        assert_eq!(request["phase"], "switching");
        assert_eq!((s(&request["prompt"]), s(&request["improved"])), ("Fix it", "Fix the bug"));
        assert_eq!(texts(&request), [
            "Prompt received",
            "Chat AI is improving the prompt and choosing models",
            "Ineligible",
            "Chat AI improved the prompt",
            "Plan ready: 2 tasks",
            "Task 1 started",
            "Task 1 hit a usage limit",
            "Moving task 1 to the next account",
        ]);
        let mut request = request;
        step(&mut request, "router_next_dispatch", &json!({}), &Ok(json!({"step":1,"account":"b","delegateTarget":target("b")})), &json!("later"));
        assert_eq!((s(&request["phase"]), s(&request["run"]["account"])), ("running", "b"));
        step(&mut request, "router_record_result", &json!({"step":1,"account":"b","outcome":"done"}), &Ok(json!({"action":"mission_complete"})), &json!("later"));
        assert_eq!(request["phase"], "done");
        assert!(request["run"].is_null());
        // The next prompt starts a new record.
        step(&mut request, "router_plan", &json!({"mission":"Other"}), &Ok(json!({"action":"choose_routes"})), &json!("later"));
        assert_eq!(texts(&request).len(), 2);
    }

    #[test]
    fn a_plan_without_a_record_is_picked_up_and_edits_change_the_prompt() {
        let dir = tempfile::tempdir().unwrap();
        let st = Store::new(dir.path(), "C:\\one").unwrap();
        let saved = json!({"Objective":"Fix the bug","OriginalPrompt":"fix it","RoutingMode":"Prompt","AutoExecute":"ConfirmFirst","PlannedAt":"then"});
        st.save(&saved).unwrap();
        record(&st, "router_next_dispatch", &json!({}), &Ok(json!({"step":1,"account":"a","delegateTarget":{}})));
        let request = &requests(dir.path())[0];
        assert_eq!((s(&request["prompt"]), s(&request["improved"])), ("fix it", "Fix the bug"));
        assert_eq!((s(&request["started"]), s(&request["mode"]), s(&request["phase"])), ("then", "Prompt", "running"));
        assert_eq!(texts(request), ["Task 1 started"]);
        // The edited prompt is the saved one, so the record keeps its events.
        st.save(&json!({"Objective":"Other","RoutingMode":"Prompt"})).unwrap();
        record(&st, "router_override", &json!({"step":1,"goal":"Other"}), &Ok(json!({"objective":"Other","originalPrompt":null})));
        let request = &requests(dir.path())[0];
        assert_eq!((s(&request["prompt"]), &request["improved"]), ("Other", &V::Null));
        assert_eq!(texts(request), ["Task 1 started", "Plan edited"]);
        // A record of an earlier prompt does not take over the events of this one.
        st.save(&json!({"Objective":"Third","RoutingMode":"Prompt","AutoExecute":"Automatic"})).unwrap();
        record(&st, "router_record_result", &json!({"step":1,"account":"a","outcome":"done"}), &Ok(json!({"action":"mission_complete"})));
        let request = &requests(dir.path())[0];
        assert_eq!((s(&request["prompt"]), s(&request["phase"])), ("Third", "done"));
        assert_eq!(texts(request), ["Task 1 finished", "All tasks finished"]);
        // A choice answered with local rules is no longer being improved.
        let request = play(&[
            ("router_plan", json!({"mission":"Fix it"}), Ok(json!({"action":"choose_routes","improvePrompt":"…"}))),
            ("router_plan", json!({"mission":"Fix it"}), Ok(json!({"tasks":[{}],"objective":"Fix it"}))),
        ]);
        assert_eq!(request["improving"], false);
    }

    #[test]
    fn long_prompts_do_not_stop_the_record() {
        let dir = tempfile::tempdir().unwrap();
        let long = "\u{754c}".repeat(24_000);
        for project in 0..PROJECTS {
            let st = Store::new(dir.path(), &format!("C:\\{project}")).unwrap();
            let plan = json!({"tasks":[{}],"objective":long,"originalPrompt":long});
            record(&st, "router_plan", &json!({"mission":long}), &Ok(plan));
            assert_eq!(requests(dir.path())[0]["workspace"], format!("C:\\{project}"));
        }
        assert!(requests(dir.path()).len() > 1);
    }

    #[test]
    fn one_file_keeps_the_latest_request_of_each_project() {
        let dir = tempfile::tempdir().unwrap();
        for project in ["C:\\one", "C:\\two", "C:\\one"] {
            let st = Store::new(dir.path(), project).unwrap();
            record(&st, "router_plan", &json!({"mission":project}), &Ok(json!({"action":"choose_routes"})));
            record(&st, "router_mode", &json!({}), &Ok(json!({})));
        }
        let list = requests(dir.path());
        assert_eq!(list.iter().map(|r| s(&r["workspace"])).collect::<Vec<_>>(), ["C:\\one", "C:\\two"]);
        assert_eq!(list[0]["phase"], "choosing");
    }
}
