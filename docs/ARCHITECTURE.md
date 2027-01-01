# Architecture

## Desktop submission

The original automatic routing switch only saved a setting. A chat still had to discover the MCP server and call it after its first model run had started. The supported Windows desktop frontend now intercepts regular composer submissions before T3 dispatches a turn.

```mermaid
sequenceDiagram
    participant Composer as T3 composer
    participant Router as Loopback bridge and Rust router
    participant T3 as Native T3 orchestration
    Composer->>Router: Read latest switch and one-time override
    alt Router off
        Composer->>T3: Original native submission
    else Routed
        Composer->>Router: Plan with thread, workspace and available models
        opt AI selection or improvement
            Composer->>T3: Run separate Router planning turn
            Composer->>Router: Validate the structured decision
        end
        opt ConfirmFirst
            Composer->>Composer: Ask for confirmation
        end
        loop Planned step or confirmed fallback
            Composer->>Router: Resolve target and reserve command
            Composer->>T3: Dispatch in original thread with native context
            T3-->>Composer: Exact message, run, assignment and status
            Composer->>Router: Report observed run and terminal receipt
        end
    end
```

The bridge accepts a bounded authenticated stdin request to RouterCli. Text, attachment references and model choices never become shell arguments. Rust uses the shared planner, AI validator, dispatch ranking, quota and result handling. The frontend supplies a catalog of ready models from its actual T3 environment so the engine can exclude incompatible targets. T3 owns the upload and execution calls, workspace bootstrap, thread history, runtime modes and approval prompts. Native handoff carries context when switching providers and the current conversation supports it.

The separate thinking turn runs in the current project with approval required and a limit of 3 minutes. If it fails, the user can send the message natively. It receives the request text and eligible choices. It does not get the original chat's attachment bytes or transcript. Rust validates the decision from the matched run whether T3 provides a structured result or the provider's JSON assistant reply. Local planning and Router off use no classification run. Planning runs in its own conversation, which the extension hides in the sidebar and archives when planning ends.

The page stores the Router switch of each chat and sends it as a per-request override of `AutoRoute`. A chat that is off skips the bridge entirely.

Each desktop submission has an independent request ID and journal scoped by environment and thread. A chat may contain several router requests. The journal binds the request and its reserved message ID to the chosen route. Rust records issuance before the frontend calls T3. Native socket retries keep the same command ID. The frontend records an execution after it can match the message to a native run with the chosen provider and model. The next send in a chat first closes an unresolved request. One that was never issued is canceled, and a matching terminal run is reconciled. If T3 shows no run for an issued command, the user decides. The remaining steps of the old request are not continued. A per-thread lock serializes phase transitions and prevents overlapping native sends in one chat. Settings and quota writes use the root lock.

Planning turns, continuation steps and fallback attempts use native commands directly and skip the composer hook. When the provider runtime supplies `T3CODE_THREAD_ID`, the MCP server rejects a second plan from an active routed conversation or its planning thread. For runtimes without that variable, it checks the exact active prompt in the same workspace.

## Real time activity

The desktop dashboard builds All activity, By project, By chat, Latest activity and Focus mode from a shared snapshot. Project and chat groups use scoped identities, with the full workspace path as the project fallback. The live feed includes local-only requests when the router lacks trusted chat metadata. Cards, pins, expanded maps and selected details use the request ID.

The background monitor loads snapshots from disk and polls T3 metadata for up to four known projects per batch. Observations must match the request's scope and the recorded attempt run ID. A matching T3 receipt can update an individual attempt. The router's result handling determines the request's terminal state. An aging observation can appear as Stale without changing the saved outcome. Dashboard startup completes interrupted terminal archive moves using the current history setting, and removes closed submission journals and lock files of finished requests after 30 days. Chat opening verifies the CLI's canonical thread link and falls back to the workspace and thread ID when the link is unavailable.

Each v2 request keeps an execution map, stable task and attempt IDs, dependencies, fallback decisions, and an event stream. Event writes deduplicate by event ID and reject older sequence numbers or timestamps for the same target. Terminal records are sealed. Shared mutations acquire the appropriate scope and root locks before the request lock. Individual T3 observations use the request lock. Atomic replacement keeps readers from seeing partially written JSON.

Activity saved before v2 is read without being rewritten. A plan joins its activity entry only when the workspace, exact prompt, time window and any known chat agree and exactly one pair fits. Step receipts join the single request that covers their workspace, step and time. Other receipts appear only on the History page.

Dashboard polling requests thread metadata only, so cards show the last activity time but not the latest assistant message. Set `T3_ROUTER_CAPTURE_DIR` to save a picture of every page and close. `T3_ROUTER_CAPTURE_REAL_TIME` starts on Real time, `T3_ROUTER_CAPTURE_CUSTOM` on the Custom table, and `T3_ROUTER_CAPTURE_WIDTH` and `T3_ROUTER_CAPTURE_HEIGHT` set the window size.

## Manual MCP routing

```mermaid
sequenceDiagram
    participant You
    participant Chat as T3 Code chat
    participant Mcp as RouterMcp
    participant Engine
    participant Task as Delegated task
    You->>Chat: Send a request
    Chat->>Mcp: router_plan(mission, workspace)
    Mcp->>Engine: Plan with the saved settings
    opt AI picks tasks, accounts, models or effort
        Mcp-->>Chat: choose_routes with the eligible choices
        Chat->>Mcp: router_plan with aiDecision
        Mcp->>Engine: Validate every choice
    end
    Mcp-->>Chat: Saved plan
    Chat-->>You: Show it and wait for approval
    loop Each task, in order
        Chat->>Mcp: router_next_dispatch
        Mcp-->>Chat: Account, model, effort and prompt
        Chat->>Task: delegate_task
        Task-->>Chat: Result
        Chat->>Mcp: router_record_result
        Mcp-->>Chat: continue, retry_with_fallback, wait_and_retry, ask_user or stop
    end
```

The approval step is skipped when **Run without asking** is on. The router picks targets and tracks state. Manual workflows start runs through T3's delegation or CLI APIs. The desktop entry point uses native turns instead.

## How a target is chosen

For each task the engine ranks the accounts, then checks them in that order:

1. **Rank.** An account pinned to the task is the only candidate. Otherwise the class order from **Models → Custom** comes first, then High, Medium and Low priority. An account the AI picked moves to the front of its priority tier.
2. **Provider.** Accounts of another provider are left out unless **Provider change** is on.
3. **Limit.** Accounts with a confirmed limit are skipped. So are accounts that T3 reports as out of quota, when **Quota rerouting** is on.
4. **Model.** Built-in presets adapt to the models and effort levels on each account. An explicit assignment still has to be supported.
5. **Budget.** If the estimate is over the first account's soft token budget and another candidate has room, that one goes first. If none has room, the task runs with a warning.

When every candidate is at its limit and **Wait for a reset** is on, dispatch returns `wait_and_retry` with a number of seconds instead of a target. Nothing is reserved. The desktop app, the extension and an MCP chat each wait that long and ask again. The extension checks that the conversation did not change during the wait before it sends.

With **Account switching** off there is no second candidate: if the first account cannot take the task, the task stops.

The model and effort come from the task itself if they are set there, then the AI's choice, then the account's custom pair, then the defaults in `routes.json` moved by the presets.

An AI decision goes through the same checks. A choice that fails them is rejected and never replaced silently.

## Task classes

| Class | Used for |
| --- | --- |
| Quick | Short edits and writing |
| Survey | Reading and explaining |
| Build | Changes |
| Check | Tests and verification |
| Reason | Design, diagnosis and review |
| Critical | High-risk work |

## Source map

```text
rust/
  build.rs             puts the icon into the programs
rust/src/
  bin/Router.rs        desktop app: pages, save and reload, tray
  bin/RouterMcp.rs     MCP server over standard input and output
  bin/RouterCli.rs     command line entry
  bin/Preview.rs       offline preview entry
  desktop/accounts.rs, models.rs, mission.rs, usage.rs, history.rs   a page each
  desktop/projects.rs  the Projects page
  desktop/insights.rs  the Insights page and its charts
  desktop/notify.rs    decides which changes become Windows notifications
  desktop/files.rs     export and import with the file windows of Windows
  desktop/dialogs.rs   questions above the pages
  desktop/widgets.rs   controls the pages share
  desktop/map.rs       the process map on the General page
  desktop/now.rs       Real time dashboard and per-request UI state
  desktop/activity_sync.rs   background snapshot loading and T3 observation
  desktop/dashboard_*.rs    cards, filters and display state
  desktop/assist.rs    prompt improvement controls
  activity.rs          versioned records and event types
  activity/            activity storage, event reconciliation, router updates and the import of older files
  desktop/custom.rs    the Custom table on the Models page
  desktop/look.rs      colors, frames and typefaces made from a theme
  desktop/prefs.rs     the App settings page and its file
  appearance.rs        the built-in themes and the theme T3 Code uses
  icon.rs              the app icon, drawn in code
  startup.rs           starting with Windows
  tray.rs              tray icon, notifications, and one running app at a time
  engine.rs            MCP operations as pure functions
  engine/
    assist.rs          prompt improvement options
    domain.rs          settings, tasks and validation
    planner.rs         modes, workflows and keyword rules
    languages.rs       the keyword rules of other languages
    routing.rs         account ranking, targets, limits and dispatch
    preset.rs          model and effort presets
    ai.rs              choices offered to the chat's AI, and their validation
    flow.rs            plan preview for the process map
    thinking.rs        targets for separate thinking runs
  store.rs             file locks, atomic saves and history
  submission.rs        desktop request reservations, execution receipts and recovery
  live.rs              T3 CLI calls and live runs
  providers.rs         accounts, models and limits from T3
  availability.rs      which accounts are at their limit, and until when
  forecast.rs          when a limit runs out at the current pace
  outcomes.rs          how each run ended, for Insights and the AI picker
  project_rules.rs     settings that one project keeps for itself
  transfer.rs          export and import
  updates.rs           asks GitHub for the newest release
  setup.rs             connects the router to T3 Code
  doctor.rs            checks the installation for the app and the CLI
  cli.rs               commands
  tools.json           MCP tool definitions
  instructions.txt     instructions sent to MCP clients
  ai-routing.txt       instructions for an AI decision

extension/
  install.ps1          builds a bundle, starts the bridge, selects the frontend
  prepare.cjs          copies T3 Code's interface out of its archive and applies the features that fit
  archive.cjs          reads T3 Code's archives
  update.cjs           notices a T3 Code update, so the bridge can build the copy again
  patches/             the changes to T3 Code's interface, one feature at a time
  chats.mjs            the Router switch of each chat
  submission.mjs       preflight, confirmation and native turn coordination
  composer.js          the controls beside the paperclip
  router.css           their styles
  bridge.cjs           local server between the controls and RouterCli
```

The engine takes settings and a plan as values and returns new ones. The store owns locks and files. Every program goes through the store, so the app, the CLI and several chats can run at the same time.

## Files

All of these are in the router folder and are ignored by git, except `routes.json`.

| File | Contents |
| --- | --- |
| `bindings.local.json` | Accounts, order, presets, workflows and switches |
| `routes.json` | Task rules, class defaults and planning options |
| `missions/activity/v2/live/` | One JSON record per live request, with its plan and observed execution |
| `missions/activity/v2/history/` | Terminal activity records eligible for history |
| `missions/activity/v2/retired/` | Scrubbed terminal records that preserve request identity and routing counters |
| `missions/activity/v2/scopes/` | Latest request pointers for workspace and chat scopes |
| `missions/activity/v2/submissions/` | Per-chat folders of per-request journals, including closed receipt state, route metadata and prompt fingerprints |
| `missions/activity/v2/preferences.json` | View, filters, search policy, layout and request IDs for pins, focus and expanded cards |
| `mission.local.json`, `missions/chat-*.json` and other project plan files | Legacy plan inputs |
| `missions/live.local.json`, `missions/requests.local.json`, `missions/history.local.json` and `missions/chat-*.submission` | Legacy activity, archives and submission inputs |
| `availability.local.json` | Known limits and when they reset |
| `app.local.json` | Theme, text size, window behavior and notifications of the desktop app |
| `outcomes.local.json` | How the last 2,000 runs ended: account, model, kind of task, project folder, reported tokens and your verdict. No prompts or replies |
| `settings-backups/` | The settings before each import |

Turning off history permanently excludes current and new requests from the archive and clears persisted dashboard search text. Excluded requests keep the plan needed for active execution. Terminal cleanup retires a scrubbed record and removes prompt text, task results, fallbacks and events. Re-enabling history applies to new requests. Deleting history removes router request and result archives and any eligible records awaiting an archive move. Live requests and submission journals have separate lifecycles. The dashboard reads older files for compatibility. T3 Code manages its own conversations.

Saves go to a temporary file that replaces the original, so a crash cannot leave half a file. Settings changed elsewhere are detected before saving.

## Release

`rust/build.ps1` runs the tests, builds the programs and calls `scripts/package.ps1`. That creates the ZIP, runs the programs from an extracted copy, and calls `scripts/test-install.ps1`, which installs, updates and removes the package inside a temporary Windows profile. `scripts/sign.ps1` signs the programs and scripts when `ROUTER_SIGN_THUMBPRINT` names a code signing certificate of this computer, and skips it otherwise. GitHub Actions runs the same script on every push. `nightly.yml` tries the extension on the newest T3 Code Nightly each day. For a `v*` tag it also publishes the release with the notes from `CHANGELOG.md`.
