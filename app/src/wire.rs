//! Wire format of the elevated scan: the helper sends its result back to the UI window as
//! one `WM_COPYDATA` made of NUL-separated fields.

use crate::scan::{Holder, ScanResult};

pub const TAG: usize = 0x5344_4C57;
pub const MAX_BYTES: usize = 2 << 20;
const MAX_HOLDERS: usize = 2048;
const VERSION: u32 = 1;
const KIND_BITS: u8 = 7;

pub struct Message {
    pub helper_pid: u32,
    pub result: ScanResult,
}

fn record(h: &Holder) -> String {
    let (parent_exe, parent_pid) = h.parent.as_ref().map_or(("", 0), |(e, p)| (e.as_str(), *p));
    [
        h.pid.to_string(),
        h.created.unwrap_or(0).to_string(),
        (h.protected as u8).to_string(),
        (h.can_terminate as u8).to_string(),
        h.kinds.to_string(),
        h.exe.clone(),
        h.image.clone().unwrap_or_default(),
        h.cmd.clone().unwrap_or_default(),
        parent_exe.to_string(),
        parent_pid.to_string(),
    ]
    .map(|f| f.replace('\0', " "))
    .join("\0")
}

pub fn encode(helper_pid: u32, r: &ScanResult) -> Vec<u8> {
    let mut body = String::new();
    let mut count = 0;
    for h in r.holders.iter().take(MAX_HOLDERS) {
        let rec = record(h);
        if body.len() + rec.len() + 1 > MAX_BYTES - 128 {
            break;
        }
        body.push('\0');
        body.push_str(&rec);
        count += 1;
    }
    format!("WDIAG-SCAN\0{VERSION}\0{helper_pid}\0{}\0{count}{body}", r.not_inspectable).into_bytes()
}

fn opt(s: &str) -> Option<String> {
    (!s.is_empty()).then(|| s.to_string())
}

fn holder<'a>(f: &mut impl Iterator<Item = &'a str>) -> Option<Holder> {
    let pid = f.next()?.parse().ok()?;
    let created: u64 = f.next()?.parse().ok()?;
    let protected = f.next()? == "1";
    let can_terminate = f.next()? == "1";
    let kinds: u8 = f.next()?.parse().ok().filter(|m| *m <= KIND_BITS)?;
    let exe = f.next()?.to_string();
    let image = opt(f.next()?);
    let cmd = opt(f.next()?);
    let parent_exe = f.next()?;
    let parent_pid: u32 = f.next()?.parse().ok()?;
    Some(Holder {
        pid,
        exe,
        image,
        cmd,
        created: (created != 0).then_some(created),
        parent: (parent_pid != 0).then(|| (parent_exe.to_string(), parent_pid)),
        kinds,
        protected,
        can_terminate,
        elevated: true,
    })
}

pub fn decode(b: &[u8]) -> Option<Message> {
    if b.len() > MAX_BYTES {
        return None;
    }
    let mut f = std::str::from_utf8(b).ok()?.split('\0');
    if f.next()? != "WDIAG-SCAN" || f.next()?.parse::<u32>().ok()? != VERSION {
        return None;
    }
    let helper_pid = f.next()?.parse().ok()?;
    let not_inspectable = f.next()?.parse().ok()?;
    let count: usize = f.next()?.parse().ok().filter(|c| *c <= MAX_HOLDERS)?;
    let holders = (0..count).map(|_| holder(&mut f)).collect::<Option<Vec<_>>>()?;
    f.next().is_none().then_some(Message { helper_pid, result: ScanResult { holders, not_inspectable } })
}
