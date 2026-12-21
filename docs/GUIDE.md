# User guide

The desktop app, the CLI and T3 chats share the same settings. Click **Save changes** in the app to apply an edit. Edits apply to new requests. The current request keeps the settings it was planned with.

[General](#general) · [Accounts](#accounts) · [Models](#models) · [Mission](#mission) · [Usage](#usage) · [History](#history) · [T3 chat](#t3-chat) · [CLI](#cli) · [Settings file](#settings-file)

## General

General draws what happens to a prompt, with the settings of each step beside it. The map redraws as you change a setting, before you save. Violet dashed boxes are choices the AI makes, green ones follow your settings, and gold ones wait for you or show what happens on a limit. Type your own example prompt to see its path. The example uses local rules, so the AI may split a real request differently.

Switch to **Real time** to follow a routed prompt, the tasks it becomes and the account, model and effort for each task. Pick a project to follow it, or use **Latest activity**. The map updates as the router receives calls. When T3 identifies the active chat, you can also see its latest assistant message. **Default** returns to the preview.

Use **Improve prompts with AI** to rewrite new requests automatically. Choose styles and add your own guidance. In Prompt mode, the worker receives the rewritten text. In Auto and Mission, your original wording takes priority if the two differ.

**Improve this prompt now** tries the example once, even with automatic improvement off. If asked, enter a T3 project folder or ID. This sends the example to a separate **Prompt enhancer** chat using the Tool thinking selection and consumes quota. Choose **Copy** to reuse the result. **Clear** removes the preview from the app. T3 keeps its own chat.

### How requests run

| Mode | “Implement a cache and test it” |
| --- | --- |
| **Prompt** | One account and model receive your prompt and reply normally |
| **Auto** | Two tasks: Build implements, Check tests. A single action stays one task |
| **Mission** | The workflow selected in **Mission** runs in order |

### Who chooses

| Switch | AI decides | Adjustable | Off |
| --- | --- | --- | --- |
| **Route between accounts** | The AI picks between accounts of the same priority | Each kind of task follows your order in **Models → Custom** | Tasks start on the first free account |
| **Route between models** | The AI picks the model and effort | Presets, or your own table in **Models → Custom** | One model for each account |

**AI decides** uses the model in your current T3 chat. It reads the request and the eligible choices, and the router checks its answer before saving. This uses some of that chat's context and tokens. It does not start a separate planning run. When the AI picks an account, model or effort, it also splits the prompt.

**Local rules** use task keywords, risk terms and the length of the request. They can miss implied actions. Use Mission when you need a fixed sequence.

### Other switches

| Switch | On | Off |
| --- | --- | --- |
| **Automatic routing** | T3 chats plan new coding requests through the router | The router runs only when you ask |
| **Run without asking** | New plans start right away | You approve each plan |
| **Account switching** | Work can move to another account when one hits its limit | The task stops |
| **Ask before switching** | You confirm each move | Moves happen by themselves |
| **Quota rerouting** | Accounts that T3 reports as out of quota are skipped | Reports are ignored. A limit that stopped a run still counts |
| **Provider change** | Tasks can move to another provider | Tasks stay with the first account's provider |

## Accounts

The app lists the accounts enabled in T3 Code. Choose **Add to priority** beside a new one. An account listed here is not necessarily signed in.

- **Priority.** New tasks try High first, then Medium, then Low. Drag a row or use its arrows to order accounts within a tier.
- **Budget.** The number is a soft token budget. Work prefers an account with room. Zero turns it off.
- **Remove.** The minus button takes an account out of priority and keeps its settings.
- **Models.** Accounts get the models T3 Code lists. OpenRouter and other gateways use the custom models set in T3 Code. The app asks for a model ID only when T3 Code lists none.

## Models

**Tool thinking** sets the account and model for tasks that think in their own run. Planning still starts in your chat.

In **AI model picker**, choose whether the AI decides the account, model or effort. Pick **Balanced**, **Best quality**, **Fastest** or **Save quota**, and add guidance if needed. Expand the model list to exclude individual models from AI picks. Keep at least one enabled per account.

### Presets

Each preset applies to every kind of task. **All classes** shows the result for each account, with changes in green.

| Model preset | Effect | Effort preset | Effect |
| --- | --- | --- | --- |
| Default | Built-in model of each class | Default | Built-in effort of each class |
| Auto | The AI picks | Auto | The AI picks |
| Custom | Your table | Custom | Your table |
| Light | One tier down | Lower | One level down |
| High | One tier up | Higher | One level up |
| Ultra | Two tiers up | Extra, Ultra | Two or three levels up |
| Max | Highest tier | Max | Four levels up |

Tiers follow the models an account uses for Quick, Survey, Reason, Build, Check and Critical, in that order. Effort goes through low, medium, high, xhigh, max and ultra, within what the model supports. Persistent and Claude's ultrathink are never chosen by a preset. For Claude, **default** sends no effort and counts as the level T3 Code normally uses. Higher settings can use more tokens.

### Custom

Pick a kind of task, then set the model and effort of each account and put the accounts in order. The top account has the most priority. Changing something here turns on that part of Custom. **Reset** returns the class to the built-in choices.

With **Auto**, the table is a suggestion to the AI. It is used as shown when a task runs on another account than the AI chose, for scripted steps without a model, for tool thinking and in offline previews.

## Mission

The steps each prompt follows in Mission mode. The switch at the top turns the mode on.

- **Workflow.** *Default*, *Fast*, *Advanced*, *Debugging* and *Design* build steps from the request. *Three steps* is an ordered script.
- **Edit the prompts.** Turns a workflow into an ordered script you can edit, with 1 to 18 steps. Each step has its own prompt and class. Each receives the original request and the earlier results.
- **Pin.** Choose an account on a step to fix its model and effort. The account must be in your priority list. A pinned step does not switch accounts.
- **New** makes a named copy, **Rename** and **Remove** manage it.

## Usage

Remaining limits for each account with their reset times, as reported by T3 Code. They can be a few minutes old. **Refresh usage** asks again and clears limits that have reset. **Token details** shows estimates for the current request.

Token counts and budgets are local estimates. They improve as finished runs report their real totals.

## History

Turn **Save history** off and click **Save changes** to stop archiving prompts and results. Each project keeps its current request and live activity so you can resume work. Switching saving back on leaves requests made while it was off out of the archive. **Delete saved history** removes the router's saved past prompts and results. It leaves T3 chats alone.

**Edit, preview and run** can add, change or reorder tasks, change the request's policy, clear limits, and preview each task with **Dry run**.

**Run** sends tasks to an idle thread of the project set in `bindings.local.json`. This uses account quota and can change that thread's model. If the result of a send is uncertain, the task stays in Review until you have checked the thread.

## T3 chat

Use the arrows on the right of a chat to jump between prompts, or point at the counter to pick a prompt from the list. A **+** means more prompts are available through **Load earlier prompts**. The **Running now** card shows the active account, model and effort. Click the compact card to expand it in a narrow window.

With automatic routing on, send a request as usual. You can also ask for one thing at a time:

- “Plan this with the model router, but don't run it.”
- “Use Mission mode for this one.”
- “Show my routing settings.”
- “Run step 2 on the Studio account.”

| Tool | Use |
| --- | --- |
| `router_plan` | Plan a request, or submit the AI's choices |
| `router_next_dispatch` | Get the next task's account, model, effort and prompt |
| `router_record_result` | Report a result and get the next action |
| `router_show` | Show the plan |
| `router_override`, `router_task_edit` | Change a task, or add, remove and move tasks |
| `router_policy` | Change the settings of the current request |
| `router_mode` | Read or change the defaults for all projects |
| `router_accounts` | List accounts, models and efforts |
| `router_thinking` | Get the targets for a separate thinking run |

### AI decisions

When the AI makes choices, `router_plan` first returns `action=choose_routes` with the eligible accounts, models, efforts and a revision. The chat calls it again with the same arguments plus `aiDecision`, in the format of `schemas/ai-route.json`. `choose` names the parts the AI decides. For the others it answers `preset`. If the request, settings or project changed in between, the revision is stale and the chat has to ask again.

## CLI

Run these in the install folder. `RouterCli.exe --help` lists every option.

```powershell
.\Preview.exe --json "Inspect the code and add tests"
.\RouterCli.exe accounts
.\RouterCli.exe --workspace Demo plan "Implement search and test it"
.\RouterCli.exe --workspace Demo dry-run --all
```

Preview and dry run send nothing. `plan` saves a plan, so the example uses a separate workspace name.

Change the defaults with `mode`:

```powershell
.\RouterCli.exe mode --routing-mode Auto --auto-route true
.\RouterCli.exe mode --model-preset Ultra --effort-preset Higher
.\RouterCli.exe mode --account-routing Custom --class-order Build=studio,codex
.\RouterCli.exe mode --priority codex=High --priority studio=Medium
.\RouterCli.exe mode --fallback Ask --allow-provider-change true
.\RouterCli.exe mode --model-routing false --quota-rerouting false
.\RouterCli.exe mode --improve-prompts true --history false
```

`connect-t3` and `disconnect-t3` add and remove the router in T3 Code's settings. The installer uses them. Close T3 Code first.

For a plan with AI choices, run `plan` once, then again with `--ai-decision FILE`. Use `--ai-routing false` to plan with local rules.

## Settings file

`bindings.local.json` in the router folder holds your settings. The app edits it for you. Close the app before you edit it by hand.

| Field | Meaning |
| --- | --- |
| `Accounts` | `Alias`, `Instance` in T3 Code, `Driver`, `Label`, `Models` with their efforts, `Priority`, `SoftTokenBudget` |
| `AccountOrder` | The accounts in use, in order |
| `AccountRouting`, `ClassOrder` | `Off`, `Ai` or `Custom`, and the order for each class |
| `ModelPreset`, `EffortPreset` | The presets |
| `AiPicker` | Preference, guidance and models excluded from AI picks |
| `Enhance`, `KeepHistory` | Prompt improvement settings and the history switch |
| `RoutingMode` | `Prompt`, `Auto` or `Mission` |
| `Fallback` | `Off`, `Ask` or `Automatic` |
| `ProjectId`, `Workspace` | The T3 project for live runs from the app and CLI |

Settings from earlier versions are converted when the desktop app starts. Update all programs together, because older ones reject the new values.

A project can have its own request settings through `router_policy`. **History → Edit, preview and run → Request policy → Use saved defaults** returns to the shared ones.
