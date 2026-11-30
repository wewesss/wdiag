[Back to README](../../README.md) · [Français](../fr/network.md)

# Network & privacy

**Off by default.** With the setting off, wdiag opens no connection, ever: no request, no DNS lookup; the Windows HTTP component is not even loaded into the process. The replacement window, the scan, the actions and the English UI never depend on the network, and nothing else in wdiag uses it.

The setting lives in `HKCU\Software\wdiag` (value `Network`, 0 or 1). The install dialog sets it from its checkbox; the tray item "Connect to GitHub" toggles it later. To turn it off, untick that item (or delete the value).

With the setting on, a background thread, started a few seconds after the watcher is idle and then at most once every 24 hours (the time of the last attempt is stored in `LastCheck`), makes these requests, with 5 s timeouts, through WinHTTP (a Windows component) and the system proxy settings. A failure is silent:

| When | Request | Why |
|---|---|---|
| each check | `GET https://api.github.com/repos/wewesss/wdiag/releases/latest` | is there a newer release (only the tag name is read) |
| each check, for the language in use and each cached language | `GET https://raw.githubusercontent.com/wewesss/wdiag/main/lang/<code>.toml` with `If-None-Match` | refresh the translation cache |
| only when you click "Install" on an update | `GET https://github.com/wewesss/wdiag/releases/download/vX.Y.Z/wdiag.exe` and `wdiag.exe.minisig` | the update itself |

The only identifying header is `User-Agent: wdiag/<version>` (the measured request headers are `Host`, `User-Agent`, `Connection` and, when revalidating a translation, `If-None-Match`). No account, no cookie, no token, no telemetry, nothing about your machine or your files. GitHub sees your IP address like any web server does.
