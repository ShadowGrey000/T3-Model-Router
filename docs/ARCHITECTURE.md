# Architecture

## One request, start to finish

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
        Mcp-->>Chat: continue, retry_with_fallback, ask_user or stop
    end
```

The approval step is skipped when **Run without asking** is on. The router picks targets and tracks state. T3 Code starts the runs.

## How a target is chosen

For each task the engine ranks the accounts, then checks them in that order:

1. **Rank.** An account pinned to the task is the only candidate. Otherwise the class order from **Models → Custom** comes first, then High, Medium and Low priority. An account the AI picked moves to the front of its priority tier.
2. **Provider.** Accounts of another provider are left out unless **Provider change** is on.
3. **Limit.** Accounts with a confirmed limit are skipped. So are accounts that T3 reports as out of quota, when **Quota rerouting** is on.
4. **Model.** Built-in presets adapt to the models and effort levels on each account. An explicit assignment still has to be supported.
5. **Budget.** If the estimate is over the first account's soft token budget and another candidate has room, that one goes first. If none has room, the task runs with a warning.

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
rust/src/
  bin/Router.rs        desktop app: pages, save and reload, tray
  bin/RouterMcp.rs     MCP server over standard input and output
  bin/RouterCli.rs     command line entry
  bin/Preview.rs       offline preview entry
  desktop/map.rs       the process map on the General page
  desktop/now.rs       real-time request view
  desktop/assist.rs    prompt improvement controls
  activity.rs          live request activity
  desktop/custom.rs    the Custom table on the Models page
  engine.rs            MCP operations as pure functions
  engine/
    assist.rs          prompt improvement options
    domain.rs          settings, tasks and validation
    planner.rs         modes, workflows and keyword rules
    routing.rs         account ranking, targets, limits and dispatch
    preset.rs          model and effort presets
    ai.rs              choices offered to the chat's AI, and their validation
    flow.rs            plan preview for the process map
    thinking.rs        targets for separate thinking runs
  store.rs             file locks, atomic saves and history
  live.rs              T3 CLI calls and live runs
  providers.rs         accounts, models and limits from T3
  availability.rs      which accounts are at their limit, and until when
  setup.rs             connects the router to T3 Code
  cli.rs               commands
  tools.json           MCP tool definitions
  instructions.txt     instructions sent to MCP clients
  ai-routing.txt       instructions for an AI decision

extension/
  install.ps1          builds a bundle, starts the bridge, selects the frontend
  prepare.cjs          copies T3 Code's interface out of its archive and applies the patches
  patches/             the changes to T3 Code's interface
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
| `mission.local.json` | The current request of the default project |
| `missions/` | Current requests of other projects, the last 50 requests and the last 500 results |
| `missions/live.local.json` | Latest activity for up to 12 projects, with up to 60 events each |
| `availability.local.json` | Known limits and when they reset |

Turning off history stops new archive entries and result logging. Each project keeps its current plan and latest activity. Requests made with saving off stay out of the archive after saving resumes. Deleting history clears the request and result archives and leaves current plans and live activity in place.

Saves go to a temporary file that replaces the original, so a crash cannot leave half a file. Settings changed elsewhere are detected before saving.

## Release

`rust/build.ps1` runs the tests, builds the programs and calls `scripts/package.ps1`. That creates the ZIP, runs the programs from an extracted copy, and calls `scripts/test-install.ps1`, which installs, updates and removes the package inside a temporary Windows profile. GitHub Actions runs the same script on every push. For a `v*` tag it also publishes the release with the notes from `CHANGELOG.md`.
