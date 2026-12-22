<p align="center"><img src=".github/assets/logo.png" alt="" width="56" height="56"></p>

<h1 align="center">wdiag</h1>

<p align="center">
  <a href="https://github.com/wewesss/wdiag/releases"><img src="https://img.shields.io/github/v/release/wewesss/wdiag" alt="Latest release"></a>
  <a href="https://github.com/wewesss/wdiag/releases"><img src="https://img.shields.io/github/downloads/wewesss/wdiag/total" alt="Downloads"></a>
  <a href="./LICENSE"><img src="https://img.shields.io/badge/license-MIT-blue" alt="License: MIT"></a>
  <img src="https://img.shields.io/badge/platform-Windows%2010%2F11-0078D4" alt="Platform: Windows 10/11">
  <img src="https://img.shields.io/badge/written%20in-Rust-orange" alt="Written in Rust">
  <img src="https://img.shields.io/badge/no-admin%20rights-brightgreen" alt="No admin rights">
</p>

<p align="center">
  <a href="https://www.youtube.com/@wewesss14"><picture><source media="(prefers-color-scheme: dark)" srcset=".github/assets/social/youtube-dark.svg"><source media="(prefers-color-scheme: light)" srcset=".github/assets/social/youtube-light.svg"><img alt="youtube" src=".github/assets/social/youtube-dark.svg"></picture></a>
  <a href="https://www.twitch.tv/wewesss14"><picture><source media="(prefers-color-scheme: dark)" srcset=".github/assets/social/twitch-dark.svg"><source media="(prefers-color-scheme: light)" srcset=".github/assets/social/twitch-light.svg"><img alt="twitch" src=".github/assets/social/twitch-dark.svg"></picture></a>
  <a href="https://discord.com/invite/B6Z5VbA5wd"><picture><source media="(prefers-color-scheme: dark)" srcset=".github/assets/social/discord-dark.svg"><source media="(prefers-color-scheme: light)" srcset=".github/assets/social/discord-light.svg"><img alt="discord" src=".github/assets/social/discord-dark.svg"></picture></a>
  <a href="https://miralabs.tech"><picture><source media="(prefers-color-scheme: dark)" srcset=".github/assets/social/website-dark.svg"><source media="(prefers-color-scheme: light)" srcset=".github/assets/social/website-light.svg"><img alt="website" src=".github/assets/social/website-dark.svg"></picture></a>
  <a href="https://github.com/sponsors/wewesss"><picture><source media="(prefers-color-scheme: dark)" srcset=".github/assets/social/github_sponsors-dark.svg"><source media="(prefers-color-scheme: light)" srcset=".github/assets/social/github_sponsors-light.svg"><img alt="github_sponsors" src=".github/assets/social/github_sponsors-dark.svg"></picture></a>
  <a href="https://opencollective.com/miralabs-tech"><picture><source media="(prefers-color-scheme: dark)" srcset=".github/assets/social/open_collective-dark.svg"><source media="(prefers-color-scheme: light)" srcset=".github/assets/social/open_collective-light.svg"><img alt="open_collective" src=".github/assets/social/open_collective-dark.svg"></picture></a>
</p>

> "Replaces Windows' 'Folder In Use' dialog with one that names the process holding your file."

**Built out of frustration. Designed to be forgotten.**

📖 English · [Français](./README.fr.md)

[Usage](./docs/en/usage.md) · [Network & privacy](./docs/en/network.md) · [Updates & languages](./docs/en/updates.md) · [Development](./docs/en/development.md)

---

<table>
  <tr>
    <td align="center"><img src="docs/assets/before.gif" alt="Before" width="100%"><br><sub>Before: a program has it open. Which one? Retry and guess.</sub></td>
    <td align="center"><img src="docs/assets/after.gif" alt="After" width="100%"><br><sub>After: wdiag names it and ends it in one click.</sub></td>
  </tr>
</table>

## 🧠 What is wdiag?

The Windows feature Microsoft forgot to finish in 1998. You move a folder, Windows says *"a program has it open"*, and never says which one. wdiag answers that question, then gets out of the way.

Native Win32, written in Rust: one exe of about 0.5 MB, no runtime, no telemetry, network off by default.

> Because identifying a locked file shouldn't require a fucking investigation.

---

## 🚀 Quickstart

1. Download `wdiag.exe` from the [latest release](https://github.com/wewesss/wdiag/releases/latest).
2. Double-click it and press **OK**. No administrator rights; the GitHub checkbox stays **unchecked** unless you tick it.
3. Forget it. Next time a folder is "in use", wdiag shows who holds it.

→ Full details: [`docs/en/usage.md`](./docs/en/usage.md)

---

## ✨ Features

- **Names the holder**: process, command line, parent, and why (open directory, open file, loaded module).
- **End and retry** in one click; the Windows dialog then reports its own progress under a small docked panel.
- **Right-click a row**: copy PID, command line or path, open the file location, open Task Manager.
- **Elevated processes**: "Scan as administrator" and "End as administrator" go through UAC only when you click them; nothing stays elevated.
- **Tray icon**: language, GitHub connection, signed updates, uninstall, quit.
- **Signed updates, never automatic**: minisign signature checked against a key compiled into the exe, with anti-rollback. → [`docs/en/updates.md`](./docs/en/updates.md)

---

## 🔒 Network & privacy

| Setting | What happens |
|---|---|
| **Off** (default) | No connection, ever. WinHTTP is not even loaded. |
| On | At most once every 24 h: latest release tag and translation files from GitHub. `User-Agent: wdiag/<version>`, nothing else about you. |

→ Every request, listed: [`docs/en/network.md`](./docs/en/network.md)

---

## 📊 What it costs

| | Measured |
|---|---|
| File | 531 456 bytes (hook DLL, icons and signature check included) |
| Idle watcher | ~1.3 MiB private memory, 144 handles, 3 threads, 0.02 s CPU |
| Explorer hook | 4 KB DLL, `no_std`, never blocks more than 50 ms |
| Rights | nothing under `HKLM`, no admin to install, update or remove |

---

## 🗑️ Uninstall

Settings > Apps > wdiag > Uninstall, or `wdiag.exe --uninstall`, or **Uninstall...** in the tray menu.

---

## ⚠️ Known limits

- The Explorer hook covers **folders** only; a single file is found among the files that processes hold open, then checked against the size, date and source folder shown by Windows. If its holder cannot be inspected without administrator rights and no Explorer window shows its folder, the Windows dialog stays.
- Processes running as administrator are hidden until you click **Scan as administrator**.

→ All of them: [`docs/en/usage.md#limits`](./docs/en/usage.md#limits)

---

## 🛠️ Build & tests

```sh
cargo build --release      # target\release\wdiag.exe, hook DLL embedded
cargo test -p wdiag        # unit tests
powershell -NoProfile -ExecutionPolicy Bypass -File tools\e2e\run.ps1   # 17 end-to-end scenarios
```

→ [`docs/en/development.md`](./docs/en/development.md) · [`docs/en/feasibility.md`](./docs/en/feasibility.md)

---

## ❤️ Support

wdiag is free and open source. If it saved you an investigation, you can support it on [GitHub Sponsors](https://github.com/sponsors/wewesss) or [Open Collective](https://opencollective.com/miralabs-tech). A star or an [issue](https://github.com/wewesss/wdiag/issues) helps too.

---

## 📜 License

[MIT](./LICENSE).
