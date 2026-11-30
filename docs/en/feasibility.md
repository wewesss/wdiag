[← README](../../README.md) · [Français](../fr/feasibility.md)

# Feasibility — Spike A: capturing the "Folder In Use" dialog

Probe: [tools/spike-a/spike-a.ps1](../../tools/spike-a/spike-a.ps1) (Windows PowerShell 5.1, `System.Windows.Automation`).

## Run 1 — `auto` mode (2026-11-29)

- Machine: Windows 11 Pro, build 10.0.26300, `fr-FR` UI.
- Lock: a `powershell.exe` whose current directory is `src\wdiag-test-lock`.
- Trigger: `Shell.Application.NameSpace(dst).MoveHere(src\wdiag-test-lock, 0)` run in a separate `powershell.exe` process. The dialog therefore lives in **that process**, not in `explorer.exe`.

Result (`summary.json`):

| Measure | Value |
|---|---|
| Dialog found | yes, class `OperationStatusWindow`, title "Dossier en cours d'utilisation" |
| Launch → dialog delay | 2065 ms (includes PowerShell startup, UIA polling every 100 ms) |
| Full path in the UIA tree | **no** |
| Parent folder path in the tree | **no** |
| Base name in the tree | yes (`eltItemName`) |
| Lock released, then `Recommencer` (Retry) via `InvokePattern` | yes, folder moved within 5 s |

Captured UIA tree:

```text
Window   "Dossier en cours d'utilisation"  class=OperationStatusWindow  patterns=[Window,Transform]
  Pane   class=OperationTileHost
    Button "Moins de détails"              aid=eltDisplayModeBtn
    Group  "Déplacement d'un élément de src vers dst - 0% terminé"  aid=eltTile1  class=OperationTileDialog
      Text "Cette action ne peut pas être réalisée car le dossier ou l'un des fichiers est ouvert dans un autre programme. …"  aid=eltInterruptDescription
      Text "wdiag-test-lock"                   aid=eltItemName
      Text "Date de création : 29/11/2026 12:49" aid=eltItemProps
      Button "Recommencer"  aid=eltInterruptRetryBtn   class=InterruptResponseButton3d  patterns=[Invoke]
      Button "Annuler"      aid=eltInterruptCancelBtn  class=InterruptResponseButton3d  patterns=[Invoke]
```

## What this establishes

1. **Detection does not depend on the language.** The `AutomationId`s (`eltInterruptRetryBtn`, `eltInterruptCancelBtn`, `eltItemName`, `eltInterruptDescription`) and the `OperationStatusWindow` class are internal identifiers. They still have to be confirmed on an English UI and on Windows 10.
2. **Driving the original dialog works**: `Recommencer` (Retry) and `Annuler` (Cancel) expose `InvokePattern`, no click by coordinates. The loop "release the lock → Retry → operation done" is demonstrated.
3. **The absolute path is not exposed.** The dialog gives the base name and the *display names* of the source and destination folders ("de src vers dst"), not paths. The main risk of the framing (§4.2) is confirmed.

## Trap found (2026-11-29)

- Explorer **reuses** one `OperationStatusWindow`: it exists before the operation, and a single window can hold several blocks (`OperationTileDialog`), one per operation.
- A capture script took the first "Dossier en cours d'utilisation" dialog that was open. It was a real user operation on another folder, and the script triggered "Recommencer" on it.
- Rule: act only on the **block** whose `eltItemName` and `eltItemProps` (creation date) match the verified target. Otherwise, trigger nothing. Test folders carry `test` in their name (`wdiag-test-lock-<timestamp>`).
- The corrected probe applies this rule. Run 2 in `auto` mode: test block found (1 block in the window), "Recommencer" triggered on that block only, folder moved.

## Run 3 — `manual` mode, drag and drop in Explorer (2026-11-29)

- Dialog hosted by `explorer.exe`, same reused window, same tree and same `AutomationId`s as in `auto` mode.
- Test block recognised by name and creation date. Lock released, then "Recommencer" triggered through UIA: folder moved to `work-…\` (confirmed on disk). The `moved_after_retry: false` in the summary comes from the probe, which only checked `dst\`.
- The block title gives the source and destination display names ("de src vers work-20261129-125912"), still without a full path.

## Spike B — who holds the folder (2026-11-29)

Tool: [tools/spike-b](../../tools/spike-b) (`wdiag-scan <path> [--json]`, Rust + `windows-sys` 0.59, 158 KiB release). Test locks: [tools/spike-b/make-locks.ps1](../../tools/spike-b/make-locks.ps1).

Method:
- `NtQuerySystemInformation(SystemExtendedHandleInformation)` for the handle inventory. The "File" type is found by opening a handle of the tool on itself.
- `DuplicateHandle` without `DUPLICATE_CLOSE_SOURCE`, then `GetFileType == DISK` before `GetFinalPathNameByHandleW` (pipes are skipped and cannot hang the scan), and comparison by path components.
- Modules are read with Toolhelp.
- The command line comes from `NtQueryInformationProcess(ProcessCommandLineInformation)`.

| Test case | Expected PID | Found | Reason |
|---|---|---|---|
| Current directory of a `powershell.exe` | 49728 | yes | `handle:dir` |
| File open without DELETE sharing | 97984 | yes | `handle:file` |
| Executable started from the folder | 75656 | yes | `module` |

- Full scan in 0.85 to 1.06 s (inventory 50 ms, handles 0.5 to 0.7 s, modules 0.3 s), without elevation.
- **Limit**: elevated or protected processes cannot be inspected without admin rights. A holder among them would stay invisible.
- The current directory appears as an ordinary folder handle: there is no need to read the PEB to detect it.

## Leads for the path (to test, Spike A')

- **ICopyHook** (documented shell extension, `HKCU\Software\Classes\Directory\shellex\CopyHookHandlers`): Explorer calls it before any move, copy, rename or delete of a **folder**, with the full source path. It does not cover single files. It is a DLL loaded into Explorer through the official mechanism, not an injection. It must be checked that it is still called on Windows 11 (build 26300) and by the new copy UI.
- **Explorer window context** (`IShellWindows`, current folder of the owning window) combined with the base name and the display name of the source folder, with an existence check. Ambiguous for a drag and drop between windows and for multiple operations.
- **Handle inventory** filtered on the base name: find the directory handles whose last component is `eltItemName`. This gives candidates, never a proof.

## Still to measure

- English UI and Windows 10.
- Scaling other than 100 %.
- The real Explorer restart by the Restart Manager.
- The UAC flows ("End as administrator", "Scan as administrator").
- A long operation under the panel.
- The real taskbar, a real `TaskbarCreated` and the real GitHub endpoints.

## Replacement MVP (2026-11-29)

Code: [app](../../app) (Rust, `windows` 0.62.2 and `windows-registry` 0.6.1 for COM, UIA, Win32 and the scan; no other binding dependency). Test: [tools/e2e/run.ps1](../../tools/e2e/run.ps1).

Findings:
- **UIA cannot read a hidden window.** After `SW_HIDE` on the `OperationStatusWindow`, `FindAll` returns no block. To re-check the block, invoke Retry/Cancel or check after a crash, the program briefly shows the original again (`SW_SHOWNA`, under its own window), reads the tree, then hides it again if it is still blocked.
- **Event-driven detection**: `SetWinEventHook` on `EVENT_OBJECT_CREATE`, `SHOW`, `REORDER` and `NAMECHANGE`, filtered on the class of the root window. The block that appears in the test process window is seen without polling. Case of a window reused by `explorer.exe`: not measured.
- **Path**: folders of the open Explorer windows (`IShellWindows`, `LocationURL`), kept if the folder display name appears in the block title ("de X vers Y", "de X", "from X to Y") and if the creation date (minute) matches. One verified candidate only, otherwise the original stays. The tests use `--test-hint-dir`.
- **Block date rounded by Explorer.** Measured on folders whose creation date is set to `12:30:ss.fff`: `ss` up to 58.0 s shows `12:30`, from 58.5 s shows `12:31`. The block therefore shows the minute of (creation + about 1.5 s). The program accepts the minute of the creation and that of creation + 2 s. Without this, a folder created in the last two seconds of a minute was never resolved (original left in place, intermittent e2e test). The e2e test creates the folder of scenario 4 at `hh:mm:59.5` to cover this case.
- **Native window**: `WdiagDialog` classes. The managed UIA subsystem of PowerShell 5.1 offers no proxy for classic Win32 controls (even `winver.exe` appears as a `Pane` with no pattern): the test therefore drives our window with Win32 messages (`LVM_*`, `BM_CLICK`) and keeps UIA for the original dialog.

Measures (run `tools/e2e/run.ps1`, exit 0, 4 scenarios out of 4):

| Measure | Value |
|---|---|
| Trigger launch → `WdiagDialog` window | 2.4 s (includes PowerShell startup) |
| Original hidden while our window is shown | yes |
| Lock row: reason | "répertoire ouvert" (open directory) |
| End and retry → folder moved, lock and UI ended | yes, under 10 s |
| UI killed → original visible again | 145 to 178 ms |
| Item without the `wdiag-test-` prefix | no window, original visible |
| Retry with the lock still held → list refreshed, then Cancel | yes |
| Idle watcher (30 s) | 2.9 MiB private, 202 handles, 7 threads, 0.27 s cumulative CPU (startup and scenarios included) |
| Release binary | 322,048 bytes |

Not verified: dialog hosted by `explorer.exe`, English, Windows 10, DPI other than 100 %, foreground actually obtained.

## ICopyHook (2026-11-29)

Code: [hook](../../hook) (`wdiag_hook.dll`, `#![no_std]`, no dependency: COM and the two `user32`/`kernel32` imports written by hand), receiver in [app/src/copyhook.rs](../../app/src/copyhook.rs), installation in [app/src/install.rs](../../app/src/install.rs). Test: scenario `hook-exact-path` of [tools/e2e/run.ps1](../../tools/e2e/run.ps1).

Findings:
- **Interface**: `ICopyHookW`, IID `000214FC-0000-0000-C000-000000000046` (definition of the `windows` 0.62.2 crate), single method `CopyCallback(hwnd, wFunc, wFlags, pszSrcFile, dwSrcAttribs, pszDestFile, dwDestAttribs) -> UINT`. The hook always answers `IDYES` (6) and only sends a `WM_COPYDATA` (50 ms at most, `SMTO_ABORTIFHUNG | SMTO_BLOCK`) to the message-only window `WdiagWatcher` if it exists.
- **Called on Windows 11 build 26300**: a trigger `powershell.exe` running `Shell.Application.NameSpace(dst).MoveHere(folder, 0)` loads `wdiag_hook.dll` (path `%LOCALAPPDATA%\wdiag\wdiag_hook.dll`) and the hook receives the full source path. The "Folder In Use" dialog is hosted by that same process: the PID of the hook host equals the PID of the dialog window, which serves as the matching key.
- **Exact path measured**: two folders `wdiag-test-homonym-<timestamp>` with the same name and the same creation minute, in two parent folders, only one locked and moved. Without `--test-hint-dir` and without an open Explorer window, `resolve` cannot decide; with the hook the window shows the path of the locked folder, the other homonym is discarded. Trigger launch → window: 2.1 to 2.4 s (4 runs).
- **Install lock**: a loaded DLL cannot be overwritten. `--install-hook` reuses the file if it is identical, otherwise writes `wdiag_hook.<n>.dll` and points the registry at it.
- **Explorer and restart**: measured on window-factory `explorer.exe` processes (`/factory,{…} -Embedding`, started by `Start-Process explorer.exe <folder>`), operation `Folder.MoveHere(folder, 20)` run in that process.
  - Hook registered before the process starts: the DLL is loaded at the first operation on a folder.
  - Hook registered after a first operation of the process: the DLL is **not** loaded by the second operation, nor by a third one 8 s later (2 tries).
  - Conclusion: Explorer reads the copy hook list once per process. An `explorer.exe` that is already running and has already done an operation on a folder does not pick up the hook without a restart. The main shell (PID 9064, running since 21/11) was not touched: this is a deduction, not a measure on it.
  - The factory process keeps the DLL loaded until it exits (about 1 minute of inactivity) even after `--uninstall-hook`.
- **Size (current state, replaces the first-draft measures: `windows-sys`, static CRT, unwinding `panic`)**: `wdiag_hook.dll` is **4,096 bytes**: `#![no_std]`, no allocator, no CRT, `panic = "abort"` (shared `release` profile) and a panic handler that calls a function that is never defined, so any remaining panic path breaks the link. `wdiag.exe` links the **dynamic UCRT** (`ucrt.lib` instead of `libucrt.lib`, see `app/build.rs`). The first draft (198,144-byte DLL with static CRT, 514,048-byte `.exe`) no longer describes the code.
- **Idle watcher (30 s)**: 2.7 to 2.8 MiB private, 188 to 196 handles, 7 to 10 threads, 0.28 s cumulative CPU, with the `WdiagWatcher` window added (first draft; see the section "Taskbar, network, translations, updates" for the current state).

### `CopyCallback` latency (measures of the slimming run, 2026-11-29)

| Case | Latency |
|---|---|
| No watcher (`WdiagWatcher` window absent) | p50 0.3 µs |
| Watcher listening | p50 10.2 µs, p99 86 µs |
| Watcher blocked (no longer answering) | bounded to about 50 to 65 ms (`SendMessageTimeoutW`, 50 ms, `SMTO_ABORTIFHUNG \| SMTO_BLOCK`) |

The hook always answers `IDYES`, reads only the source path (1,024 characters at most) and can neither allocate nor panic. These values come from the slimming run and were not re-measured with the taskbar icon (the hook and the message-only window `WdiagWatcher` did not change).

Not verified: hook in the main `explorer.exe` (drag and drop, rename, delete through the UI), single files (not covered by `Directory`), English, Windows 10.

## One exe, status panel, menu, administrator helper (2026-11-29)

Code: [app/src/install.rs](../../app/src/install.rs), [restart.rs](../../app/src/restart.rs), [elevated.rs](../../app/src/elevated.rs), [wire.rs](../../app/src/wire.rs), [ui.rs](../../app/src/ui.rs), [app/build.rs](../../app/build.rs). Test: [tools/e2e/run.ps1](../../tools/e2e/run.ps1), 10 scenarios.

Findings:
- **Embedded DLL**: `app/build.rs` runs `cargo build --release -p wdiag_hook` with a `--target-dir` under `OUT_DIR`, then `include_bytes!`. `cargo build --release` at the root now builds only `app` (`default-members`). First draft: `wdiag.exe` 778,752 bytes, including the 198,144-byte DLL; after slimming (4,096-byte DLL): 420,864 bytes. Incremental rebuild: about 5 s.
- **Installation, measured with the test `--install-root` and `--reg-root`**: install 184 ms, re-run at the same version 17 ms, uninstall 128 ms (folder removed by the deferred `cmd` within 15 s). The confirmation and final TaskDialog boxes are driven by `WM_COMMAND` (`IDCANCEL` installs nothing, `IDOK` installs). An update (registry version set back to 0.0.1) closes the old watcher with `WM_CLOSE` on its `WdiagWatcher` window, starts a new one (different PID), does not change the DLL and asks for no Explorer restart. A second instance exits by itself (mutex `Local\wdiag-watcher<label>`). The real `Run`, `Uninstall`, `Classes` keys and `%LOCALAPPDATA%` are identical before and after.
- **Bug found by the test**: the `Run` value was not removed at uninstall, because `CURRENT_USER.open` opens read-only; fixed with `options().write()`.
- **Status panel**: after "End and retry", the original window is shown again (in the foreground, without activation) and our window becomes a panel without resizable borders, under it. Measured with `DWMWA_EXTENDED_FRAME_BOUNDS`: left offset 0 px, vertical gap 0 px, width gap 0 px; panel 449 × 134 px against 656 × 479 px for the full window. The text "<exe> (PID n) ended / Operation in progress…" stays at least 1 s, then "Done" 2 s (closing measured 2,046 ms later), folder moved. The panel follows the original window with a 200 ms timer (per-monitor DPI: `WM_DPICHANGED` recomputes).
- **Context menu**: `WM_CONTEXTMENU` received with `lParam = -1` (Shift+F10 and the Applications key) opens a 5-entry menu (`GetMenuItemCount` via `MN_GETHMENU`). `WM_KEYDOWN` messages posted to the `#32768` window (Down, Enter) activate "Copy PID": the clipboard receives the PID of the lock. The test restores the previous clipboard text.
- **Administrator helpers started without elevation**: `--elevated-kill` refuses a wrong creation timestamp (code 1), PID 4 (code 1), a missing argument (code 2) and kills the test lock with the right timestamp (code 0); `--elevated-scan` answers once through `WM_COPYDATA` (tag `0x53444C57`, text `WDIAG-SCAN 1 <pid> <non-inspectable> <n>` then one line per process), with the PID of the lock and the reason "directory". About 170 processes cannot be inspected without administrator rights on this machine.
- **Private desktop**: the test runs on a desktop created by `CreateDesktop` (the script relaunches itself on it). The test "Folder In Use" dialogs live there in the trigger process, `SetWinEventHook` and UIA see only that desktop: a watcher started by hand on the normal desktop (here the old version) does not react, and the 10 scenarios pass in its presence. The clipboard stays shared with the session.

Not verified:
- The real Explorer restart by the Restart Manager (`RmShutdown` without force and limited to registered processes, `RmRestart`), at install as at uninstall: forbidden on this machine. `--no-explorer-restart` covers the rest of the path.
- The UAC flows (`runas`): neither "End as administrator" nor "Scan as administrator" from the window; only the end of the non-elevated helpers and the message decoding are tested. Merging the rows found as administrator into the list: not tested.
- A long operation under the panel (percentage tracking, "Cancelled" when the user cancels in the Windows window), the panel following a moved window, a DPI other than 100 %, English.
- "Open file location" and "Open Task Manager" (launching windows outside the test).

## Uninstall with the DLL still loaded (2026-11-29)

Finding of the slimming run: if a process holds `wdiag_hook.dll`, the install folder and the DLL stayed on disk (a single deferred `rmdir`, about 3 s after the end of the uninstall).

Fix, without administrator rights: after the Explorer restart, the uninstall retries deleting the DLLs for 4 s at most. If one is still loaded, it registers a one-shot `HKCU\...\RunOnce` command (`conhost.exe --headless cmd.exe /c rmdir /s /q "<folder>"`, no window) for the next sign-in and says so in the final message; the usual deferred `rmdir` already removes everything else.

Measured (scenario `uninstall-dll-in-use`, DLL held by a test `powershell.exe` that loaded it with `LoadLibrary`):
- uninstall: 4.1 s, code 0, `Run`, `Uninstall`, `Classes` and `Software\wdiag` keys removed;
- `RunOnce\wdiag-cleanup` value present with the install folder; the DLL stays on disk while it is loaded, `wdiag.exe` is deleted;
- once the holder is stopped, the registered command, run as is, deletes the folder in under 10 s (`conhost --headless` works, including on the private test desktop);
- without a holder (scenario `install`), no `RunOnce` value is written.

Not verified: the real `RunOnce` trigger by Explorer at sign-in (the command is run by hand by the test).

## Taskbar, network, translations, updates (2026-11-29)

Code: [tray.rs](../../app/src/tray.rs), [net.rs](../../app/src/net.rs), [update.rs](../../app/src/update.rs), [lang.rs](../../app/src/lang.rs), [i18n.rs](../../app/src/i18n.rs), [settings.rs](../../app/src/settings.rs). Tests: scenarios `install-consent`, `offline`, `translation`, `tray`, `update`, `uninstall-dll-in-use` of [tools/e2e/run.ps1](../../tools/e2e/run.ps1), plus `cargo test -p wdiag` (13 tests).

Findings:
- **Icon**: `Shell_NotifyIcon` on a hidden top-level window (class `WdiagTray`): a message-only window does not receive the `TaskbarCreated` message. The message-only window `WdiagWatcher` stays the hook's, which keeps the DLL already loaded in Explorer compatible with the new watcher. The icons (16, 20, 24, 32, 48 px, PNG) are written as a `.res` resource by `app/build.rs` without an external tool; the variant with an orange dot is used when an update is available.
- **No taskbar on the private test desktop**: `Shell_NotifyIcon` therefore fails without a shell. The test creates a stand-in `Shell_TrayWnd` window that receives the `WM_COPYDATA` (`dwData` = 1): the payload starts with the signature `0x34753423` (offset 0) then the `NIM_*` code (offset 4: ADD 0, MODIFY 1, DELETE 2). Measured: 1 ADD at startup, a 2nd ADD after a `TaskbarCreated` posted to our window only, MODIFYs for the dot and the changes, 1 DELETE on "Quit".
- **Menu** (read with `GetMenuString` / `GetMenuState` on the `#32768` window): 11 entries, identifiers 900, 902, submenu, 903, separator, 950 to 952, separator, 953, 954; entry 901 appears only when a newer signed update is known; "Check" greyed out while the network is off; "Language" submenu: Auto, English, one entry per cached file.
- **Network off** (no `Network` value): install, replacement dialog, "Retry" then "End and retry" all pass; 0 requests received by the local server over 9 s, 0 TCP connections from the watcher, `winhttp.dll` absent from the modules of the watcher and of the window (delayed load: `/DELAYLOAD:winhttp.dll`), no check logged.
- **Network on**: requests measured on the server side: `GET /lang/fr.toml` (200 then, at the next check, 304 with `If-None-Match`), `GET .../releases/latest`, then only on click the two files of the release. Headers seen: `Connection`, `Host`, `User-Agent: wdiag/<version>` (plus `If-None-Match`); no cookie, no authorization.
- **Server that does not answer** (request kept open): the replacement window appears in 2.5 to 2.8 s, as without a network (the background thread waits for its 5 s timeout, the window reads only the cache).
- **Translations**: cache `lang\<code>.toml` (+ `.etag`) under the install folder; a test file mixing a too-long value, a control character, a missing `%N`, an unknown key and valid values keeps only the valid values; a syntactically invalid file is ignored as a whole (English); the fetched remote file is used by the next window.
- **Signature**: `minisign-verify` 0.3.0 (no dependency, no feature) adds 37,888 bytes to the exe; a real signature from minisign 0.12 (prehashed variant `ED`, BLAKE2b-512, signed trusted comment) is verified by a unit test and by the `update` scenario with throwaway keys (`minisign -G -W`); the production key stays embedded and is the default. Refused by the scenario: exe modified after signing, signature from another key, trusted comment with a version different from the tag, older release replayed, comment without a version, missing `.minisig` file. Accepted: a newer signed release, installed by `--update`, old watcher replaced. `--update` refuses an equal or lower version, or a missing install.
- **Checkboxes**: the consent checkbox (`TaskDialogIndirect`, verification text) is readable through UI Automation (`TogglePattern`), unchecked by default; checked, it writes `Network` = 1, otherwise 0.
- **Size**: `wdiag.exe` 420,864 bytes (before) → 531,456 bytes (after): `minisign-verify` +37,888, icons +12,683 (PNG), the rest (taskbar, menu, WinHTTP, TOML parser and validation, English table, settings, `TaskDialogIndirect`) about 60 KiB.
- **Idle watcher with the icon (30 s, nothing happens)**: 1.3 MiB private, 144 handles, 3 threads, 0.016 s cumulative CPU; after a full scenario then 30 s: 3.0 MiB private, 224 handles, 10 threads, 0.047 s CPU.

Not verified: the icon in the real taskbar, a real `TaskbarCreated` from Explorer, the real GitHub endpoints (HTTPS, redirects to `objects.githubusercontent.com`), a system proxy, the real click on "Install" with the confirmation dialog and the "updated" box, "About" and "Quit" with their boxes, DPI other than 100 %, Windows 10.
