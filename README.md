# T3 Model Router

T3 Model Router turns a coding request into a plan for T3 Code. Review the account, model and reasoning effort selected for each task, then preview the handoff before sending work.

- Use the Windows desktop app to manage accounts, routing profiles and missions.
- Use the command line to plan offline or preview a mission's dispatch steps.
- Connect the optional MCP server to use the same Rust routing engine from T3 chat.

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
