# T3 Model Router for Windows

The desktop app, CLI, offline preview and MCP server share one Rust routing engine. T3 Code is required for live work. Use the same configuration directory with every entry point.

For the portable ZIP, start with the included **INSTALL.md** and run the executables from the extracted folder.

## Configuration directory

For a source checkout, build using the commands under **Build and verification**, then launch `rust\dist\Router.exe`. The app looks for `bindings.local.json` in the executable directory and its parents. Pass `--root "C:\Source\T3 Model Router"` to select the repository root explicitly.

- `bindings.local.json` holds account aliases, instances, supported models, budgets and default routing policy.
- `routes.json` holds profiles, task rules, triggers and planning options.
- `mission.local.json` is the project mission. Other workspaces use filenames with a workspace hash in `missions/`.
- `missions/history.local.json` holds the most recent 500 results, including limit events and proposed fallback accounts. It leaves out prompts and replies.

## Desktop workflow

1. **Accounts** scans enabled Codex and Antigravity instances at launch. Scan again after changing T3 providers. Import new instances explicitly and check their inherited model lists against T3 before adding them to priority. A listed instance does not prove that the account is signed in. Drag the dotted handle or use the arrow buttons. The minus button removes an account from priority while keeping its binding. Zero disables the soft token budget.
2. **Profiles → By account** lets you select a profile and change the model or effort on any account. Changing either field saves a custom pair. **Customize** keeps the displayed pair even if the defaults change later. **Reset** restores inheritance for just that row. **Profile defaults & rules** controls the shared provider models, effort, task types and optional checks. Click **Save defaults** to persist your edits. An existing mission keeps its own priority order. Choose **Mission → Mission policy → Use saved defaults** to apply a new order there.
3. **Mission** shows the default project or a saved T3 workspace. Select a workspace, then click **Open**. **Plan offline** replaces the selected task list after confirmation. **Dry run** previews the commands and handoff without sending. Edit tasks to change pins, models, effort or state. The live controls use an idle thread in the configured default project. Sending work can use account quota and change that thread's model. **Stop after current task** prevents further sends. A run with an uncertain receipt stays in Review until you check the thread. Task progress refreshes every two seconds.
4. **Usage** separates estimates for the selected mission from local Codex samples and Antigravity limits. **Refresh usage** requests provider reports where T3 grants usage access. The Antigravity CLI uses a temporary home and a Windows junction to its existing T3 profile. The router does not copy tokens. Missing samples or quota data mean unknown. Budget decisions use local estimates only.
5. **History** shows recorded outcomes across projects. A proposed switch can still require approval or fail. **Hide in tray** keeps the app running. Click the tray icon to restore or right-click for the menu.

## T3 and CLI

For the T3 MCP server named `t3-model-router`, select the absolute path to `RouterMcp.exe` in the extracted ZIP or in `rust\dist\` for a source build. Supply two arguments, `--root` and the absolute configuration directory. The server uses JSON-RPC over standard input and output. A client agent must invoke the tools and execute the returned delegate target. Start a fresh T3 session after updating the MCP settings.

Run these in the extracted ZIP folder or in `rust\dist\` after building from source. Preview and dry-run do not send work. Planning saves a mission, so the example uses a separate workspace.

```powershell
.\Preview.exe --json "Inspect the code and add tests"
.\RouterCli.exe --help
.\RouterCli.exe accounts --json
.\RouterCli.exe --workspace Demo plan "Implement search and test it"
.\RouterCli.exe --workspace Demo dry-run --all --json
```

## Per-account routing

The router resolves each model and effort independently. An explicit task setting wins, followed by the account's custom pair for the selected profile, then the shared defaults. Account priority, provider permissions, pins and budget rules still apply. The selected pair is used on the next dispatch, including retries. Inactive accounts stay inactive. A warning means the inherited pair is unsupported. Choose a compatible model on that row to make it eligible.

The router stores custom pairs under each account's `ProfileOverrides` in `bindings.local.json`.

These example commands set and then remove a Build override for an account named `backup_antigravity`.

```powershell
.\RouterCli.exe mode --account-profile backup_antigravity/Build=gemini-4-hydrogen,medium
.\RouterCli.exe mode --account-profile backup_antigravity/Build=auto
```

In T3, use `router_accounts` to see supported choices and `router_mode` with `{"profileOverrides":{"backup_antigravity":{"Build":{"model":"gemini-4-hydrogen","effort":"medium"}}}}` to update just this pair. Set the Build entry to `null` to reset it.

## Portable ZIP

Extract the entire ZIP into a writable folder. It includes example bindings with automatic routing off and no personal mission data. Enter the correct T3 project ID and workspace in the extracted bindings before sending work. Replace the example account entries with your own bindings or copy your existing local bindings privately. Keep the two schemas with the configuration. For shared T3 settings, use that same root for the server and desktop.

## Build and verification

Install stable Rust for `x86_64-pc-windows-msvc` and Visual Studio Build Tools with **Desktop development with C++** and a Windows SDK. From the repository root in PowerShell, run the following for a new checkout.

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File .\rust\build.ps1
if ($LASTEXITCODE -ne 0) { throw 'Build failed' }
if (-not (Test-Path -LiteralPath .\bindings.local.json)) {
    Copy-Item -LiteralPath .\bindings.example.json -Destination .\bindings.local.json
}
.\rust\dist\Preview.exe --json "Inspect the code and add tests"
```

The script runs tests, verifies an extracted package and writes the ZIP and checksum under `release\`. Add `-Offline` when all Cargo dependencies are cached or `-ReleaseOnly` to skip refreshing `rust\dist\`.

From `rust\`, run `cargo clippy --locked --all-targets -- -D warnings` for static checks. The optional `cargo test --lib check_configured_usage -- --ignored --nocapture` queries installed provider usage sources. Other tests use temporary fixtures and simulated T3 runs.

