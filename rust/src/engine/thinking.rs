use super::domain::{Account, Settings};
use crate::store::s;
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};

pub(super) fn validate(settings: &Settings, config: &Value) -> Result<()> {
    if config.is_null() {
        return Ok(());
    }
    let account = settings.account(s(&config["Account"]))?;
    ensure!(
        settings.local.account_order.contains(&account.alias),
        "Tool thinking account must be in account priority."
    );
    ensure!(
        account.models.contains_key(s(&config["Model"])),
        "Tool thinking model is unavailable for that account."
    );
    Ok(())
}

fn target(account: &Account, model: &str, effort: &str, source: &str) -> Value {
    json!({"account":account.alias,"source":source,"delegateTarget":account.target(model, effort)})
}

pub(super) fn view(
    settings: &Settings,
    bindings: &Value,
    args: &Value,
    blocked: &[String],
) -> Result<Value> {
    let enhance = args["purpose"] == "enhance";
    let config = if enhance && !s(&bindings["Enhance"]["Account"]).is_empty() {
        &bindings["Enhance"]
    } else {
        &bindings["ToolThinking"]
    };
    let sender = &args["sender"];
    let tool = args["purpose"] == "tool" || enhance;
    let mut candidates = Vec::new();
    let mut preferred = None;
    if !sender.is_null() {
        let instance = sender["providerInstanceId"]
            .as_str()
            .filter(|v| !v.is_empty())
            .context("Missing sender provider instance.")?;
        let model = sender["model"]
            .as_str()
            .filter(|v| !v.is_empty())
            .context("Missing sender model.")?;
        preferred = settings
            .local
            .accounts
            .iter()
            .find(|a| a.instance == instance);
        if !tool {
            candidates.push(json!({"account":preferred.map(|a| a.alias.as_str()),
                "source":"sender","delegateTarget":{
                    "providerInstanceId":instance,"model":model,"options":{}
                }
            }));
        }
    }
    // An excluded account never thinks by itself. It still can as the sender or
    // when the user picked it for thinking.
    let ordered = settings
        .local
        .account_order
        .iter()
        .filter(|alias| !settings.local.excluded_accounts.contains(alias))
        .map(|alias| settings.account(alias));
    let configured = if config.is_null() {
        None
    } else {
        Some(settings.account(s(&config["Account"]))?)
    };
    if enhance && !s(&bindings["Enhance"]["Account"]).is_empty() {
        let account = configured.context("Prompt improvement account is unavailable.")?;
        let model = s(&config["Model"]);
        ensure!(account.models.contains_key(model), "Prompt improvement model is unavailable for that account.");
        let effort = s(&config["Effort"]);
        ensure!(effort.is_empty() || account.models[model].iter().any(|v| v == effort),
            "Prompt improvement effort is unavailable for that model.");
    }
    let first = ordered.clone().next().transpose()?;
    let baseline = if tool {
        configured.or(preferred).or(first)
    } else {
        preferred.or(configured).or(first)
    };
    let rules = super::preset::Rules::from(&settings.local);
    let reason = settings.routed_profile("Reason", rules.fixed)?;
    for account in configured.into_iter().map(Ok).chain(ordered) {
        let account = account?;
        // An unbound sender has no known driver. Cross-provider permission is
        // required before handing its prompt to a different instance.
        if !settings.local.policy.allow_provider_change
            && match baseline {
                Some(base)
                    if sender.is_null() || preferred.is_some() || tool && configured.is_some() =>
                {
                    base.driver != account.driver
                }
                _ => !sender.is_null() && sender["providerInstanceId"] != account.instance,
            }
        {
            continue;
        }
        let (model, effort) = rules.pick(reason, account);
        let (model, effort, source) = if configured.is_some_and(|a| a.alias == account.alias) {
            let model = s(&config["Model"]);
            let levels = &account.models[model];
            let requested_effort = if enhance { s(&config["Effort"]) } else { "" };
            let effort = levels
                .iter()
                .find(|level| level.as_str() == requested_effort)
                .or_else(|| levels.iter().find(|level| level.as_str() == effort))
                .unwrap_or(&levels[0]);
            (model, effort.as_str(), "configured")
        } else {
            (model, effort, "priority")
        };
        let (model, effort) = if enhance && source == "configured" {
            (model, effort)
        } else {
            rules.adjust(settings, account, model, effort, source == "configured")
        };
        if account.supports(model, effort)
            && !candidates.iter().any(|candidate| {
                candidate["delegateTarget"]["providerInstanceId"] == account.instance
                    && candidate["delegateTarget"]["model"] == model
            })
        {
            candidates.push(target(account, model, effort, source));
        }
    }
    candidates.retain(|c| !blocked.iter().any(|a| c["account"] == *a));
    if enhance && !s(&bindings["Enhance"]["Account"]).is_empty() {
        candidates.retain(|c| c["source"] == "configured");
    }
    // The current chat itself cannot move. Separate planning runs follow priority.
    candidates.sort_by_key(|c| {
        c["account"]
            .as_str()
            .and_then(|alias| settings.account(alias).ok())
            .map(|a| a.priority)
    });
    Ok(
        json!({"routingMode":settings.local.routing_mode,"modelPreset":settings.local.model_preset,
        "missionProfile": (settings.local.routing_mode == super::RoutingMode::Mission).then(||crate::mission_profiles::Kind::Mission.active(bindings)),
        "configured":config,"quotaLimited":blocked,"candidates":candidates}),
    )
}
