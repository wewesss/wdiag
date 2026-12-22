[Back to README](../../README.md) · [Français](../fr/usage.md)

# Usage

## Install

Download `wdiag.exe` and double-click it. One native confirmation appears (no administrator rights needed) with one checkbox, **unchecked by default**: "Connect to GitHub for updates and translations" (see [Network](./network.md)). On OK, wdiag installs itself for the current user:

- copies itself to `%LOCALAPPDATA%\Programs\wdiag\wdiag.exe` and writes the Explorer hook DLL (embedded in the exe) next to it;
- registers the hook (an `ICopyHook` handler) under `HKCU\Software\Classes`, a `Run` value so the watcher starts at sign-in, and an Apps entry (Settings > Apps) under `HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\wdiag`;
- removes the previous layout (`%LOCALAPPDATA%\wdiag`) when it exists;
- restarts Explorer through the Restart Manager (open folder windows reopen, ongoing copies are interrupted) so the hook loads, then starts the watcher. If Explorer cannot restart cleanly, wdiag says so and never kills it: restart it or sign out.

Double-clicking `wdiag.exe` again does nothing harmful: same version, it makes sure the watcher runs and says "wdiag is active"; another version, it updates (the old watcher is closed gracefully, Explorer restarts only if the hook DLL had to change).

## Uninstall

Settings > Apps > wdiag > Uninstall (or `wdiag.exe --uninstall`, or "Uninstall..." in the tray menu). It stops the watcher, removes the `Run` value, the Apps entry, the hook keys and the settings (`HKCU\Software\wdiag`), restarts Explorer to unload the DLL, retries deleting the hook DLL for a few seconds, then deletes the install folder once the process has exited.

A process that still has the hook DLL loaded blocks its deletion. wdiag then says so and registers a one-shot `HKCU\...\RunOnce` command (`conhost.exe --headless cmd.exe /c rmdir /s /q "<install folder>"`) that removes the folder at your next sign-in. No administrator rights are involved.

## What you see

When a move, copy, rename or delete hits "Folder In Use" on a folder held by another process, wdiag hides the Windows dialog and shows its own window:

- the holders (process, command line, parent, reason: open directory, open file, loaded module). Right-click a row, press Shift+F10 or the Apps key: copy PID, copy command line, copy path, open the file location, open Task Manager (it opens only; Windows cannot preselect a PID).
- "End and retry" ends the checked processes and retries. The Windows dialog comes back for its own progress, and wdiag turns into a small panel docked under it ("<exe> (PID n) ended", "Operation in progress", then "Done" for 2 s). If the item is blocked again the full window returns with a fresh list. "Close" is always there.
- "Try again", "Cancel" and "Show Windows dialog" act on the original dialog.
- Processes wdiag cannot inspect or end without administrator rights are marked. "Scan as administrator" and "End as administrator" start a helper through the standard UAC prompt, only when you click them; nothing stays elevated.

## Tray icon

The watcher shows a small icon in the notification area (re-added by itself when Explorer restarts). Right-click or click it:

- header "wdiag <version> - active";
- "Update X.Y.Z available - Install" (only when a signed update was found; the icon then carries a badge);
- "Check for updates" (needs the network setting on);
- "Language": Auto, English, and every language already in the local cache;
- "Connect to GitHub" (check item): the network setting;
- "GitHub - project page", "Report a problem" (opens a new issue), "About";
- "Uninstall..." (the normal uninstall, with its confirmation) and "Quit" (stops the watcher until your next sign-in, and says so).

Nothing polls: the menu and the checks are event-driven.

## Flags

```text
wdiag.exe                         install, update or confirm it is active (watcher when run from the install folder)
wdiag.exe --uninstall [--quiet]
wdiag.exe --hook-status           installed: <dll path> (exit 0) or not installed (exit 1)
wdiag.exe --watch                 run the watcher without installing
```

- `--quiet`: no dialog (answers are printed to the console instead). Used by `QuietUninstallString`.
- `--update`: install this exe over the installed one if (and only if) its version is strictly greater than the installed one. Started by the tray "Install" after the signature check.
- `--only-name-prefix <p>`: the watcher ignores every dialog tile whose item name does not start with `<p>`.
- Test and diagnostic flags, not for normal use: `--no-explorer-restart` (skip the Restart Manager step), `--install-root <dir>` (install folder; also gives the watcher its own single-instance name), `--reg-root <HKCU subkey>` (registry subtree used instead of the real `Run`, `Uninstall` and `Classes` keys), `--test-hint-dir <dir>` (extra folder searched for the item, still verified by name and creation date), `--update-base-url <url>` and `--lang-base-url <url>` (replace the GitHub hosts so the tests talk to a local server; plain `http` is accepted only with these), `--update-pubkey <file>` (verify updates against another minisign public key; the embedded key is the default), `--test-log <file>` (append tray and updater events to a file).
- Internal roles: `--ui ...` (window, started by the watcher), `--elevated-kill <pid>:<creation FILETIME>...`, `--elevated-scan <path> --reply <hwnd hex>` and `--elevated-find <hex query> --reply <hwnd hex>` (helpers started by the window through UAC). The kill helper re-checks PID and creation time and refuses `explorer`, `System`, `smss`, `csrss`, `wininit`, `winlogon`, `services`, `lsass`, `svchost` and PID 0 and 4. The scan helper sends its result to the window with `WM_COPYDATA` (versioned text, 2 MiB at most) and exits.

## Limits

- The hook covers folders only (`Directory`). A single file is found among the files that processes hold open, then checked against the size, date and source folder shown by Windows. When the holder cannot be inspected, wdiag opens without the path and "Scan as administrator" finds it.
- Processes running as administrator (or protected) cannot be inspected without administrator rights. A holder among them stays hidden until you click "Scan as administrator"; protected system processes stay hidden even then.
- Explorer reads the copy hook list once per process, so the first install restarts it. Without the hook, wdiag keeps working through the name and date resolution.
- The panel says "Done" when the Windows tile is gone and the source folder no longer exists, and "Cancelled" when the tile is gone and the source is still there. A copy leaves its source in place, so a copy is reported "Done" as soon as the tile is gone.
