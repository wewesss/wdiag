//! Translation files: a flat TOML subset (`key = "text"`, `#` comments, basic strings) parsed
//! by hand, then validated against the English table before any value is used.

use std::collections::HashMap;
use std::path::Path;

use crate::i18n;

pub const MAX_FILE: usize = 64 * 1024;
pub const MAX_VALUE: usize = 512;

fn bare_key(k: &str) -> bool {
    !k.is_empty() && k.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
}

fn hex(chars: &mut std::str::Chars, n: usize) -> Option<char> {
    let mut v = 0u32;
    for _ in 0..n {
        v = v * 16 + chars.next()?.to_digit(16)?;
    }
    char::from_u32(v)
}

fn string(rest: &str) -> Option<String> {
    let mut chars = rest.strip_prefix('"')?.chars();
    let mut out = String::new();
    loop {
        match chars.next()? {
            '"' => break,
            '\\' => out.push(match chars.next()? {
                'n' => '\n',
                't' => '\t',
                'r' => '\r',
                'b' => '\u{8}',
                'f' => '\u{c}',
                '"' => '"',
                '\\' => '\\',
                'u' => hex(&mut chars, 4)?,
                'U' => hex(&mut chars, 8)?,
                _ => return None,
            }),
            c => out.push(c),
        }
    }
    let tail = chars.as_str().trim();
    (tail.is_empty() || tail.starts_with('#')).then_some(out)
}

pub fn parse(text: &str) -> Option<Vec<(String, String)>> {
    let mut out: Vec<(String, String)> = Vec::new();
    for line in text.trim_start_matches('\u{feff}').lines() {
        let l = line.trim();
        if l.is_empty() || l.starts_with('#') {
            continue;
        }
        let (k, v) = l.split_once('=')?;
        let k = k.trim();
        if !bare_key(k) || out.iter().any(|(e, _)| e == k) {
            return None;
        }
        out.push((k.to_string(), string(v.trim_start())?));
    }
    Some(out)
}

fn placeholders(s: &str) -> Vec<u8> {
    let b = s.as_bytes();
    let mut found: Vec<u8> = (0..b.len().saturating_sub(1)).filter(|&i| b[i] == b'%' && (b'1'..=b'9').contains(&b[i + 1])).map(|i| b[i + 1]).collect();
    found.sort_unstable();
    found
}

fn acceptable(key: &str, value: &str) -> bool {
    let Some(english) = i18n::english(key) else { return false };
    value.chars().count() <= MAX_VALUE
        && !value.chars().any(|c| c.is_control() && c != '\n')
        && placeholders(value) == placeholders(english)
}

pub fn from_bytes(bytes: &[u8]) -> Option<HashMap<String, String>> {
    if bytes.len() > MAX_FILE {
        return None;
    }
    let entries = parse(std::str::from_utf8(bytes).ok()?)?;
    Some(entries.into_iter().filter(|(k, v)| acceptable(k, v)).collect())
}

pub fn load(path: &Path) -> Option<HashMap<String, String>> {
    from_bytes(&std::fs::read(path).ok().filter(|b| b.len() <= MAX_FILE)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_flat_toml() {
        let t = "# c\n\nbtn.close = \"Fermer\" # x\nbtn.cancel=\"A\\u00e9\\n\\\"q\\\"\"\n";
        let p = parse(t).unwrap();
        assert_eq!(p[0], ("btn.close".into(), "Fermer".into()));
        assert_eq!(p[1].1, "Aé\n\"q\"");
    }

    #[test]
    fn rejects_syntax_errors() {
        assert!(parse("[table]\n").is_none());
        assert!(parse("a = 1\n").is_none());
        assert!(parse("a = \"x\\q\"\n").is_none());
        assert!(parse("a = \"x\"\na = \"y\"\n").is_none());
        assert!(parse("a = \"x\" junk\n").is_none());
    }

    #[test]
    fn drops_invalid_entries_one_by_one() {
        let ok = i18n::english("scan.none").unwrap();
        assert_eq!(placeholders(ok), b"1");
        let f = "scan.none = \"%1 x\"\nscan.many = \"%1 only\"\nnope = \"x\"\nbtn.close = \"a\\tb\"\nbtn.retry = \"fine\"\n";
        let m = from_bytes(f.as_bytes()).unwrap();
        assert_eq!(m.len(), 2);
        assert!(m.contains_key("scan.none") && m.contains_key("btn.retry"));
    }

    #[test]
    fn size_and_length_limits() {
        assert!(from_bytes(&vec![b'#'; MAX_FILE + 1]).is_none());
        let long = format!("btn.close = \"{}\"\n", "x".repeat(MAX_VALUE + 1));
        assert!(from_bytes(long.as_bytes()).unwrap().is_empty());
    }
}
