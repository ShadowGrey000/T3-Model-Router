# Install T3 Model Router

You need 64-bit Windows. Administrator access is not required.

## One command

Close T3 Code, then run this in PowerShell:

```powershell
irm https://github.com/ShadowGrey000/T3-Model-Router/releases/latest/download/install.ps1 | iex
```

`Install-T3-Model-Router.cmd` from the [latest release](https://github.com/ShadowGrey000/T3-Model-Router/releases/latest) does the same when you double-click it.

T3 Code must be closed because it rewrites its settings while it is open. If it is running, the installer asks you to close it and waits.

| What changes | Where |
| --- | --- |
| Programs, settings and history | `%LOCALAPPDATA%\T3 Model Router` |
| Start menu entry | `T3 Model Router` |
| MCP server `t3-model-router` | `~\.t3\userdata\settings.json`. Other entries are not touched |
| Extension, if you agree | `%LOCALAPPDATA%\T3 Model Router\Control Center`, a sign-in shortcut for its bridge, and the custom frontend in `~\.t3\userdata\desktop-settings.json` |

### Options

Pass options to the `.cmd` file or to `install.ps1`.

| Option | Effect |
| --- | --- |
| `-SkipExtension` | Install the app and MCP server only |
| `-Directory "D:\Tools\Router"` | Install somewhere else |
| `-Version v1.5.0` | Install a specific release |
| `-Package .\T3-Model-Router-Windows-x64.zip` | Install from a downloaded ZIP |
| `-Yes` | Answer yes to every question. Stops if T3 Code is open |
| `-Uninstall` | Remove the router |

## After installing

1. Open T3 Code and start a new chat.
2. Turn on the **Router** switch beside the paperclip. Without the extension, open **T3 Model Router** from the Start menu and turn on **Automatic routing** in **General**.
3. Send a coding request. The chat shows the plan and waits for your approval.

Chats started before the install do not see the MCP server. If a chat does not call the router by itself, ask it to “use the model router”, or add the [optional rule](AGENT_RULE.md).

## Update

Run the same command again, or `Install-T3-Model-Router.cmd` in the install folder. It keeps your settings, routing rules and history, and replaces the programs and the extension.

## Remove

```powershell
& "$env:LOCALAPPDATA\T3 Model Router\Install-T3-Model-Router.cmd" -Uninstall
```

This removes the programs, the MCP entry, the extension and the shortcuts, and returns T3 Code to its own interface. It asks before deleting your settings and history.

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

| You see | Do this |
| --- | --- |
| “Extension skipped” with a T3 Code version | The extension supports another T3 Code build. Everything else works. Check for a newer router release |
| “The download does not match its checksum” | Run the command again |
| T3 Code looks wrong after it updated | Choose **View → Restore Bundled Frontend** in T3 Code, then run the installer again |
| **Router !** beside the paperclip | Hover over it for the reason. The bridge may be stopped. Sign out and in, or run the installer again |
| The chat does not use the router | Check that `t3-model-router` is enabled in T3 Code's MCP settings, then start a new chat |
| An account shows “Limit reached” after it reset | **Usage → Refresh usage** |
