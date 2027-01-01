# Install T3 Model Router

You need 64-bit Windows. Administrator access is not required.

The extension needs Node.js and a **T3 Code Nightly** build that it fits. It is tested with `0.1.19-nightly.20261231.7098`, [`0.1.18-nightly.20261223.6656`](https://github.com/pingdotgg/t3code/releases/tag/v0.1.18-nightly.20261223.6656), [`0.1.18-nightly.20261222.6640`](https://github.com/pingdotgg/t3code/releases/tag/v0.1.18-nightly.20261222.6640), [`0.1.18-nightly.20261222.6627`](https://github.com/pingdotgg/t3code/releases/tag/v0.1.18-nightly.20261222.6627) and [`0.1.18-nightly.20261221.6587`](https://github.com/pingdotgg/t3code/releases/tag/v0.1.18-nightly.20261221.6587). The installer checks other builds and says when one is untested. When T3 Code changed too much, it skips the extension and sets up the rest.

Nightly 0.1.19-nightly.20261231.7098 passed the checks of all 11 features with Router 1.17.0. Routing, plan approval, the stronger retry, rating and canceling worked in a real T3 Code window of this build, with a stand-in for Codex. Nightly 0.1.19-nightly.20261229.6992 passed the package and bridge checks with all 11 features, including standalone account usage tested separately. AI planning and a routed message worked there in a live chat with a real account.

## One command

Close T3 Code, then run this in PowerShell:

```powershell
irm https://github.com/ShadowGrey000/T3-Model-Router/releases/latest/download/install.ps1 | iex
```

`Install-T3-Model-Router.cmd` from the [latest release](https://github.com/ShadowGrey000/T3-Model-Router/releases/latest) does the same when you double-click it.

If setup finds an installation or saved router data, it offers **Install or update**, **Clean install** and **Remove**. Enter selects the first option. A fresh setup goes straight to the component list.

When the launcher, installer, ZIP and checksum are together in the release folder, the launcher uses that local package. A standalone launcher downloads setup.

| | Part |
| --- | --- |
| 1 | T3 Model Router: the app, the MCP server and the T3 Code extension |
| 2 | T3 Code system24: the theme. Its own installer asks for the look and the accent color. T3 Code can stay open for this one |
| 3 | Account usage: the limits of all accounts in Thread Details. It needs Node.js, but no router. The extension of 1 includes it |

[See each one](../README.md#choose-what-to-install). Move with the arrow keys, select with Space and install with Enter. The keys `1` to `3` select too. Enter alone installs the router, or updates what you have.

Without an interactive console, with `-Yes` or with the environment variable `NO_COLOR` set, setup prints plain text. It then asks for numbers instead, such as `1,3`.

T3 Code must be closed because it rewrites its settings while it is open. If it is running, the installer asks you to close it and waits.

| What changes | Where |
| --- | --- |
| Programs, settings and history | `%LOCALAPPDATA%\T3 Model Router` |
| Start menu entry | `T3 Model Router` |
| MCP server `t3-model-router` | `~\.t3\userdata\settings.json`. Other entries are not touched |
| [system24 theme](https://github.com/ShadowGrey000/T3-Code-system24-Theme), if you choose it | `~\.t3\userdata\themes`, and the default theme in `~\.t3\userdata\settings.json` |
| Extension or account usage | `%LOCALAPPDATA%\T3 Model Router\Control Center`, a sign-in shortcut for its bridge, and the custom frontend in `~\.t3\userdata\desktop-settings.json` |

### Options

Pass options to the `.cmd` file or to `install.ps1`.

| Option | Effect |
| --- | --- |
| `-Install router,theme,usage` | Install these without the question. Also takes numbers, such as `-Install 1,3` |
| `-SkipExtension` | Install without the extension |
| `-Theme` | Same as `-Install router,theme` |
| `-Directory "D:\Tools\Router"` | Install somewhere else |
| `-Version v1.17.1` | Install a specific release |
| `-Package .\T3-Model-Router-Windows-x64.zip` | Install from a downloaded ZIP |
| `-Yes` | Answer yes to every question. Installs the router unless you use `-Install` or `-Theme`. Stops if T3 Code is open |
| `-Remove` or `-Uninstall` | Remove the router and its T3 Code integration |
| `-CleanInstall` or `-Clean` | Unpack and check the package before removing and reinstalling the router, or standalone account usage if that is all you installed |
| `-Keep All`, `Data`, `History` or `None` | Select what survives a clean install or removal. With `-Yes`, the default is `All` |

## After installing

1. Open T3 Code with the installed custom frontend. Open an existing idle chat or start a draft.
2. Turn on **Router** beside the paperclip. This changes the current chat only. Shift+click changes the default for all chats.
3. Send a regular request. Confirm the plan if **Run without asking** is off. Check **Running now** in the chat and **General → Real time** in T3 Model Router.

With Router off, start the message with `/route` or “Use t3-model-router” for a one-time route. The bundled frontend and clients that send outside the desktop composer can still [invoke MCP manually](AGENT_RULE.md).

### Activate a source build

From the checkout, build with `cargo build --locked --release --bins --manifest-path rust/Cargo.toml`. Close T3 Code before installing an update with the packaged installer. To try the frontend from source, run `extension\install.ps1` with `-Root` pointing to the router settings folder and `-Cli` pointing to the freshly built `RouterCli.exe`. Select the printed directory under **View → Use Custom Frontend**. This command installs and starts the bridge. For the updated desktop activity view and MCP recursion guard, use a package containing the matching `Router.exe` and `RouterMcp.exe`.

## Update

T3 Code can be updated on its own. The extension fits itself to the new version, as long as its bridge runs. To update the router, close T3 Code.

Run the same command again, or `Install-T3-Model-Router.cmd` in the install folder. It keeps your settings, routing rules and history, and replaces the programs and the extension.

## Clean install or remove

The same setup menu handles both operations. To go straight to one, use one of these commands with T3 Code and the router closed.

```powershell
& "$env:LOCALAPPDATA\T3 Model Router\Install-T3-Model-Router.cmd" -CleanInstall
& "$env:LOCALAPPDATA\T3 Model Router\Install-T3-Model-Router.cmd" -Remove
```

Removal clears the programs, router MCP entry, extension and shortcuts. Clean install then installs a fresh copy. Both leave T3 Code conversations, provider sign-ins and the [separate theme](https://github.com/ShadowGrey000/T3-Code-system24-Theme#remove) alone.

| What to keep | What survives |
| --- | --- |
| `All` (Enter) | Routing data and history |
| `Data` | Settings and their backups, account mappings, availability and routing rules |
| `History` | Requests, plans, results, the data of Insights and the activity folder, including its view preferences |
| `None` | Neither category |

Setup asks for confirmation before deleting either category. Declining cancels the entire operation. For unattended use, `-Yes` keeps both unless you explicitly add a different `-Keep` value. For example, `-CleanInstall -Keep History -Yes` resets settings and imports accounts from T3 Code again.

If you installed only account usage, there is no router folder with this file. Close T3 Code and run:

```powershell
& ([scriptblock]::Create((irm https://github.com/ShadowGrey000/T3-Model-Router/releases/latest/download/install.ps1))) -Uninstall
```

## Manual setup

1. Extract `T3-Model-Router-Windows-x64.zip` to a folder you can write to. Keep the files together.
2. Run `Router.exe`. In **Accounts**, choose **Add to priority** for each account, then **Save changes**.
3. In T3 Code's MCP settings, add a **stdio** server:

   | Field | Value |
   | --- | --- |
   | Name | `t3-model-router` |
   | Command | Full path to `RouterMcp.exe` |
   | Argument 1 | `--root` |
   | Argument 2 | Full path of the extracted folder |

4. For the extension, follow the [extension README](../extension/README.md).

### Running tasks from the desktop app

T3 chats need no further setup. The live controls in **History**, and `RouterCli step` and `run`, work on one T3 project. Run `t3 thread list --json`, copy the `projectId` of a thread in that project, and set `ProjectId` and `Workspace` in `bindings.local.json`. Write backslashes twice, as in `"C:\\Projects\\MyApp"`.

## Troubleshooting

Start with the installation check. It looks at the settings, T3's command line, your accounts, the MCP server and the extension's bridge, and says how to repair what does not work. Click the line under **Auto-route** in the app's sidebar, or run:

```powershell
& "$env:LOCALAPPDATA\T3 Model Router\RouterCli.exe" doctor
```

### Retry the extension without reinstalling the app

If a manual install reports that `cargo` is missing, use the CLI included in the Windows release. Close T3 Code completely, then run these commands in PowerShell from the default installation folder.

```powershell
Set-Location "$env:LOCALAPPDATA\T3 Model Router"
.\extension\install.ps1 -Cli .\RouterCli.exe -Activate
```

Reopen T3 Code and look for the Router switch beside the paperclip. If the script says the extension does not fit your T3 Code, check for a compatible router release.

### Other issues

| You see | Do this |
| --- | --- |
| “Extension skipped” with a T3 Code version | T3 Code changed the code that routing connects to. Everything else works. Check for a newer router release |
| “The download does not match its checksum” | Run the command again |
| T3 Code looks wrong after it updated | Wait a few seconds for the reload. If it stays, choose **View → Restore Bundled Frontend** in T3 Code, then run the installer again |
| Red router icon beside the paperclip | Hover over it for the reason. The bridge may be stopped. Sign out and in, or run the installer again |
| Red router icon that says messages are sent without routing | This T3 Code build has no place for routing. T3 Code sends messages itself. Check for a newer router release |
| There is no Router switch | Select the custom frontend. Its submission hook is available on the supported T3 build |
| A send stops with a routing error | The draft is kept when T3 has not accepted it. Check the bridge, settings and target, then send again |
| An earlier routed request is unresolved | Open the T3 conversation and inspect the earlier turn. A later send can recover a matching terminal receipt or offer to clear the reservation. Clearing sends nothing |
| An account shows “Limit reached” after it reset | **Usage → Refresh usage** |
