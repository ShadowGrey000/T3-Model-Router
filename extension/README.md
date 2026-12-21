# T3 Code extension

Shows what each T3 Code chat is running and puts the router's controls beside the message box.

T3 Code has no plugin system for its interface, but it can load the interface from a folder through **View → Use Custom Frontend**. The extension builds that folder from your own T3 Code. The repository and the releases contain no T3 Code files.

**Supported build:** [`0.1.18-nightly.20261220.6533`](https://github.com/pingdotgg/t3code/releases/tag/v0.1.18-nightly.20261220.6533) (`5ee2fad260e5`). The patches name symbols of that build, so any other build is refused.

## What it adds

| Where | What |
| --- | --- |
| First line of the message box | Account, model and effort. **Running** during a task, **Next** between tasks |
| Thread Details | The same facts in a card that stays in view, then limit bars for Codex, Claude and Antigravity accounts |
| Top right of the chat | **Running now** shows the account, model and effort even with Thread Details closed. Click the compact card to expand it in narrow windows |
| Right edge of the chat | Arrows move to the previous or next prompt. Point at the counter for a list, then pick a prompt or choose **Load earlier prompts** |
| Model picker | The lowest remaining limit of each account |
| Beside the paperclip | Router switch, routing mode, workflow (in Mission mode), model preset, effort preset and a button that opens the desktop app |

The account, model and effort come from T3 Code's live run data, not from the saved plan. When work moves to a delegated task, they follow that task. With several tasks at once, the most recently started one is shown. Changes made with the controls apply to new requests in all projects.

## How it is built

| Step | File | What it does |
| --- | --- | --- |
| 1 | `prepare.cjs` | Checks the T3 Code build, reads the interface from `server.asar`, verifies the packed hashes and writes a copy |
| 2 | `patches/thread-ui.cjs` | Adds the account, model and effort line, the Thread Details card and the limit bars |
| 3 | `patches/account-limit.cjs` | Adds the remaining limit to the model picker |
| 4 | `composer.js`, `router.css` | Added to the page as its own script and styles |
| 5 | `install.ps1` | Starts the bridge, adds it to sign-in, and selects the copy in T3 Code |

`patches/prompt-rail.cjs` adds prompt navigation. `patches/working-target.cjs` finds the running account and model. `patches/sidebar-usage.cjs` draws the limit bars. Each patch must match its anchor exactly once, or the build stops and the bundle is removed.

## The bridge

The page cannot start programs, so the controls call `bridge.cjs`, a small Node.js server that runs `RouterCli.exe`.

- It listens on `127.0.0.1` only and accepts requests from T3 Code's own origin.
- Every request needs a random token made for that install.
- It accepts a fixed list of actions and values. No request text reaches a command line.
- It stops answering when T3 Code's files change.

The account, model and effort line works without the bridge.

## Install

The [main installer](../docs/INSTALL.md) sets this up. From a source checkout, with Node.js and Rust:

```powershell
.\extension\install.ps1
```

It prints a folder. In T3 Code press Alt, choose **View → Use Custom Frontend** and enter it. With T3 Code closed, `-Activate` selects the folder for you.

Bundles are in `%LOCALAPPDATA%\T3 Model Router\Control Center`. A new install removes the older ones.

## Turn it off

In T3 Code choose **View → Restore Bundled Frontend**. Do this before you update T3 Code. The installer's `-Uninstall` option also removes the bridge and its sign-in shortcut.

## Supporting a new T3 Code build

1. Run `node prepare.cjs --check <T3 Code resources folder>` to see the installed build.
2. Change `supported` in `prepare.cjs`, then run `install.ps1`. An anchor that no longer matches is named in the error.
3. Update that patch, and check the message box, Thread Details and the model picker in T3 Code.
4. Run `node --test "tests/*.test.cjs"`.
