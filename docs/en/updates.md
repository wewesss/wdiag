[Back to README](../../README.md) · [Français](../fr/updates.md)

# Updates & languages

## Languages

English is compiled in. Another language is a validated `lang/<code>.toml` file kept in `%LOCALAPPDATA%\Programs\wdiag\lang\`, chosen from your Windows display language (exact code like `pt-BR`, then `pt`) or from the tray menu. It is only read from that local cache, so no window ever waits for the network; the cache is refreshed in the background when the network setting is on. Each value is checked (known key, same `%1` placeholders, at most 512 characters, no control characters, file at most 64 KB) and any value that fails falls back to English for that key alone. A translation never triggers an update. How to add one: [lang/README.md](../../lang/README.md).

Without the network setting there is nothing to download from: you stay in English unless you copy a `lang/<code>.toml` into that folder yourself.

## Updates

Never automatic, never silent. With the network setting on, the daily check compares the release tag (`vX.Y.Z`) with the running version. If it is newer, the tray icon gets a badge and the menu shows "Update X.Y.Z available - Install". Only a click downloads `wdiag.exe` and `wdiag.exe.minisig`, and wdiag installs the exe only if all of this holds:

- the [minisign](https://jedisct1.github.io/minisign/) signature verifies against the public key compiled into wdiag (`wdiag-release.pub`, key `RWSuY+FhqylHUMWwwaoQDyN/CbdQheNjPJl/hTe9IRb3RKh2gl4rSXK7`), including the signature of the trusted comment;
- that signed trusted comment contains `wdiag X.Y.Z`, equal to the release tag;
- X.Y.Z is strictly greater than the running version.

The downloaded exe is then started with `--update`, which reuses the installer's update path (old watcher closed, files replaced, Explorer restarted only if the hook DLL changed) and itself refuses to install a version lower than or equal to the installed one (the `DisplayVersion` of the Apps entry). A replayed older signed release fails both checks.

## Release procedure

Maintainer: build, then sign and upload both files to the GitHub release `vX.Y.Z`:

```text
cargo build --release
minisign -Sm target\release\wdiag.exe -s wdiag-release.key -t "wdiag X.Y.Z"
```

then attach `target\release\wdiag.exe` and `target\release\wdiag.exe.minisig`. The secret key `wdiag-release.key` is password-protected and git-ignored.
