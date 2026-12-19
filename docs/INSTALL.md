# Install T3 Model Router on Windows x64

This is a portable installation. Extracting the files installs the app. No administrator access, Rust compiler or .NET SDK is needed. T3 Code is optional for offline preview and required for live work. The CLI examples target T3 Code v0.1.17.

## 1. Extract and check the download

Download **T3-Model-Router-Windows-x64.zip** and the matching **.zip.sha256** file into Downloads. Open PowerShell and run the following for a new installation. Change the first line if you saved them elsewhere.

```powershell
$zip = "$HOME\Downloads\T3-Model-Router-Windows-x64.zip"
$dir = "$env:LOCALAPPDATA\T3 Model Router"
if ((Get-FileHash -LiteralPath $zip -Algorithm SHA256).Hash -ne ((Get-Content -LiteralPath "$zip.sha256" -Raw) -split '\s+')[0]) { throw "Checksum mismatch" }
if (Test-Path -LiteralPath $dir) { throw "Folder exists. See Updating below." }
Expand-Archive -LiteralPath $zip -DestinationPath $dir -ErrorAction Stop
Set-Location -LiteralPath $dir
.\Preview.exe --json "Inspect the code and add tests"
```

Look for `"offline": true` and a list of tasks. You can also use **Extract All** in File Explorer. Open the extracted folder containing `Router.exe`, `routes.json`, `bindings.local.json` and `schemas`. Keep them together. Double-click **Router.exe** to launch the desktop app. The app can remain active in the system tray after hiding its window.

## 2. Connect a T3 project

1. Install and start T3 Code, sign in to a provider, open a project and create a normal thread with a recognizable title. Leave the thread idle.
2. In PowerShell, run these commands from the extracted folder.

   ```powershell
   t3 --version
   t3 thread list --json | ConvertFrom-Json | Select-Object title,projectId,providerInstanceId | Format-List
   ```

   If Windows cannot find `t3`, replace it with `& "$HOME\.t3\bin\t3.cmd"` in both commands. Find your thread by title. Copy its **projectId** and **providerInstanceId**.
3. Exit the router, including the tray app. Run `notepad .\bindings.local.json`. Replace the all-zero **ProjectId** with your project ID. Set **Workspace** to your project's absolute folder, escaping backslashes as in `"Workspace": "C:\\Projects\\MyApp"`.
4. For Codex, set the **Instance** of the **personal** entry to the provider instance ID. Keep **Driver** as `codex`. For Antigravity, use the **backup_antigravity** entry instead, set its **Instance**, and change **AccountOrder** to `["backup_antigravity"]`. Keep only accounts you want to use in **AccountOrder**. Verify the **Models** and effort lists against your T3 provider. Leave **Fallback** off during setup. Save as UTF-8. Never enter access tokens or passwords here.
5. Reopen **Router.exe**. Under **Accounts**, check the provider and priority. Under **Profiles**, correct any unsupported model or effort. In **Mission**, use **Plan offline** and **Dry run** on a new mission before sending work. Planning can replace a saved task list. Live execution can consume quota and change the selected thread.

## 3. Optional T3 chat integration

In T3 Code's MCP settings, add an enabled local **stdio** server. Use the actual absolute paths printed by these commands in the installation folder.

```powershell
(Resolve-Path .\RouterMcp.exe).Path
(Get-Location).Path
```

| Field | Value |
| --- | --- |
| Name | `t3-model-router` |
| Command | First printed path, ending in RouterMcp.exe |
| Argument 1 | `--root` |
| Argument 2 | Second printed path, the entire folder as one argument |

Save and start a fresh T3 session. Ask **“Call router_mode and show my routing settings.”** A fresh install reports automatic routing off, ConfirmFirst execution and fallback off. The server waits for a client over standard input. Launching it by double-clicking will not show the desktop app. See GLOBAL_RULE_TEMPLATE.md for optional routing instructions.

## Updating or removing the app

Exit the tray app and disable the MCP entry before replacing files. Back up the entire installation privately. Extract the new ZIP to a fresh folder and copy your old **bindings.local.json** over the example. Compare any custom **routes.json** changes before reapplying them. To retain history and plans, copy **missions** and **mission.local.json** if present. Update the MCP paths if the folder changed. Repeat the preview check and re-enable MCP.

To uninstall, remove the MCP entry and any optional agent rule, exit the app and delete the extracted folder after saving any data you want to keep. This also removes the local history stored there.
