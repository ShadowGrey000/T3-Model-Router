//! Other languages, retries after a failed check, parallel steps and expiring quota.
use super::call;
use serde_json::{Value, json};

struct Harness {
    bindings: Value,
    routes: Value,
    mission: Value,
}

impl Harness {
    /// Local rules in Mission mode that run without asking.
    fn new() -> Self {
        let mut bindings: Value = serde_json::from_str(include_str!("../../../bindings.example.json")).unwrap();
        bindings["AiRouting"] = json!(false);
        bindings["RoutingMode"] = json!("Auto");
        bindings["AutoExecute"] = json!("Automatic");
        let mut routes: Value = serde_json::from_str(include_str!("../../../routes.json")).unwrap();
        routes.as_object_mut().unwrap().remove("WorkflowStyle");
        Self { bindings, routes, mission: Value::Null }
    }

    fn call(&mut self, name: &str, args: Value) -> anyhow::Result<Value> {
        call(name, &args, &mut self.bindings, &self.routes, &mut self.mission)
    }

    fn kinds(&mut self, prompt: &str) -> Vec<String> {
        self.mission = Value::Null;
        let plan = self.call("router_plan", json!({"mission":prompt})).unwrap();
        plan["tasks"].as_array().unwrap().iter().map(|t| t["kind"].as_str().unwrap().to_owned()).collect()
    }

    /// Finish a step as the router itself would run it.
    fn finish(&mut self, outcome: &str) -> Value {
        let dispatch = self.call("router_next_dispatch", json!({})).unwrap();
        self.call("router_record_result", json!({
            "step":dispatch["step"],"account":dispatch["account"],"outcome":outcome,"handoff":"Notes."
        })).unwrap()
    }
}

#[test]
fn prompts_in_other_languages_split_into_the_same_tasks() {
    let mut h = Harness::new();
    for prompt in [
        "Arregla el botón de inicio y después prueba el formulario",
        "Por favor, corrige el error y comprueba la página",
        "Corrige le bouton d'accueil et vérifie le formulaire",
        "Behebe den Fehler im Menü und prüfe das Formular",
        "Corrija o botão inicial e depois teste o formulário",
        "Correggi il pulsante e verifica il modulo",
        "أصلح زر البداية واختبر النموذج",
        "من فضلك أصلح الخطأ، ثم تحقق من الصفحة",
    ] {
        assert_eq!(h.kinds(prompt), ["Change", "Verify"], "{prompt}");
    }
    for prompt in ["¿Cómo funciona el analizador?", "Pourquoi le test échoue ?", "Warum ist das langsam?", "كيف يعمل المحلل؟"] {
        assert_eq!(h.kinds(prompt), ["Explain"], "{prompt}");
    }
    assert_eq!(h.kinds("Kannst du bitte den Fehler im Menü beheben?"), ["Change"]);
}

#[test]
fn restrictions_in_other_languages_keep_steps_read_only() {
    let mut h = Harness::new();
    for prompt in [
        "Mejora el analizador. Solo lectura.",
        "Améliore l'analyseur, sans rien modifier.",
        "Verbessere den Parser. Ändere nichts.",
        "Migliora il parser, sola lettura.",
        "Melhore o analisador, somente leitura.",
        "حسن المحلل، للقراءة فقط.",
    ] {
        assert_eq!(h.kinds(prompt), ["Design"], "{prompt}");
    }
    assert_eq!(h.kinds("Arregla el botón y ejecuta las pruebas. Sin pruebas."), ["Change"]);
    // A limit on part of the code is no reason to stop editing.
    assert_eq!(h.kinds("Arregla el botón sin cambiar la API"), ["Change"]);
}

#[test]
fn risky_words_in_other_languages_use_the_critical_class() {
    let mut h = Harness::new();
    for prompt in ["Cambia la autenticación", "Ändere die Authentifizierung", "غير كلمة المرور"] {
        h.kinds(prompt);
        assert_eq!(h.mission["Tasks"][0]["Profile"], "Critical", "{prompt}");
    }
}

#[test]
fn ai_plans_an_unrecognized_prompt_only_when_the_user_allows_it() {
    let mut h = Harness::new();
    let odd = json!({"mission":"Zzz qwerty asdf"});
    assert!(h.call("router_plan", odd.clone()).unwrap()["tasks"].is_array());
    h.call("router_mode", json!({"askAiWhenUnsure":true})).unwrap();
    h.mission = Value::Null;
    assert_eq!(h.call("router_plan", odd).unwrap()["action"], "choose_routes");
    assert!(h.call("router_plan", json!({"mission":"Fix the button"})).unwrap()["tasks"].is_array());
    assert!(h.call("router_plan", json!({"mission":"Zzz qwerty asdf","aiRouting":false})).unwrap()["tasks"].is_array());
}

#[test]
fn switches_start_with_their_defaults_and_save_on_their_own() {
    let mut h = Harness::new();
    let mode = h.call("router_mode", json!({})).unwrap();
    assert_eq!((&mode["learnFromResults"], &mode["escalateOnFailure"]), (&json!(true), &json!(false)));
    let mode = h.call("router_mode", json!({"learnFromResults":false,"useExpiringQuota":true})).unwrap();
    assert_eq!((&mode["learnFromResults"], &mode["useExpiringQuota"]), (&json!(false), &json!(true)));
    assert_eq!(h.bindings["LearnFromResults"], false);
    assert!(h.bindings.get("ParallelReadOnly").is_none());
    assert!(h.call("router_mode", json!({"parallelReadOnly":"yes"})).is_err());
}

#[test]
fn a_failed_check_sends_the_work_back_once_with_the_strongest_class() {
    let mut h = Harness::new();
    h.kinds("Fix the button, then test the form");
    h.finish("done");
    let plain = h.call("router_next_dispatch", json!({})).unwrap();
    assert!(!plain["prompt"].as_str().unwrap().contains("outcome \"failed\""));

    h.call("router_mode", json!({"escalateOnFailure":true})).unwrap();
    let check = h.call("router_next_dispatch", json!({})).unwrap();
    assert!(check["prompt"].as_str().unwrap().contains("outcome \"failed\""));
    let result = h.finish("failed");
    assert_eq!((&result["action"], &result["escalated"], &result["nextStep"]), (&json!("continue"), &json!(true), &json!(3)));
    let tasks = h.mission["Tasks"].as_array().unwrap();
    assert_eq!(tasks.len(), 4);
    assert_eq!((&tasks[1]["State"], &tasks[2]["Profile"], &tasks[3]["Goal"]), (&json!("Done"), &json!("Critical"), &tasks[1]["Goal"]));
    let fix = h.call("router_next_dispatch", json!({})).unwrap();
    assert!(fix["prompt"].as_str().unwrap().contains("Handoff: Notes."));
    assert_eq!(h.finish("done")["action"], "continue");
    // The repeat may not start another round.
    let result = h.finish("failed");
    assert_eq!((&result["action"], &result["state"]), (&json!("stop"), &json!("Review")));
    assert_eq!(h.mission["Tasks"].as_array().unwrap().len(), 4);
}

#[test]
fn a_retry_waits_for_approval_and_raises_the_effort_of_the_same_model() {
    let mut h = Harness::new();
    h.call("router_mode", json!({"escalateOnFailure":true,"autoExecute":"ConfirmFirst","order":["personal"]})).unwrap();
    h.kinds("Fix the button, then test the form");
    h.call("router_override", json!({"step":1,"profile":"Critical"})).unwrap();
    h.finish("done");
    let ran = h.mission["Tasks"][0]["RanOn"].clone();
    let result = h.finish("failed");
    assert_eq!((&result["action"], result["nextAccount"].is_null()), (&json!("ask_user"), true));
    let fix = h.call("router_next_dispatch", json!({})).unwrap();
    assert_eq!(fix["delegateTarget"]["model"], ran["model"]);
    assert_ne!(fix["delegateTarget"]["options"]["reasoningEffort"], ran["effort"]);
}

#[test]
fn only_a_check_can_fail_and_only_after_a_change() {
    let mut h = Harness::new();
    h.call("router_mode", json!({"escalateOnFailure":true})).unwrap();
    h.kinds("Explain the parser");
    assert!(h.finish("failed")["message"].as_str().unwrap().contains("blocked"));
    h.kinds("Test the form");
    assert_eq!(h.finish("failed")["action"], "stop");
    assert_eq!(h.mission["Tasks"].as_array().unwrap().len(), 1);
}

#[test]
fn read_only_steps_in_a_row_are_named_as_parallel() {
    let mut h = Harness::new();
    h.kinds("Inspect the parser, then explain the lexer, then review the tests, then fix the button");
    assert!(h.call("router_next_dispatch", json!({})).unwrap()["parallelSteps"].is_null());
    h.call("router_mode", json!({"parallelReadOnly":true})).unwrap();
    assert_eq!(h.call("router_next_dispatch", json!({})).unwrap()["parallelSteps"], json!([2, 3]));
    // Each one can be fetched and recorded on its own, in any order.
    for step in [3, 1, 2] {
        let d = h.call("router_next_dispatch", json!({"step":step})).unwrap();
        h.call("router_record_result", json!({"step":step,"account":d["account"],"outcome":"done","handoff":""})).unwrap();
    }
    assert!(h.call("router_next_dispatch", json!({})).unwrap()["parallelSteps"].is_null());
}

#[test]
fn expiring_quota_goes_first_between_accounts_of_equal_priority() {
    let mut h = Harness::new();
    h.call("router_mode", json!({"order":["personal","backup_codex"]})).unwrap();
    let start = |h: &mut Harness| {
        h.mission = Value::Null;
        h.call("router_plan", json!({"mission":"Fix the button","expiringQuota":["backup_codex"]})).unwrap();
        h.call("router_next_dispatch", json!({})).unwrap()["account"].as_str().unwrap().to_owned()
    };
    assert_eq!(start(&mut h), "personal");
    h.call("router_mode", json!({"useExpiringQuota":true})).unwrap();
    assert_eq!(start(&mut h), "backup_codex");
    h.call("router_mode", json!({"priorities":{"personal":"High"}})).unwrap();
    assert_eq!(start(&mut h), "personal");
}
