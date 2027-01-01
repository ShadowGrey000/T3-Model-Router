# Changelog

## 1.17.1

**Fixed**

- Setup stopped with `RouterCli connect-t3 failed` on a PC where no account had been edited in T3 Code yet. It now finishes, and finds the Codex and Claude accounts that T3 Code adds by itself once they are signed in.
- The router also finds such an account when only other accounts were edited in T3 Code.
- When setup cannot connect to T3 Code, the error says why.
- The programs no longer need the Microsoft Visual C++ runtime, which some PCs do not have.

## 1.17.0

**New**

- **Notifications.** Windows tells you when a plan waits for approval, a request finishes, fails or needs help, a task moves to another account, or a limit resets. They also appear while the app is in the tray. Each kind has a switch in App settings.
- **Insights** is a new page. It shows runs, good results, limits reached and reported tokens by account, model, project and kind of task, over 7, 30 or 90 days or all saved runs.
- **Rate a result** as good or bad in History, or with the thumbs beside the message box when a routed request ends. `RouterCli rate` does the same.
- **Learn from results.** The AI that picks models sees how often each one did well at each kind of task. It is on by default and can be turned off in Models.
- **Projects** is a new page. A project can keep its own accounts, mode, approval, switching and presets.
- **Try again with a stronger model** in Mission. When a check finds problems, they are fixed once with a stronger model or more effort, then checked again. Off by default.
- **Limit forecast.** Usage and Accounts say when a limit will run out at the current pace, or how much will stay unused.
- **Use quota before it expires** prefers, between equal accounts, one whose weekly quota resets within a day mostly unused. Off by default.
- **Ask AI when unsure.** When the local rules recognize nothing in a prompt, your chat's model can split it. Off by default.
- The local rules understand Spanish, French, German, Portuguese, Italian and Arabic as well as English.
- **Run read-only steps together.** With MCP tools, steps that only read can run side by side. Off by default. Steps in a T3 chat still run in order.
- **Export and import** all settings, or only Mission scripts to share them. An import keeps a backup of the earlier settings.
- **Update notice.** Once a day the app asks GitHub for the newest version and tells you when there is one. It can be turned off in App settings.

**Changed**

- The pages open with **Ctrl+1** to **Ctrl+9** in the order of the sidebar. App settings moved from Ctrl+7 to Ctrl+9.
- The smallest window is 30 pixels taller, so that all pages fit in the sidebar.

**Fixed**

- Prompt navigation was left out on T3 Code Nightly `0.1.19-nightly.20261231.7098`.

## 1.16.0

**New**

- The Router switch beside the paperclip now belongs to the chat it is in. Chats you have not changed follow the default for all chats. Shift+click the switch, or use **Auto-route** in the desktop app, to change that default.
- **Cancel** beside the message box also works while a routed request runs. It stops the running step and starts no further one.
- When AI planning fails or takes longer than 3 minutes, you can send the message without the router.

**Changed**

- Planning chats are archived when planning ends, so they no longer collect in the chat list. They also no longer use plan mode, which made some models write a plan file instead of the routing decision.

**Fixed**

- A request left unfinished, for example by reloading T3 Code while it was planning, no longer blocks the chat with "Review the conversation and send again when it is ready". The next message clears it and is sent. You are only asked when a message may have been sent and T3 does not show it.
- A chat with the router turned off can send messages while the bridge is stopped.

## 1.15.0

**New**

- **Classic** in App settings brings back the look from before 1.14.0: blue-gray and mint with rounded cards. Its frames are also a **Style** for every other theme, and it has a light version.

## 1.14.0

**New**

- Accounts shows every limit of each account, with what is left and when it resets.
- **Switch at** takes any level from 1% to 99% left. **Custom per limit** gives each session, weekly and monthly limit its own level: drag the mark on its usage bar. The CLI and MCP tools accept the same settings.
- **App settings** is a new page. It sets the theme, accent, background and text size, starting with Windows, closing to the tray, always on top and the first page. **Ctrl+7** opens it.
- The programs have the app icon in Explorer, the Start menu and the taskbar. The window and tray icons take the colors of the theme.
- The desktop app follows the theme of T3 Code: its background, its accent, and the look of system24 or SHADOW. A change in T3 Code shows within seconds.

**Changed**

- **Quota rerouting** can be turned off while **Switch early** is on. Existing settings keep their effect.
- New switch levels apply to the last reading at once instead of after the next one.
- Starting the app while it runs shows the running window instead of opening a second one.

**Fixed**

- A window hidden in the tray comes back when you click the tray icon.

## 1.13.2

- Fixed a startup error in the PowerShell one-line installer. Setup now opens the menu when `-Keep` is omitted and still checks explicit choices before making changes.

## 1.13.0

- Setup now offers update, clean install and removal with separate choices for routing data and request history.
- The extension recognizes direct React calls, shared memo statements and the updated prompt navigation callback in T3 Code Nightly 6978. Compatibility checks ignore helpers added by earlier patches.

## 1.12.0

**Changed**

- The installer has a new look: a logo, a menu with arrow keys, a download bar and a route line that shows each step. `-Yes`, `NO_COLOR` and terminals without colors get plain text.
- The uninstaller has the same look.

**Fixed**

- Setup in Windows PowerShell no longer flashes a progress banner while it unpacks the download.

## 1.11.0

**New**

- The installer asks what you want: **1** T3 Model Router, **2** the [T3 Code system24](https://github.com/ShadowGrey000/T3-Code-system24-Theme) theme with its look and accent color, **3** account usage. Choose one or several, such as `1,2`. The theme's own installer on Windows asks the same.
- **Account usage** can be installed without the router. It adds the limits of all your Codex, Claude and Antigravity accounts to Thread Details and nothing else.
- `-Install router,theme,usage` chooses without the question.

**Changed**

- Enter at the question updates the parts you have. The separate question about the theme is gone.

## 1.10.0

**New**

- Thread Details has an **order** toggle (`by limit` / `by account`) above the usage limit cards. Switch to **by account** to group each account's session, weekly and monthly limits under its own name inside each provider card. The choice is saved in T3 Code.

## 1.9.2

**New**

- The limits in Thread Details show the same figures as T3 Code's own Usage page: the total left, the pace and the next reset, and one bar per account. The look follows the [system24](https://github.com/refact0r/system24) theme, with the accent color of your T3 Code theme.
- These cards show only the bars, in the accent color, and the names of the limits. Point at a card for the accounts, figures and reset times, or click it to keep them. A theme can give the bars another color with `--router-bars`.
- A session shows 0% left while the weekly limit of that account is used up.

**Changed**

- Thread Details no longer repeats the account, model and effort. The first line of the message box shows them.

**Fixed**

- The one-line install could not add the extension on PCs where Windows blocks PowerShell script files, which is the default. It ended with "Extension not installed" and "running scripts is disabled on this system".

## 1.9.1

**Fixed**

- The extension did not fit T3 Code `0.1.18` and Nightly builds from `0.1.18-nightly.20261225.6803` on, such as `0.1.19-nightly.20261226.6833`. T3's build now moves the code that sends a message out of its component. The patches follow it there and still fit older builds.

## 1.9.0

**New**

- The installer asks if you also want the [system24 theme](https://github.com/ShadowGrey000/T3-Code-system24-Theme) for T3 Code: square labeled frames, dark greys and an accent color you choose. It is off unless you say yes. Add `-Theme` to install it without the question.

## 1.8.1

**Fixed**

- The extension did not follow the update to T3 Code Nightly `0.1.18-nightly.20261223.6701`, and T3 Code opened with its own interface. T3 now keeps large files, such as fonts and document viewers, beside its archive. The router reads them there.

If this happened to you, install 1.8.1. The installer selects the extension in T3 Code again.

## 1.8.0

**New**

- The extension follows T3 Code updates by itself. The bridge notices the new version, fits the extension to it within seconds, and T3 Code reloads the page. You no longer restore the bundled frontend or run the installer again.
- Each part of the extension stands alone. When T3 Code changes the code one part connects to, only that part is left out. Before, one missing place turned everything off.
- If routing itself has no place in a build, T3 Code opens with its current interface and sends messages itself. The router icon turns red and says so. If the changed page does not open, or cannot be built, T3 Code gets its own interface back.
- The installation check names the parts that a T3 Code build has no place for.

**Fixed**

- The extension did not fit T3 Code Nightly `0.1.18-nightly.20261223.6683`. Its patches now apply there, and need less of T3's surrounding code to stay the same.

## 1.7.0

**New**

- A refreshed app: clearer type and colors, figures as tiles on Usage and Real time, two account cards side by side, and time left until each limit resets.
- **Auto-route** is a switch in the sidebar and saves at once.
- The app checks its installation and says how to repair what does not work. `RouterCli doctor` prints the same check.
- Keyboard shortcuts: Ctrl+S saves, Ctrl+1 to Ctrl+6 open the pages, F5 reads everything again, Escape closes a question.
- `RouterCli --version`, and help that lists every option.
- Questions from several chats now stack in T3 Code instead of covering each other. Escape cancels one, and its buttons stay in view.

**Fixed**

- **Wait for a reset** (before: Unlimited rotation loop) stopped the request the first time every account was at its limit. It now waits and continues in the chat, in the app and over MCP, and you can cancel the wait.
- With **Provider change** off, an excluded first account still decided which provider was used.
- **Use original** still sent the improved text in Prompt mode.
- Tool thinking could pick an excluded account.
- The newest version of a model family was compared as text, so 6.10 counted as older than 6.9.
- The chat could not change prompt acceptance, excluded accounts, the 1% switch or the reset wait. MCP clients that send `arguments: null` no longer get an error.
- Changing two controls quickly beside the message box kept only the last change, and a busy bridge could leave them disabled.
- The extension did a full pass over the page on every frame of a reply. It now does so a few times a second. A chat row it had hidden could stay hidden after T3 Code reused it for another chat.
- A routed run longer than an hour was reported as lost while T3 Code still showed it.
- The prompt improvement card was cut off at the default window size.
- Repeated T3 status updates made activity files grow. Leftover files of finished requests are removed after 30 days.
- History showed a request on its first step as "Not run", and a failed or canceled one the same way. It now says Running, Waiting for you, Failed or Canceled.
- The plan table had one column too many in its header line, so chats showed it as plain text.

## 1.6.7

- Added T3 Code Nightly `0.1.18-nightly.20261223.6656` to the tested builds. The extension's changes still fit without new code, so the installer no longer calls this build untested. Run the installer again after updating T3 Code, because the update leaves the extension built for the older version.

## 1.6.6

- Added extension support for T3 Code Nightly `0.1.18-nightly.20261222.6640`. On 1.6.5 the extension stopped working after that update.
- The extension now finds T3 Code's renamed internal variables by itself, so an update that only renames things no longer needs a router release. Run the installer again after updating T3 Code.
- The installer tries every change on a temporary copy of T3 Code's interface first. If something is missing or unclear, it skips the extension and says what did not fit. It also says when your T3 Code build has not been tested.

## 1.6.5

- Real time says when **Save history** is off, which removes requests as they finish, and can turn it on.
- Active filters are listed above the cards and can be removed one by one. A counter you clicked no longer stays filtered after a restart.
- **Delete saved history** also removes finished requests saved by 1.5.0 or earlier. Requests with work left are kept.
- Requests without a chat title are named after their prompt instead of "Local request" or a chat ID.
- Real time now shows each request saved by 1.5.0 or earlier as one card, with its tasks, attempts, account switches and token usage. Before, its prompt, plan and every step result were separate cards, most of them blank.
- Older requests that failed, were blocked or were stopped show that status instead of Stale.
- The task count is no longer cut off by the progress bar. Requests without tasks say so instead of showing a full bar.
- Running and planned tasks use the same provider name, so the Provider filter lists each provider once.

## 1.6.4

- Fixed “The output schema is not a usable JSON Schema” blocking AI routing and prompt enhancement in T3 Code. T3 disables regular expressions in output schemas. The router still checks for blank goals and enhanced prompts before sending.

## 1.6.3

- Fixed AI planning producing missing or blank task goals in Auto and adaptive Mission routing. The output schema now requires the same goal fields the router validates, while Prompt and fixed scripts retain their existing wording.
- Both the extension and desktop planner now use the same schema for the selected mode. Prompt enhancement also requires a nonblank improved prompt when enabled.
- Incomplete decisions still stop before sending and leave the user's draft intact.

## 1.6.2

- Fixed prompt enhancement failing to find existing text in a new chat. Missing draft and project errors now give distinct instructions.
- Fixed routing new chats on Nightly 6627 trying to load a server thread before it was created.
- Future T3 Code versions with a byte-identical complete frontend to a supported build can reuse its extension adapter. The bridge checks both T3 archives after an update and continues when the frontend is unchanged.
- Changed frontends remain blocked until an adapter is verified. The desktop app and MCP server remain available independently of extension compatibility.

## 1.6.1

- Added extension support for T3 Code Nightly `0.1.18-nightly.20261222.6627` and kept support for `0.1.18-nightly.20261221.6587`.
- Fixed manual extension installation on Windows. The installer uses the packaged RouterCli.exe without requiring Rust or Cargo.
- Setup now reports whether it installed the extension. On other T3 Code builds the desktop app and MCP server remain available.

## 1.6.0

Made for T3 Code Nightly [`0.1.18-nightly.20261221.6587`](https://github.com/pingdotgg/t3code/releases/tag/v0.1.18-nightly.20261221.6587). On other builds the installer sets up everything except the extension.

### New

- **Routing before the model starts.** With Router on, a normal message in T3 Code is planned, approved and sent to the chosen account and model, and its steps run in the same chat. Before, the chat's model had to call the router first. With Router off, start a message with `/route` to route it once.
- **Real time dashboard.** Follow requests from several projects and chats at once. Search, filter, sort and pin them, open the execution map of each one, and jump to its T3 Code chat.
- **Enhance prompt button.** Turn on **Enhance manually**, press ✨ beside the paperclip and compare both versions before replacing your draft. Automatic improvement can ask first too. Choose the account, model and effort it uses.
- **Account picker in T3 Code.** Choose the first account, AI or your custom order beside the message box. The controls are smaller and also appear in side chats.
- **Exclude an account** from routing without removing it.
- **Fallback at 1%** switches accounts before a limit is fully used. **Unlimited rotation loop** keeps checking until an account resets.

### Changed

- Requests are saved one file each, so several chats can be routed at the same time. Older history is still shown.
- With **Save history** off, prompts and results are also removed from finished requests.
- Router planning and prompt enhancer chats are hidden in the T3 Code sidebar.
- Routing works from very deep install folders. Windows used to refuse paths over 260 characters.

### Updating

Run the installer again. If your T3 Code is older, update it first: choose **View → Restore Bundled Frontend**, update T3 Code, then run the installer.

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
