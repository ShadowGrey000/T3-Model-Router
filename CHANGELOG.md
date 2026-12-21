# Changelog

## 1.5.0

### New

- **Real time map.** Switch from Default to Real time in General to follow a routed prompt, see which account and model take each task, and watch progress and account switches.
- **Prompt improvement.** Try a rewrite in General, copy the result, or turn on automatic improvement. Choose clearer wording, more detail, steps, checks or a shorter prompt.
- **AI model picker.** Choose which decisions the AI makes, exclude individual models and favor quality, speed or saving quota.
- **History controls.** Stop saving past requests and results, or delete existing history. Each project keeps its current request so work can continue.
- **T3 Code extension.** Jump to an earlier prompt with the arrows or prompt list. The Running now card shows the account, model and effort even when Thread Details is closed.

### Fixes

- Presets now use the models and effort levels T3 lists for each account. Adding an account fills in its choices automatically.
- Opening the app no longer marks untouched settings as changed.
- Router controls stay visible when you reopen an existing chat.

## 1.4.1

Installer fixes. See [1.4.0](https://github.com/ShadowGrey000/T3-Model-Router/releases/tag/v1.4.0) for the new features.

- `Install-T3-Model-Router.cmd` stopped at the checksum when it was started from PowerShell 7.
- Uninstalling with it ended with an error after the router had been removed.
- Running the installed copy now downloads the latest release. Before, it reinstalled the same version.

## 1.4.0

### New

- **One-file installer.** One PowerShell command, or a double-click on `Install-T3-Model-Router.cmd`, installs the app, adds your T3 Code accounts, registers the MCP server and sets up the T3 Code extension. It also updates and removes the router.
- **T3 Code extension.** Shows the running account, model and effort in the message box and Thread Details, limits in the model picker, and router controls beside the paperclip.
- **General page.** A live map of what happens to a prompt, with the settings of each step beside it.
- **AI routing.** The model in your chat can split a request and pick accounts, models and effort. You choose which parts it decides.
- **Prompt, Auto and Mission modes.** Send a prompt unchanged, route each action, or run an ordered script with your own prompts.
- **Model and effort presets.** Change every model or effort at once, or set your own table with a separate account order for each kind of task.
- **Account priorities.** High, Medium and Low, with rerouting around accounts that are out of quota.
- **Switches** for account switching, quota rerouting, provider change and model routing.
- **Claude accounts** with their current models and effort levels.
- **Request history** with the last 50 prompts, their tasks and results.

### Fixed

- An account could stay on “Limit reached” after its limit had reset.
- The MCP server and CLI rejected text piped from Windows PowerShell 5.1.
- The Windows build on GitHub failed for the same reason.

### Updating from 1.3.0

Run the installer. If you extracted 1.3.0 somewhere other than `%LOCALAPPDATA%\T3 Model Router`, pass that folder with `-Directory` to keep its settings.

## 1.3.0

First public release: desktop app, CLI, offline preview and MCP server.
