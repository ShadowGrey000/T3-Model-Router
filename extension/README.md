# T3 Code extension

Routes regular desktop composer submissions and shows what each T3 Code chat is running.

T3 Code has no plugin system for its interface, but it can load the interface from a folder through **View → Use Custom Frontend**. The extension builds that folder from your own T3 Code. The repository and the releases contain no T3 Code files.

**Tested builds** `0.1.19-nightly.20261231.7098`, [`0.1.18-nightly.20261223.6656`](https://github.com/pingdotgg/t3code/releases/tag/v0.1.18-nightly.20261223.6656), [`0.1.18-nightly.20261222.6640`](https://github.com/pingdotgg/t3code/releases/tag/v0.1.18-nightly.20261222.6640), [`0.1.18-nightly.20261222.6627`](https://github.com/pingdotgg/t3code/releases/tag/v0.1.18-nightly.20261222.6627) and [`0.1.18-nightly.20261221.6587`](https://github.com/pingdotgg/t3code/releases/tag/v0.1.18-nightly.20261221.6587). T3 gives its internal variables new names whenever its interface changes. The patches find those names from the code around them, so a build that only renames things works without a router update. Every place must be found exactly once. If T3 changed the code itself, the feature that needs it is left out and the others stay. The installer only stops when routing does not fit. The check cannot prove that an untested build behaves the same, so the installer says when a build is untested.

Nightly 0.1.19-nightly.20261231.7098 passed the checks of all 11 features with Router 1.17.0. Routing, plan approval, the stronger retry, rating and canceling worked in a real T3 Code window of this build, with a stand-in for Codex. Nightly 0.1.19-nightly.20261229.6992 passed the package and bridge checks with all 11 features, including standalone account usage tested separately. AI planning and a routed message worked there in a live chat with a real account.

## What it adds

| Where | What |
| --- | --- |
| First line of the message box | Account, model and effort. **Running** during a task, **Next** between tasks |
| Thread Details | A card for each provider's Codex, Claude and Antigravity accounts: total left, pace, and reset times, with an **order** toggle (`by limit` / `by account`) above the cards. At rest only the bars and headings show, in the accent color. Point at a card for the rest, or click it to keep it |
| Top right of the chat | **Running now** shows the account, model and effort while Thread Details is closed. Click the compact card to expand it in narrow windows |
| Right edge of the chat | Arrows move to the previous or next prompt. Point at the counter for a list, then pick a prompt or choose **Load earlier prompts** |
| Model picker | The lowest remaining limit of each account |
| Beside the paperclip | Router switch, ✨ Enhance prompt (with **Enhance manually** on), first account, routing mode, workflow (in Mission mode), model preset, effort preset and a button that opens the desktop app |
| Beside the message box | Plan approval, routing progress, a cancel button, and for a few minutes after a routed request ends, buttons to rate its result |

The account, model and effort come from T3 Code's live run data. When work moves to a different target, the indicators follow that run or delegated task. The Router switch applies to its chat, and Shift+click changes the default for all chats. The other controls apply to new requests in all projects.

## Account usage alone

Option 3 of the installer adds only the usage cards in Thread Details (`install.ps1 -Usage`). The copy then has one changed T3 Code file, no router controls and no routing, and needs no router app. The bridge still runs, because it fits the copy to T3 Code after an update. It refuses every other request.

![Usage cards of three providers, ordered by limit and by account](../docs/screenshots/account-usage.png)

## Automatic submissions

Enable **Router** in a chat and send an ordinary message from a new draft or idle chat. When Router is off, `/route <request>` or a leading “Use t3-model-router” enables it for that message. The hook reads the saved setting on each eligible send. **ConfirmFirst** approves the plan and T3 still prompts for its own permissions.

The router picks a target before submitting the original T3 command. The first turn retains the normal message, attachments, file mentions, project, branch, worktree setup and runtime modes. Auto and Mission can add ordered steps to that conversation. With **Try again with a stronger model** on, a check that finds problems ends its reply with `Router step status: failed`, and the next two steps fix them and check again. A confirmed provider usage failure can switch to another eligible account and continue in the same chat. Uncertain transport outcomes stop and retain the reservation. The next message closes it, and asks first if T3 does not show the earlier message.

The hook covers the regular desktop composer. T3 system messages, provider callbacks, CLI and mobile sends, side-chat and multi-model fan-out controls, queued edits, and approval answers use their existing T3 paths. A regular send into a busy chat can wait for the active turn to finish before it can route. The bundled frontend offers manual MCP routing.

T3 builds this frontend from internal, version-specific assets. After a T3 update, sends wait the few seconds until the bridge has fitted the interface. A stopped bridge blocks sends in chats that use the router. Turn the switch off in the chat, restart the bridge or restore the bundled frontend. The router passes the original attachment references to T3's native send and permits provider changes when T3 reports that the conversation supports handoff. T3 controls attachment upload and the contents of history handoffs; earlier attachment bytes may be unavailable to a different provider. The target still has to pass T3's availability check.

## How it is built

| Step | File | What it does |
| --- | --- | --- |
| 1 | `prepare.cjs` | Reads the interface from `server.asar`, verifies the packed hashes, applies every feature that fits and writes the copy |
| 2 | `patches/thread-ui.cjs` | Adds the account, model and effort line, the card in the chat and the limits |
| 3 | `patches/account-limit.cjs` | Adds the remaining limit to the model picker |
| 4 | `composer.js`, `chats.mjs`, `router.css` | Added to the page as its own script and styles |
| | `recover.js` | Asks the bridge for T3's own files when the changed page does not open |
| 5 | `install.ps1` | Starts the bridge, adds it to sign-in, and selects the copy in T3 Code |

`patches/features.cjs` lists the features and adds each one completely or not at all. `patches/names.cjs` finds the files and variables that the patches use. `patches/prompt-rail.cjs` adds prompt navigation. `patches/working-target.cjs` finds the running account and model. `patches/sidebar-usage.cjs` draws the limit bars.

`patches/submission.cjs` connects the composer to `submission.mjs` and exposes narrow T3 projection and planning operations through the same environment command host as native sends.

## After a T3 Code update

The bundle holds everything needed to build it again, and the bridge looks at T3 Code's two archives every 2 seconds (`update.cjs`).

1. While the archives are missing or still changing, it waits. The page cannot use the router with a T3 Code it was not built for.
2. It rebuilds the copy in place, with `index.html` last. T3 Code watches that file and reloads the page. The folder, port and token stay the same, so no T3 Code setting changes.
3. A feature that does not fit is left out. `bridge.json` keeps the reason for each.
4. If the page stays on the splash screen after a script error, it tells the bridge, which puts T3's own files in the copy.
5. If the copy cannot be built five times in a row, the bridge removes its `index.html`. T3 Code then starts with its own interface. The next T3 Code update is tried again.

## The bridge

The page cannot start programs, so the controls call `bridge.cjs`, a small Node.js server that runs `RouterCli.exe`.

- It listens on `127.0.0.1` only and accepts requests from T3 Code's own origin.
- Every request needs a random token made for that install.
- It accepts a fixed list of actions and values. No request text reaches a command line.
- The submission endpoint uses the same credentials and origin rules as the panel. It forwards structured requests on stdin.
- After a T3 Code archive changes, it refuses requests until the interface fits the new version.

The account, model and effort line works without the bridge.

## Install

The [main installer](../docs/INSTALL.md) sets this up. From a source checkout, with Node.js and Rust:

```powershell
.\extension\install.ps1
```

It prints a folder. In T3 Code press Alt, choose **View → Use Custom Frontend** and enter it. With T3 Code closed, `-Activate` selects the folder for you.

Bundles are in `%LOCALAPPDATA%\T3 Model Router\Control Center`. A new install removes the older ones.

## Turn it off

In T3 Code choose **View → Restore Bundled Frontend**. The installer's `-Uninstall` option also removes the bridge and its sign-in shortcut.

## Supporting a new T3 Code build

1. Run `node prepare.cjs --check <T3 Code resources folder>`. It tries every feature on a temporary copy and names those that do not fit, with the pattern.
2. Find the changed code in T3's files and update that pattern in `patches/` and in `tests/t3-code.cjs`. `patches/names.cjs` explains the patterns.
3. Run `install.ps1`, check the message box, Thread Details, the model picker and a routed message in T3 Code, and add the build to `tested` in `prepare.cjs`.
4. Run `node --test "tests/*.test.cjs"`.

`.github/workflows/nightly.yml` does steps 1 and 4 each day on the newest Nightly. It cannot sign in to a provider, so a live chat still needs a person.

For the submission integration tests, build RouterCli and set `T3_ROUTER_TEST_CLI` to its absolute path before running Node's tests. The tests use a temporary bridge and settings, the real Rust router, and mocked native T3 projections.
