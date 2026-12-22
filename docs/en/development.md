[Back to README](../../README.md) · [Français](../fr/development.md)

# Development

## Build

`cargo build --release` at the repository root produces `target\release\wdiag.exe`. A build script compiles the hook crate (`hook`) into its own target folder and embeds the DLL with `include_bytes!`, embeds the icons (`app\wdiag.ico`, and `wdiag-update.ico` for the badge; regenerate both with `tools\make-icons.ps1`) and delay-loads `winhttp.dll`. `cargo test -p wdiag` runs the unit tests (translation parser and validation, versions, signature rules with a real minisign signature, process termination revalidation).

## Test

`powershell.exe -NoProfile -ExecutionPolicy Bypass -File tools\e2e\run.ps1` builds, then runs 17 scenarios: the 10 original ones (positive, crash recovery, negative, retry blocked then cancel, status panel, context menu, elevated kill, elevated scan, install/update/uninstall, exact path through the hook) and `install-consent` (checkbox unchecked by default and honoured), `single-file` (a locked file, not a folder: exact path found through the open handle, holder ended, file moved), `offline` (network setting off: install, replace dialog, retry and terminate pass with zero connections and no WinHTTP loaded), `translation` (cache used, invalid entries dropped per key, placeholder mismatch rejected, remote refresh with ETag, a hanging server never delays the window), `tray` (icon registered, menu, re-registration after a simulated `TaskbarCreated`, language and network items), `update` (signed update installs; bad signature, other key, wrong trusted comment, replayed older release refused; `--update` anti-rollback) and `uninstall-dll-in-use` (RunOnce cleanup). The network scenarios talk to a local HTTP server on `127.0.0.1`, never to GitHub; `update` needs `minisign` on the PATH (it signs with throwaway keys) and builds a second exe with version 0.99.0 under the `-Root` scratch folder. It uses only `wdiag-test-` fixtures under the `-Root` scratch folder, a test install folder and a test registry subtree, saves and restores the real hook keys and the clipboard text, and asserts that the real `Run`, `Uninstall`, `Classes` and `Softwarewdiag` keys and `%LOCALAPPDATA%` are unchanged at the end.

By default the scenarios run on a private desktop, so no window appears on your screen and a watcher you run yourself never sees the test dialogs. `-Only a,b` runs a subset, `-SkipBuild` skips the build.
