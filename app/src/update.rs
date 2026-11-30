//! Signed updates: release lookup, strict version rules and minisign verification. A release
//! is accepted only if its signature verifies against the embedded key, the signed trusted
//! comment names `wdiag <version>`, that version equals the release tag and it is strictly
//! newer than the running one. The exe is installed by the `--update` path of the new exe.

use minisign_verify::{PublicKey, Signature};

use crate::install::{self, Opts};
use crate::net::{self, NetCfg, VERSION};
use crate::trace;

const EMBEDDED_KEY: &str = include_str!("../../wdiag-release.pub");
const MAX_EXE: usize = 16 << 20;
const MAX_SIG: usize = 4096;

#[derive(Debug, PartialEq)]
pub enum Refusal {
    Download,
    Signature,
    Version,
}

pub fn parse(v: &str) -> Option<(u64, u64, u64)> {
    let mut it = v.split('.');
    let mut part = || {
        let p = it.next()?;
        (!p.is_empty() && p.len() <= 9 && p.bytes().all(|b| b.is_ascii_digit())).then(|| p.parse::<u64>().ok()).flatten()
    };
    let out = (part()?, part()?, part()?);
    it.next().is_none().then_some(out)
}

pub fn newer(candidate: &str, than: &str) -> bool {
    matches!((parse(candidate), parse(than)), (Some(a), Some(b)) if a > b)
}

pub fn tag_version(tag: &str) -> Option<String> {
    let v = tag.strip_prefix('v')?;
    parse(v).map(|_| v.to_string())
}

pub fn latest_tag(json: &[u8]) -> Option<String> {
    let text = std::str::from_utf8(json).ok()?;
    let mut chars = text.chars();
    let (mut depth, mut key, mut value) = (0i32, None::<String>, false);
    while let Some(c) = chars.next() {
        match c {
            '{' | '[' => depth += 1,
            '}' | ']' => depth -= 1,
            ':' if depth == 1 => value = true,
            ',' if depth == 1 => (key, value) = (None, false),
            '"' => {
                let mut s = String::new();
                loop {
                    match chars.next()? {
                        '"' => break,
                        '\\' => s.push(chars.next()?),
                        c => s.push(c),
                    }
                }
                if depth == 1 {
                    if value {
                        if key.as_deref() == Some("tag_name") {
                            return Some(s);
                        }
                    } else {
                        key = Some(s);
                    }
                }
            }
            _ => {}
        }
    }
    None
}

pub fn trusted_version(comment: &str) -> Option<String> {
    let tokens: Vec<&str> = comment.split_whitespace().collect();
    let mut found = tokens.windows(2).filter(|w| w[0] == "wdiag").map(|w| w[1]);
    let v = found.next()?;
    (found.next().is_none() && parse(v).is_some()).then(|| v.to_string())
}

pub fn key(opts: &Opts) -> Option<PublicKey> {
    match &opts.update_pubkey {
        Some(p) => PublicKey::from_file(p).ok(),
        None => PublicKey::decode(EMBEDDED_KEY).ok(),
    }
}

pub fn check_signed(exe: &[u8], sig_text: &str, key: &PublicKey, tag_version: &str, running: &str) -> Result<(), Refusal> {
    let sig = Signature::decode(sig_text).map_err(|_| Refusal::Signature)?;
    key.verify(exe, &sig, false).map_err(|_| Refusal::Signature)?;
    let signed = trusted_version(sig.trusted_comment()).ok_or(Refusal::Version)?;
    if signed != tag_version || !newer(&signed, running) {
        return Err(Refusal::Version);
    }
    Ok(())
}

fn fetch_verified(cfg: &NetCfg, version: &str, key: &PublicKey) -> Result<Vec<u8>, Refusal> {
    let tag = format!("v{version}");
    let plain = cfg.endpoints.plain_http;
    let exe = net::get(&cfg.endpoints.asset_url(&tag, "wdiag.exe"), plain, None, MAX_EXE).filter(|r| r.status == 200).ok_or(Refusal::Download)?;
    let sig = net::get(&cfg.endpoints.asset_url(&tag, "wdiag.exe.minisig"), plain, None, MAX_SIG).filter(|r| r.status == 200).ok_or(Refusal::Download)?;
    let sig_text = String::from_utf8(sig.body).map_err(|_| Refusal::Signature)?;
    check_signed(&exe.body, &sig_text, key, version, VERSION)?;
    Ok(exe.body)
}

fn refuse(opts: &Opts, why: &Refusal) {
    let (tag, key) = match why {
        Refusal::Download => ("download", "upd.err.download"),
        Refusal::Signature => ("signature", "upd.err.signature"),
        Refusal::Version => ("version", "upd.err.version"),
    };
    trace::event(&format!("update-refused:{tag}"));
    install::report_failure(opts, &crate::i18n::t(key));
}

pub fn install_available(cfg: &NetCfg, opts: &Opts) {
    let Some(version) = net::available() else { return };
    let Some(pk) = key(opts) else {
        refuse(opts, &Refusal::Signature);
        return;
    };
    let exe = match fetch_verified(cfg, &version, &pk) {
        Ok(b) => b,
        Err(why) => return refuse(opts, &why),
    };
    trace::event("update-verified");
    if !install::ask_update(opts, &version) {
        return;
    }
    let dir = cfg.dir.join("update");
    let _ = std::fs::remove_dir_all(&dir);
    let target = dir.join(format!("wdiag-{version}.exe"));
    if std::fs::create_dir_all(&dir).is_err() || std::fs::write(&target, &exe).is_err() {
        return refuse(opts, &Refusal::Download);
    }
    let started = std::process::Command::new(&target).arg("--update").args(opts.child_args()).spawn();
    trace::event(if started.is_ok() { "update-started" } else { "update-spawn-failed" });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions() {
        assert!(newer("0.2.0", "0.1.9") && newer("1.0.0", "0.99.99") && newer("0.10.0", "0.9.0"));
        assert!(!newer("0.1.0", "0.1.0") && !newer("0.0.9", "0.1.0") && !newer("x", "0.1.0"));
        assert_eq!(tag_version("v1.2.3").as_deref(), Some("1.2.3"));
        assert!(tag_version("1.2.3").is_none() && tag_version("v1.2").is_none() && tag_version("v1.2.3-rc1").is_none());
    }

    #[test]
    fn tag_from_json() {
        let j = br#"{"url":"x","author":{"tag_name":"vNO"},"tag_name":"v0.2.0","body":"\"tag_name\":\"v9.9.9\""}"#;
        assert_eq!(latest_tag(j).as_deref(), Some("v0.2.0"));
        assert!(latest_tag(br#"{"a":1}"#).is_none());
    }

    #[test]
    fn trusted_comment() {
        assert_eq!(trusted_version("wdiag 0.2.0").as_deref(), Some("0.2.0"));
        assert_eq!(trusted_version("timestamp:1\tfile:wdiag.exe\twdiag 0.2.0").as_deref(), Some("0.2.0"));
        assert!(trusted_version("wdiag 0.2.0 wdiag 0.3.0").is_none() && trusted_version("wdiag latest").is_none() && trusted_version("none").is_none());
    }

    #[test]
    fn embedded_key_decodes() {
        assert!(PublicKey::decode(EMBEDDED_KEY).is_ok());
    }

    const TEST_KEY: &str = "RWRSjOkPRM7s9owgqWWbbrdmtJSvLLxUMrTmR9e7ia+e05S8vLfPOOeq";
    const TEST_SIG: &str = "untrusted comment: signature from minisign secret key
RURSjOkPRM7s9ooTTCJabex3f8mZ1wvD4+r4mNUjI1LzEuD/lXuv9Gxqh6MdD+9E6aQ4eZ+nSJ8Gq3BlHcqWG2r7JLTgkc8xuwY=
trusted comment: wdiag 0.2.0
ZrdV+29zSIiUX77MgpE7odUAYDGUdoIRYjeb5tEMbOcj2W3tbhqiBStvqVvEFLtixBp6d5UGcFGHG3fEGCQUAQ==
";

    #[test]
    fn signed_release_rules() {
        let key = PublicKey::from_base64(TEST_KEY).unwrap();
        let exe = b"hello wdiag";
        assert_eq!(check_signed(exe, TEST_SIG, &key, "0.2.0", "0.1.0"), Ok(()));
        assert_eq!(check_signed(exe, TEST_SIG, &key, "0.2.0", "0.2.0"), Err(Refusal::Version));
        assert_eq!(check_signed(exe, TEST_SIG, &key, "0.2.0", "0.3.0"), Err(Refusal::Version));
        assert_eq!(check_signed(exe, TEST_SIG, &key, "0.3.0", "0.1.0"), Err(Refusal::Version));
        assert_eq!(check_signed(b"hello wdiaG", TEST_SIG, &key, "0.2.0", "0.1.0"), Err(Refusal::Signature));
        let forged = TEST_SIG.replace("wdiag 0.2.0", "wdiag 0.9.0");
        assert_eq!(check_signed(exe, &forged, &key, "0.9.0", "0.1.0"), Err(Refusal::Signature));
        let other = PublicKey::decode(EMBEDDED_KEY).unwrap();
        assert_eq!(check_signed(exe, TEST_SIG, &other, "0.2.0", "0.1.0"), Err(Refusal::Signature));
    }
}
