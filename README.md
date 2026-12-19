# T3 Model Router

T3 Model Router turns a coding request into a plan for T3 Code. Review the account, model and reasoning effort selected for each task, then preview the handoff before sending work.

[Install on Windows](#install-on-windows-x64) · [Features](#features) · [Screenshots](#screenshots) · [Build from source](#build-from-a-fresh-checkout)

![Mission view showing a completed inspection and planned changes and verification for a keyboard shortcut feature](docs/screenshots/mission.png)

*Example mission with sample accounts. The inspection step passes its findings to the next task.*

## Features

- **Plan offline.** Break a request into ordered tasks, edit their goals, and preview the commands and handoffs with a dry run before sending anything to T3.
- **Choose models by task.** Set a model and reasoning effort for each routing profile. Customize a profile for one account or override a single task.
- **Manage multiple accounts.** Discover Codex and Antigravity instances in T3, drag accounts into priority order, and choose whether the router can switch providers.
- **Control fallback.** When an account hits a confirmed usage limit, stop, ask before switching, or retry automatically with an eligible account.
- **Track usage and results.** Set a soft token budget per account, compare local estimates with available provider reports, and review the last 500 outcomes across workspaces. History omits prompts and replies.
- **Work from the desktop, CLI or T3 chat.** Run tasks from the Windows app, preview plans from PowerShell, or connect the optional MCP server. The desktop app can stay open in the system tray.

## Screenshots

These screenshots use sample data. Select an image to view it at full size.

| Accounts | Profiles |
| --- | --- |
| [![Accounts showing priority, fallback settings and token budgets](docs/screenshots/accounts.png)](docs/screenshots/accounts.png) | [![Build profile showing model and reasoning effort by account](docs/screenshots/profiles.png)](docs/screenshots/profiles.png) |
| **Usage** | **History** |
| [![Usage showing estimated tokens against each account's budget](docs/screenshots/usage.png)](docs/screenshots/usage.png) | [![History showing the completed inspection and the next routing action](docs/screenshots/history.png)](docs/screenshots/history.png) |

## Install on Windows x64

Use **T3-Model-Router-Windows-x64.zip** from the release assets. GitHub’s **Source code** downloads require a build.

1. Extract the whole ZIP to a writable folder.
2. Run `Router.exe` to explore the desktop app or run `.\Preview.exe "Inspect the code and add tests"` from PowerShell in that folder.
3. Follow the [installation guide](docs/INSTALL.md) to connect your T3 project, accounts and optional MCP server.

Offline planning works without T3. Live execution requires T3 Code and a signed-in provider. Automatic routing and account fallback start off. Budget estimates are local and do not measure provider quota.

## Documentation

- [Desktop workflow, CLI commands and profile overrides](rust/README.md)
- [Optional agent rule for automatic routing](docs/GLOBAL_RULE_TEMPLATE.md)

## Build from a fresh checkout

Use 64-bit Windows, PowerShell, stable Rust for `x86_64-pc-windows-msvc` and Visual Studio Build Tools with **Desktop development with C++** and a Windows SDK. Run these commands from the repository root.

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File .\rust\build.ps1
if ($LASTEXITCODE -ne 0) { throw 'Build failed' }
if (-not (Test-Path -LiteralPath .\bindings.local.json)) {
    Copy-Item -LiteralPath .\bindings.example.json -Destination .\bindings.local.json
}
.\rust\dist\Preview.exe --json "Inspect the code and add tests"
```

The preview reports `"offline": true` and a list of tasks. Launch `.\rust\dist\Router.exe` to open the desktop app.

The script runs the Rust tests, builds four executables, verifies the extracted package and writes the ZIP and SHA-256 checksum under `release\`. Add `-ReleaseOnly` to build just the package, or `-Offline` when all Cargo dependencies are cached.

## Repository layout

| Location | Purpose |
| --- | --- |
| `rust/src`, `rust/tests` | Router apps, engine and automated tests |
| `scripts` | Release packaging and extracted installation checks |
| `bindings.example.json`, `routes.json`, `schemas/` | Public account template, routing defaults and handoff formats |
| `docs/` | Installation and reference guides |

Keep local bindings, missions, history and build output private. Review changes to tracked routing defaults before publishing. Attach only the tested ZIP and checksum to a GitHub Release.
