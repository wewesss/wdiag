# Translating wdiag

wdiag ships in English only. Another language is a plain text file in this folder, `lang/<code>.toml`, that wdiag downloads (when the user allows it) and caches. No account, no tool, no code change is needed to add one.

## Add or fix a language

1. Pick the code: a BCP-47 tag as Windows writes it (`fr`, `de`, `es`, `pt-BR`, `zh-Hans`...). Letters, digits and `-` only. wdiag tries the exact code of the user's Windows display language first (`pt-BR`), then its base (`pt`).
2. Copy `lang/fr.toml` to `lang/<code>.toml`. It lists every key.
3. Translate the text on the right of each `=`. Never change a key.
4. Open a pull request. A maintainer checks the file with `cargo test -p wdiag` (the French file is checked the same way).

The English table in `app/src/i18n.rs` (`EN`) is the source of truth for the keys. When a new wdiag version adds a key, a language file without it simply shows that one text in English until someone translates it.

## File format

A flat subset of TOML, parsed by a small hand-written parser:

```toml
# a comment
btn.close = "Close"
term.confirm = "End %1 process(es)%2?%3\n\nUnsaved data will be lost.%4"
```

- One `key = "text"` per line, `#` starts a comment (also after a value).
- Keys are letters, digits, `.`, `_` and `-`. A key must not appear twice.
- Text is a basic string between double quotes. Escapes: `\n` `\t` `\r` `\b` `\f` `\"` `\\` `\uXXXX` `\UXXXXXXXX`.
- No tables (`[section]`), no other value types, no multi-line strings.
- Save as UTF-8.

## Placeholders

`%1`, `%2`... are filled in by wdiag (a count, a name, a version). Keep each one, the same number of times, as in the English text. Word order may change: `"%2 of %1"` is fine. A value whose placeholders differ from the English text is rejected and the English text is used for that key.

## What wdiag checks before using a file

- The file is at most 64 KB and valid UTF-8; if it does not parse, the whole file is ignored.
- A key that wdiag does not know is dropped.
- A value is at most 512 characters, with no control character except `\n`.
- Its `%N` placeholders match the English text exactly.

A rejected value never breaks the file: only that key falls back to English.

## How users get it

Nothing is downloaded unless the user ticked "Connect to GitHub for updates and translations" (or turned on "Connect to GitHub" in the tray menu). Then, at most once a day, in the background, wdiag fetches `https://raw.githubusercontent.com/wewesss/wdiag/main/lang/<code>.toml` for the languages in use or already cached (with `If-None-Match`, so an unchanged file costs one tiny request) and stores it under `%LOCALAPPDATA%\Programs\wdiag\lang\`. The replacement window only reads that local cache: it never waits for the network, and a fresh translation shows from the next window on. The tray menu "Language" lets the user pick any cached language, English, or Auto.
