//! Per-user settings under `HKCU\Software\wdiag` (or under the test registry root):
//! network consent, forced language and the state of the daily GitHub check.

use windows_registry::CURRENT_USER;

#[derive(Clone)]
pub struct Settings {
    key: String,
}

impl Settings {
    pub fn new(reg_root: Option<&str>) -> Settings {
        Settings { key: reg_root.map_or_else(|| r"Software\wdiag".to_string(), |r| format!(r"{r}\wdiag")) }
    }

    fn read(&self) -> Option<windows_registry::Key> {
        CURRENT_USER.open(&self.key).ok()
    }

    fn write(&self) -> Option<windows_registry::Key> {
        CURRENT_USER.create(&self.key).ok()
    }

    pub fn network(&self) -> bool {
        self.read().and_then(|k| k.get_u32("Network").ok()) == Some(1)
    }

    pub fn set_network(&self, on: bool) {
        if let Some(k) = self.write() {
            let _ = k.set_u32("Network", on as u32);
        }
    }

    pub fn language(&self) -> Option<String> {
        self.read().and_then(|k| k.get_string("Language").ok()).filter(|l| !l.is_empty())
    }

    pub fn set_language(&self, code: Option<&str>) {
        if let Some(k) = self.write() {
            let _ = k.set_string("Language", code.unwrap_or(""));
        }
    }

    pub fn last_check(&self) -> u64 {
        self.read().and_then(|k| k.get_u64("LastCheck").ok()).unwrap_or(0)
    }

    pub fn set_last_check(&self, unix_secs: u64) {
        if let Some(k) = self.write() {
            let _ = k.set_u64("LastCheck", unix_secs);
        }
    }

    pub fn latest(&self) -> Option<String> {
        self.read().and_then(|k| k.get_string("LatestVersion").ok()).filter(|v| !v.is_empty())
    }

    pub fn set_latest(&self, version: Option<&str>) {
        if let Some(k) = self.write() {
            let _ = k.set_string("LatestVersion", version.unwrap_or(""));
        }
    }

    pub fn remove(&self) {
        let _ = CURRENT_USER.remove_tree(&self.key);
    }
}
