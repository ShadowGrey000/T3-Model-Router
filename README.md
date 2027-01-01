# T3 Model Router

[![Latest release](https://img.shields.io/github/v/release/ShadowGrey000/T3-Model-Router?label=release)](https://github.com/ShadowGrey000/T3-Model-Router/releases/latest)
[![Windows build](https://github.com/ShadowGrey000/T3-Model-Router/actions/workflows/windows.yml/badge.svg)](https://github.com/ShadowGrey000/T3-Model-Router/actions/workflows/windows.yml)

T3 Model Router sits between your prompt and [T3 Code](https://t3.codes). It splits a request into tasks, then picks an account, a model and a reasoning effort for each one. When an account runs out, its work can move to the next account.

It has a Windows desktop app, a command line tool, an MCP server for manual routing, and an extension that routes regular T3 Code desktop submissions before a model starts.

[Install](#install) · [Choose what to install](#choose-what-to-install) · [T3 Code version](#t3-code-version) · [What it does](#what-it-does) · [Features](#features) · [App structure](#structure-of-the-application) · [Extension structure](#structure-of-the-t3-code-extension) · [Guide](docs/GUIDE.md)

![The General page. A map shows one prompt split into three tasks, the account and model step for each, your approval, and the results. The settings for each step are beside it.](docs/screenshots/general.png)

*All screenshots use sample accounts.*

## Install

Close T3 Code and paste this into PowerShell:

```powershell
irm https://github.com/ShadowGrey000/T3-Model-Router/releases/latest/download/install.ps1 | iex
```

Or download **[Install-T3-Model-Router.cmd](https://github.com/ShadowGrey000/T3-Model-Router/releases/latest/download/Install-T3-Model-Router.cmd)** and double-click it. It does the same thing. The files are not code-signed, so Windows may ask you to confirm.

![The installer in a terminal: a T3 Router logo and a menu with three parts to choose from](docs/screenshots/install.png)

### Choose what to install

The command asks which of these you want. Move with the arrow keys, select with Space and install with Enter.

| | What you get | Preview |
| --- | --- | --- |
| **1. T3 Model Router** | The desktop app, the MCP server and the T3 Code extension that routes your messages | [![The General page of the app, with a map from one prompt to three tasks](docs/screenshots/general.png)](docs/screenshots/general.png) |
| **2. T3 Code system24** | The [theme](https://github.com/ShadowGrey000/T3-Code-system24-Theme) for all of T3 Code. It asks for the look, system24 or SHADOW, and the accent color | [![A T3 Code chat with the system24 theme](https://raw.githubusercontent.com/ShadowGrey000/T3-Code-system24-Theme/main/docs/system24.png)](https://raw.githubusercontent.com/ShadowGrey000/T3-Code-system24-Theme/main/docs/system24.png) [![The same chat with the SHADOW theme](https://raw.githubusercontent.com/ShadowGrey000/T3-Code-system24-Theme/main/docs/shadow.png)](https://raw.githubusercontent.com/ShadowGrey000/T3-Code-system24-Theme/main/docs/shadow.png) |
| **3. Account usage** | The limits of all your Codex, Claude and Antigravity accounts in Thread Details, without the router. The extension of 1 includes it | [![Usage cards of three providers, ordered by limit and by account](docs/screenshots/account-usage.png)](docs/screenshots/account-usage.png) |

For the router, the installer:

1. Downloads the release and verifies its SHA-256 checksum.
2. Installs the app in `%LOCALAPPDATA%\T3 Model Router` and adds it to the Start menu.
3. Adds the accounts you have enabled in T3 Code.
4. Registers the MCP server in T3 Code, so chats can use the router.
5. Asks before it installs the T3 Code extension.
6. Checks that the router and the MCP server answer.

Then open T3 Code, turn on **Router** beside the paperclip and send a normal message in a new or existing chat. The switch belongs to that chat. Shift+click it to change the default for all chats, which starts off. Plans wait for confirmation until you enable **Run without asking**. With Router off, start a message with `/route` to route it once.

| You need | For |
| --- | --- |
| 64-bit Windows | Everything. No administrator access |
| T3 Code with a signed-in provider | Running work. Previews work without it |
| Node.js | The extension and account usage. The installer offers to install it when it is missing |

Run the same command again to **update**, **clean install** or **remove** the router. Enter updates the installed parts and keeps your settings and history. For a clean install or removal, choose whether to keep both, just routing data, just history or neither. Your T3 Code conversations and separately installed theme stay in place. See the [installation guide](docs/INSTALL.md) for command options and troubleshooting.

### Uninstall

Close T3 Code and run this in PowerShell. When asked what to keep, press **Enter** to keep both routing data and history.

```powershell
& ([scriptblock]::Create((irm https://github.com/ShadowGrey000/T3-Model-Router/releases/latest/download/install.ps1))) -Uninstall
```

## T3 Code version

Router 1.17.0 passed all 11 extension checks on **T3 Code Nightly 0.1.19-nightly.20261231.7098**. Routing, plan approval, the stronger retry, rating and canceling also worked in a real T3 Code window of this build, with a stand-in for Codex that sends sample answers. AI planning was last tried in a live chat with Router 1.16.0 on Nightly 0.1.19-nightly.20261229.6992. A daily check on GitHub tries the extension on the newest Nightly.

Earlier releases were tested with **T3 Code Nightly [`0.1.19-nightly.20261226.6833`](https://github.com/pingdotgg/t3code/releases/tag/v0.1.19-nightly.20261226.6833), [`0.1.18-nightly.20261223.6656`](https://github.com/pingdotgg/t3code/releases/tag/v0.1.18-nightly.20261223.6656), [`0.1.18-nightly.20261222.6640`](https://github.com/pingdotgg/t3code/releases/tag/v0.1.18-nightly.20261222.6640), [`0.1.18-nightly.20261222.6627`](https://github.com/pingdotgg/t3code/releases/tag/v0.1.18-nightly.20261222.6627) and [`0.1.18-nightly.20261221.6587`](https://github.com/pingdotgg/t3code/releases/tag/v0.1.18-nightly.20261221.6587)** on Windows.

| Your T3 Code | App, usage and limits | MCP server | Extension in the T3 Code window |
| --- | --- | --- | --- |
| A tested build | Yes | Yes | Yes |
| Another build where the extension finds its places | Should work, not tested | Should work, not tested | Fits itself after the update. Not tested |
| A build with changed code where the extension connects | Should work, not tested | Should work, not tested | The parts that still fit. Without a place for routing, messages are sent by T3 Code as usual until a router update |

The extension changes a copy of T3 Code's own interface. T3 renames its internal variables whenever that interface changes, and the extension finds the new names by itself. A part that cannot find every place exactly once is left out. Nothing is guessed.

T3 Code Nightly updates several times a day. Update it as usual. The bridge notices the new version, fits the extension to it and T3 Code reloads the page, usually within 10 seconds. If something is left out, the installation check in the app names it. Check the [releases](https://github.com/ShadowGrey000/T3-Model-Router/releases) for an update. Your version is under **Settings** in T3 Code.

## What it does

You write: *“Find out why the app freezes, fix it, then update the README.”*

| Step | What happens |
| --- | --- |
| 1. Split | The request becomes three tasks: inspect, change, write |
| 2. Pick an account | Each task gets an account, by priority, by your own order, or by the AI's choice |
| 3. Pick a model and effort | The inspection can use a small model and the fix a stronger one |
| 4. Approve | You see the plan first, unless you let plans start by themselves |
| 5. Run | T3 Code runs the tasks in order. Each one receives the notes of the one before |
| 6. Recover | If an account hits its limit, the task stops, asks, or moves to the next account. You choose which |

The router never talks to a model provider for this. It returns the choices, and T3 Code runs the work with your existing sign-ins.

## Features

**Routing**

- **Three modes.** *Prompt* sends your text once to one model. *Auto* makes a task of each separate action. *Mission* runs an ordered script whose prompts you write.
- **Per chat.** Turn the router on in one chat and off in another. **Cancel** stops a routed request while it is planned or running.
- **AI or rules.** The model in your current chat can plan the request, or local keyword rules can. You choose separately for accounts, models and effort.
- **Learns from results.** Rate a request, and the AI sees how often each model did well at each kind of task.
- **Stronger retry.** When a check finds problems, the router can have them fixed once by a stronger model and checked again.
- **Projects.** Give one project its own accounts, mode, approval or presets.
- **Languages.** The local rules read English, Spanish, French, German, Portuguese, Italian and Arabic.
- **Process map and Real time dashboard.** Preview a prompt's route, or track requests across projects and T3 Code chats. Filter Live and History, pin requests, and expand several execution maps independently.
- **Prompt improvement.** Rewrite every prompt automatically, or press ✨ in T3 Code and compare both versions first. Choose the styles, account and model.

| Real time dashboard | Execution map |
| --- | --- |
| [![Real time dashboard with two running requests and one waiting for confirmation, from three projects](docs/screenshots/real-time.png)](docs/screenshots/real-time.png) | [![One request expanded into its map: the original prompt, four tasks with their accounts and models, and the progress](docs/screenshots/execution-map.png)](docs/screenshots/execution-map.png) |

**Accounts**

- **Several accounts and providers.** Codex, Claude, Antigravity and gateways such as OpenRouter, read from T3 Code.
- **Priority and custom order.** Set High, Medium or Low for each account, or a different order for each kind of task.
- **Limits.** Skip accounts that are out of quota, switch when a limit hits, and return when it resets. Switch at any percentage left, the same for every account or set for each session, weekly and monthly limit, or let a request wait until an account is free again.
- **Exclude an account** from routing without removing it.

**Models**

- **Presets.** Raise or lower every model or effort at once: Default, Auto, Custom, Light, High, Ultra, Max.
- **Custom table.** Set the model and effort of each account for each kind of task. Available models are discovered from T3 Code.

**Tracking**

- **Usage.** Remaining provider limits with their reset times, when each will run out at the current pace, and soft token budgets.
- **Insights.** Runs, good results, limits reached and tokens by account, model, project and kind of task.
- **Notifications.** Windows tells you when a plan waits for you, a request ends, an account changes or a limit resets.
- **History.** Browse saved requests, task results and account fallbacks in Real time. Turn **Save history** off to exclude active and future requests from the archive, or delete saved history from the History page.
- **Installation check.** The app and `RouterCli doctor` test every part of the setup and say how to repair it.
- **Dry run.** See the exact prompt and target of each task before anything is sent.

| Accounts | Models |
| --- | --- |
| [![Accounts page with four accounts in priority order, a usage bar for each limit and the level where work moves on](docs/screenshots/accounts.png)](docs/screenshots/accounts.png) | [![Models page with the AI picker and presets](docs/screenshots/models.png)](docs/screenshots/models.png) |
| **Mission** | **History** |
| [![Mission page with a three-step script and its prompts](docs/screenshots/mission.png)](docs/screenshots/mission.png) | [![History page with a request in progress and past requests, which can be rated good or bad](docs/screenshots/history.png)](docs/screenshots/history.png) |
| **Insights** | **Usage** |
| [![Insights page with runs per day and good results by account, model, project and kind of task](docs/screenshots/insights.png)](docs/screenshots/insights.png) | [![Usage page with the limits of four accounts and how much will stay unused at the current pace](docs/screenshots/usage.png)](docs/screenshots/usage.png) |

**App**

- **Themes.** The app follows the theme of T3 Code, or keeps one of eight you choose, in dark or light, with your own accent and background colors.
- **Move and share.** Export all settings for another computer, or only your Mission scripts.
- **Window.** Set the text size, start with Windows, close to the tray and keep the window on top.

[![App settings page with theme previews, colors, text size and window options](docs/screenshots/app-settings.png)](docs/screenshots/app-settings.png)

**Classic** has rounded cards in blue-gray and mint, the look from before 1.14.0:

[![Accounts page in the Classic theme, with usage bars in rounded cards](docs/screenshots/classic.png)](docs/screenshots/classic.png)

## Structure of the application

Four programs share one routing engine and one settings folder. A change in the desktop app applies to the next request in every T3 chat.

```mermaid
flowchart LR
    chat["T3 Code chat"] -- MCP --> mcp["RouterMcp.exe"]
    you["You"] --> app["Router.exe<br/>desktop app"]
    you --> cli["RouterCli.exe<br/>Preview.exe"]
    mcp --> store
    app --> store
    cli --> store
    store["Store<br/>locks, checks and saves files"] --> engine["Engine<br/>plans and picks, no side effects"]
    store --> files[("Settings, plans<br/>and history")]
    store -- "t3 CLI" --> t3["T3 Code<br/>accounts, limits, runs"]
    mcp -- "delegate target and prompt" --> chat
```

| Part | Job |
| --- | --- |
| `Router.exe` | The desktop app and tray icon |
| `RouterMcp.exe` | Ten MCP tools that T3 chats call to plan, dispatch and record tasks |
| `RouterCli.exe` | The same operations from a terminal, plus setup |
| `Preview.exe` | Plans a prompt offline and saves nothing |
| Engine | Splits requests, ranks accounts, applies presets, budgets and limits. It never reads files or starts programs |
| Store | File locks and atomic saves, so the app and several chats can work at once |

[Architecture](docs/ARCHITECTURE.md) has the request sequence, the source map and the data files.

## Structure of the T3 Code extension

![A routed request running in T3 Code. Thread Details shows the account, model and effort, the prompt list is open, and the router controls are beside the paperclip](docs/screenshots/extension.png)

| Approve the plan | Improve a prompt with ✨ |
| --- | --- |
| [![Approve router plan: three tasks, each with its account, model and effort, above the message box](docs/screenshots/extension-plan.png)](docs/screenshots/extension-plan.png) | [![Enhance prompt: the original and the improved text side by side](docs/screenshots/extension-enhance.png)](docs/screenshots/extension-enhance.png) |

*The extension running in T3 Code, with a sample project and a stand-in provider.*

T3 Code can load its interface from a folder you choose. The extension uses that: the installer copies the interface from your T3 Code, patches the copy, and selects it. Your T3 Code installation is not modified.

```mermaid
flowchart LR
    subgraph t3["T3 Code window, patched copy"]
        line["Account, model and effort<br/>message box and chat"]
        controls["Router controls<br/>beside the paperclip"]
        bars["Limits in the model picker<br/>and Thread Details"]
    end
    data["T3 Code live run data"] --> line
    data --> bars
    controls -- "127.0.0.1 with a private token" --> bridge["bridge.cjs"]
    bridge --> cli["RouterCli.exe"] --> settings[("Router settings")]
```

| It adds | Where |
| --- | --- |
| Account, model and effort that are running, or come next | First line of the message box, and a card beside the conversation while Thread Details is closed |
| Router switch, ✨ Enhance prompt, account, routing mode, workflow, model preset, effort preset, open app | Beside the paperclip |
| Plan approval and routing progress | Beside the message box |
| Lowest remaining limit of each account | Model picker |
| Limits of all Codex, Claude and Antigravity accounts, with totals, pace and time until each reset | Thread Details |
| Prompt indicator and navigation | Conversation |

After a T3 Code update the bridge rebuilds the copy by itself. If the bridge is stopped, the custom interface can refuse to send messages until you start it again or choose **View → Restore Bundled Frontend**. The MCP server keeps working either way. More in the [extension README](extension/README.md).

## Privacy

- Settings, plans and history stay in the router folder on your PC. The router has no telemetry.
- Once a day the app asks GitHub for the address of the newest release. The request says nothing about you or your projects. Turn off **Look for updates** in App settings to stop it.
- Insights and **Learn from results** use how each run ended, without prompts or replies. Turning **Save history** off stops this too, and **Delete saved history** removes it.
- With **Save history** off, the router keeps live state as needed to run a request and removes prompt and result content from its activity record when it closes. History settings apply to the router's files. T3 Code keeps its own conversations.
- It reads account names, models and limits from T3 Code. It does not read or store sign-in tokens.
- The bridge listens on `127.0.0.1` only and requires a token made for each install.
- Token budgets are local estimates. They are not provider balances.

## Repository

| Path | Contents |
| --- | --- |
| `rust/` | Desktop app, CLI, MCP server, engine and tests |
| `extension/` | T3 Code extension: patches, bridge, controls and tests |
| `scripts/` | Installer, packaging and the install test |
| `docs/` | Guides and screenshots |
| `schemas/` | JSON formats for AI routing, plans and handoffs |
| `routes.json`, `bindings.example.json` | Default routing rules and a sample account file |

## Build from source

You need stable Rust for `x86_64-pc-windows-msvc` and Visual Studio Build Tools with **Desktop development with C++**.

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File .\rust\build.ps1
.\rust\dist\Preview.exe --json "Inspect the code and add tests"
```

The script runs the tests, builds the programs into `rust\dist`, checks the package by installing it in a temporary profile, and writes the release files to `release`. Pushing a `v*` tag builds and publishes a release on GitHub.

## Documentation

- [Installation, updates and troubleshooting](docs/INSTALL.md)
- [User guide: desktop app, presets, CLI and MCP](docs/GUIDE.md)
- [Architecture](docs/ARCHITECTURE.md)
- [T3 Code extension](extension/README.md)
- [Optional manual MCP instructions](docs/AGENT_RULE.md)
- [Changelog](CHANGELOG.md)

## License

Copyright © 2026 ShadowGrey000. All Rights Reserved. Free for personal, non-commercial use. See [LICENSE](LICENSE) for details.
