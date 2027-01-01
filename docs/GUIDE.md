# User guide

The desktop app, the CLI and T3 chats share the same settings. Click **Save changes** in the app, or press **Ctrl+S**, to apply an edit. **Auto-route** in the sidebar saves at once. **Ctrl+1** to **Ctrl+9** open the pages and **F5** reads everything again. Edits apply to new requests. The current request keeps the settings it was planned with.

[General](#general) · [Accounts](#accounts) · [Models](#models) · [Mission](#mission) · [Projects](#projects) · [Usage](#usage) · [History](#history) · [Insights](#insights) · [T3 chat](#t3-chat) · [CLI](#cli) · [App settings](#app-settings) · [Settings file](#settings-file)

## General

General draws what happens to a prompt, with the settings of each step beside it. The map redraws as you change a setting, before you save. Violet dashed boxes are choices the AI makes, green ones follow your settings, and gold ones wait for you or show what happens on a limit. Type your own example prompt to see its path. The example uses local rules, so the AI may split a real request differently.

Switch to **Real time** to track routed requests across projects and chats. **All activity** opens with **Live** requests. **By project** groups cards by project. **By chat** follows a selected conversation across requests. **Latest activity** shows the most recently updated matching request. **Focus mode** opens a single request. **Default** returns to the preview.

Select **Live**, **History** or **Both**. Click a summary counter to filter by that metric. Search project names and paths, chat names, prompts, task descriptions, accounts and models. Open **Filters** to narrow results by project, chat, account, provider, model, effort, routing mode, execution status, request state or time. Sort, pin requests or freeze their order while they update. **Reset filters** clears the selected filters and search.

Choose **Compact** or **Detailed** and expand the cards you want to compare. Each card has its own execution map, **Tasks** and **Timeline**. Token usage is marked as reported, estimated or unavailable. The dashboard remembers its view, filters, layout, pins and expanded cards. Search text stays in memory while **Save history** is off.

**Open chat** uses the canonical link for the matching chat when the T3 CLI supplies one. Otherwise, the dashboard shows the project and chat ID for manual navigation. A local request without trusted chat metadata displays **No linked chat**. The dashboard tracks router requests and can reconcile matching T3 runs. Lost observations can leave a request marked **Stale**.

Use **Improve prompts with AI** to rewrite new requests automatically. Choose its account, model, effort, styles and guidance. With automatic acceptance off, review the original and improved text before sending. Choose **Enhance manually** to turn automatic improvement off and show an Enhance prompt button beside the paperclip in T3 Code. The button uses the same settings, previews both versions and replaces only the draft text when you choose Replace draft; it does not send the message or remove attachments. In Prompt mode, an automatically improved prompt is sent to the worker. In Auto and Mission, your original wording takes priority if the two differ.

**Improve this prompt now** tries the example once, even with automatic improvement off. If asked, enter a T3 project folder or ID. This sends the example to a separate chat named **Router internal: Prompt enhancer**, hidden in the sidebar, using the Tool thinking selection and consumes quota. Choose **Copy** to reuse the result. **Clear** removes the preview from the app. T3 keeps its own chat.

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

**AI decides** in automatic desktop routing uses a separate conversation in the same project, named **Router internal: Prompt planning** and archived when planning ends, with the configured initial thinking policy. When prompt improvement is enabled, the same classification request uses the tool thinking policy. The router validates the JSON decision through the Rust engine before the original chat starts a turn. Local rules perform the same preflight without a model call. In manual MCP routing, the chat model still supplies the decision.

**Local rules** use task keywords, risk terms and the length of the request. They can miss implied actions. Use Mission when you need a fixed sequence.

With local rules, **Ask AI when unsure** lets your chat's model split a prompt in which the rules recognize nothing. The rules read English, Spanish, French, German, Portuguese, Italian and Arabic.

### Other switches

| Switch | On | Off |
| --- | --- | --- |
| **Automatic routing** | T3 chats plan new coding requests through the router | The router runs only when you ask |
| **Run without asking** | New plans start right away | You approve each plan |
| **Account switching** | Work can move to another account when one hits its limit | The task stops |
| **Ask before switching** | You confirm each move | Moves happen by themselves |
| **Quota rerouting** | Accounts that T3 reports as out of quota are skipped | Reports are ignored. A limit that stopped a run still counts |
| **Switch early** | An account counts as used up when one of its limits reaches the level you set, from 1% to 99% left. Needs **Quota rerouting** | It counts as used up at 0% left |
| **Use quota before it expires** | Between equal accounts, one whose weekly quota resets within a day mostly unused goes first. Needs **Quota rerouting** | Equal accounts keep their order |
| **Wait for a reset** | With every account at its limit, the request waits and continues once one resets. **Cancel** beside the message box ends the wait. It also stops a running request | The router stops when every eligible account has hit its limit |
| **Provider change** | Tasks can move to another provider | Tasks stay with the provider of the first account that is not excluded |

**Limit check interval** sets how often limits and resets are checked, from 5 to 3600 seconds.

**Custom per limit**, under **Switch at**, gives each limit its own level. In **Accounts**, drag the mark on a usage bar, or click it and use the arrow keys. 0 uses that limit until it is empty. **use default** returns one limit to the shared level and **Clear custom levels** returns all of them. **All limits** ignores your custom levels but keeps them. Levels are checked before a task starts, so a running task continues.

## Accounts

The app lists the accounts enabled in T3 Code. Choose **Add to priority** beside a new one. An account listed here is not necessarily signed in.

- **Priority.** New tasks try High first, then Medium, then Low. Drag a row or use its arrows to order accounts within a tier.
- **Usage.** Each limit has a bar with what is left, its reset time and the level at which work moves on. **Skipped** means a limit has reached its level.
- **Budget.** The number is a soft token budget. Work prefers an account with room. Zero turns it off.
- **In routing / Excluded.** Click the label to keep an account out of automatic routing and rotation, and click again to bring it back. Its place and settings stay.
- **Remove.** The minus button takes an account out of priority and keeps its settings.
- **Models.** Accounts get the models T3 Code lists. OpenRouter and other gateways use the custom models set in T3 Code. The app asks for a model ID only when T3 Code lists none.

## Models

**Tool thinking** sets the account and model for tasks that think in their own run. Planning still starts in your chat.

In **AI model picker**, choose whether the AI decides the account, model or effort. Pick **Balanced**, **Best quality**, **Fastest** or **Save quota**, and add guidance if needed. Expand the model list to exclude individual models from AI picks. Keep at least one enabled per account. **Learn from results** shows the AI how often each model did well at each kind of task, once it has three results from the last 90 days.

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

Two switches apply while steps run, in Auto and Mission mode:

- **Try again with a stronger model.** When a check finds problems in the earlier changes, the router adds two steps: a fix with a stronger model or more effort, and the same check again. It does this once for each request. With **Run without asking** off, you are asked first.
- **Run read-only steps together.** Lets a chat that uses the MCP tools run neighboring steps side by side when they only read. Edits always run in order, and so does every step of a request sent from a T3 chat with the extension.

## Projects

A project can keep its own accounts, routing mode, approval, behavior on a limit, provider change and presets. Everything you leave as **Shared** follows the other pages. The list shows the projects the router has worked in. Enter a folder to add another one. An account excluded from routing in **Accounts** stays excluded in every project.

## Usage

The figures at the top count the accounts in routing that still have quota and show when the next empty one resets. Below are the remaining limits of each account and the time until they reset, as reported by T3 Code. Point at a time for the exact date. They can be a few minutes old. **Refresh usage** asks again and clears limits that have reset. **Token details** shows estimates for the current request.

Below a limit, the app says when it will run out at the pace so far, or how much of a weekly or monthly limit will stay unused. It says nothing during the first tenth of a limit's time, because that tells too little.

Token counts and budgets are local estimates. They improve as finished runs report their real totals.

## History

With **Save history** on, the Real time **History** view retains terminal requests with their execution maps, task results and fallback attempts. Use **By project** or **By chat** to browse the archive.

Turn **Save history** off and click **Save changes** to exclude active and new requests from the archive. The router keeps the plan needed for active execution and scrubs excluded prompts, task results and event details when the request closes. Turning saving back on applies to new requests. **Delete saved history** removes every finished request and result, including those saved by older versions. Requests with work left are kept. T3 Code manages its own chat history.

**Good result** and **Bad result** rate a request. The verdict counts for every model that worked on it, in Insights and for the AI picker. Work that a check rejected still counts as bad when a later fix made the request good. Click it again to take it back.

**Edit, preview and run** can add, change or reorder tasks, change the request's policy, clear limits, and preview each task with **Dry run**.

**Run** sends tasks to an idle thread of the project set in `bindings.local.json`. This uses account quota and can change that thread's model. If the result of a send is uncertain, the task stays in Review until you have checked the thread.

## Insights

Choose 7, 30 or 90 days or all saved runs, and one project or all. A run is one task on one account, so a task that moved to another account counts twice. **Good results** counts your own verdict first, then how the run ended. A change that a later check rejected counts as bad. A limit says nothing about the model and is counted apart. Tokens are those that a provider reported. Many runs report none.

Insights needs **Save history**. It keeps the last 2,000 runs without prompts or replies. Point at a bar for its numbers.

## T3 chat

Use the arrows on the right of a chat to jump between prompts, or point at the counter to pick a prompt from the list. A **+** means more prompts are available through **Load earlier prompts**. The **Running now** card shows the active account, model and effort. Click the compact card to expand it in a narrow window.

With the custom frontend active and **Router** on, send a request as usual from an idle conversation or new draft. The submission uses your saved mode. With Router off, use `/route <request>` or start with “Use t3-model-router” for one submission. ConfirmFirst shows the plan before execution. Router planning, account switches and recovery are shown beside the composer.

Prompt and single-task Auto use the existing T3 turn and retain the original message context. Mission and multi-task Auto run each step in order in that conversation. Attached messages require a compatible target. If T3 cannot establish compatibility, the composer keeps the draft and explains the issue. For T3 clients without the extension, or for direct planner controls, explicitly ask the chat to use the MCP tools.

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
.\RouterCli.exe mode --rotation-loop true --rotation-check-seconds 60 --excluded-accounts studio
```

`RouterCli.exe mode --switch-at 20` sets the shared switch level. `--custom-switch-levels true --switch-level alias/primary=10` sets one limit. T3 names the limits, for example `primary` and `secondary` for ChatGPT or `five_hour` and `seven_day` for Claude.

The newer switches are `--learn-from-results`, `--escalate-on-failure`, `--parallel-read-only`, `--ask-ai-when-unsure` and `--use-expiring-quota`, each with `true` or `false`.

```powershell
.\RouterCli.exe insights --days 30
.\RouterCli.exe rate REQUEST_ID good
.\RouterCli.exe export settings.json
.\RouterCli.exe export scripts.json --scripts
.\RouterCli.exe import settings.json
```

`RouterCli.exe doctor` checks the installation and says how to repair it.

`connect-t3` and `disconnect-t3` add and remove the router in T3 Code's settings. The installer uses them. Close T3 Code first.

For a plan with AI choices, run `plan` once, then again with `--ai-decision FILE`. Use `--ai-routing false` to plan with local rules.

## App settings

These settings change only the app, never routing. They apply at once and are kept in `app.local.json`.

| Setting | What it does |
| --- | --- |
| **Theme** | **Follow T3 Code** uses its theme and changes with it. The other eight stay as chosen, in dark or light. **Classic** is the look from before 1.14.0 |
| **Style** | The frames, labels and typeface of system24, SHADOW or Classic, with any theme |
| **Accent**, **Background** | Your own colors. **From theme** goes back |
| **Text size** | 80% to 150%, as far as the screen has room |
| **Start with Windows** | Opens the app when you sign in. **Start in the tray** shows only the tray icon |
| **Close to the tray** | The close button hides the window. **Quit** on this page or in the tray menu ends the app |
| **Always on top** | Keeps the window above other windows |
| **First page** | The page the app opens on |
| **Notifications** | When a request needs you, when one finished, and when an account changes or its limit resets. Windows shows them while the app runs, also in the tray, but not while its window is in front |
| **Export settings**, **Export scripts**, **Import** | Save every routing setting, or only your Mission scripts, to a file. Importing settings replaces yours after a backup in `settings-backups`. Importing scripts adds them. The files hold account names but no sign-ins |
| **Look for updates** | Asks GitHub once a day for the newest version. The sidebar shows when there is one |

**Reset app settings** brings back the usual look, window behavior and notifications. It leaves routing and **Start with Windows** alone.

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
| `ExcludedAccounts` | Accounts that stay in the order but take no tasks |
| `FallbackAtOnePercent`, `SwitchAtPercent` | Whether to switch early, and the level, `1` to `99` |
| `CustomSwitchLevels`, `SwitchLevels` in an account | **Custom per limit**, and the level of each limit by its T3 ID |
| `RotationLoop`, `RotationCheckSeconds` | **Wait for a reset** and **Limit check interval** |
| `LearnFromResults`, `EscalateOnFailure`, `ParallelReadOnly`, `AskAiWhenUnsure`, `UseExpiringQuota` | The switches of the same names, `true` or `false` |
| `Projects` | The own settings of each project, by folder |
| `ProjectId`, `Workspace` | The T3 project for live runs from the app and CLI |

Settings from earlier versions are converted when the desktop app starts. Update all programs together, because older ones reject the new values.

A project can have its own request settings through `router_policy`. **History → Edit, preview and run → Request policy → Use saved defaults** returns to the shared ones.
