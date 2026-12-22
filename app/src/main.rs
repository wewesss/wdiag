//! Entry point and command-line dispatch.
//!
//! Flow of one blocked operation: the watcher (`--watch`, started at logon) notices an
//! Explorer progress window, reads its tiles through UI Automation, verifies the exact path
//! (copy-hook record or name + creation date), spawns `--ui` which scans for the processes
//! holding the item, shows the window and runs the user's actions. The other flags are the
//! installer, the elevated helpers and diagnostics.

#![windows_subsystem = "windows"]

mod console;
mod copyhook;
mod elevated;
mod i18n;
mod install;
mod lang;
mod net;
#[allow(dead_code)]
#[path = "../../hook/src/proto.rs"]
mod proto;
mod resolve;
mod restart;
mod scan;
mod settings;
mod trace;
mod tray;
mod ui;
mod uia;
mod update;
mod watcher;
mod wire;

pub struct Args(Vec<String>);

impl Args {
    pub fn get(&self, k: &str) -> Option<String> {
        self.0.iter().position(|a| a == k).and_then(|i| self.0.get(i + 1)).cloned()
    }

    pub fn has(&self, k: &str) -> bool {
        self.0.iter().any(|a| a == k)
    }

    fn hex(&self, k: &str) -> Option<isize> {
        self.get(k).and_then(|v| isize::from_str_radix(v.trim_start_matches("0x"), 16).ok())
    }

    fn list(&self, k: &str) -> Option<Vec<String>> {
        let i = self.0.iter().position(|a| a == k)?;
        Some(self.0[i + 1..].iter().take_while(|a| !a.starts_with("--")).cloned().collect())
    }
}

fn main() {
    let args = Args(std::env::args().skip(1).collect());
    let opts = install::Opts::from_args(&args);
    trace::init(opts.test_log.clone());
    if let Some(dir) = install::install_dir(&opts) {
        i18n::load(&dir, opts.settings().language().as_deref());
    }
    if args.has("--hook-status") {
        std::process::exit(install::status(&opts));
    }
    if args.has("--update") {
        std::process::exit(install::update(&opts));
    }
    if args.has("--uninstall") {
        std::process::exit(install::uninstall(&opts));
    }
    if let Some(specs) = args.list("--elevated-kill") {
        std::process::exit(elevated::kill(&specs));
    }
    if let Some(path) = args.get("--elevated-scan") {
        match args.hex("--reply") {
            Some(reply) => std::process::exit(elevated::scan_reply(&path, reply)),
            None => std::process::exit(2),
        }
    }
    if let Some(query) = args.get("--elevated-find") {
        match args.hex("--reply") {
            Some(reply) => std::process::exit(elevated::find_reply(&query, reply)),
            None => std::process::exit(2),
        }
    }
    if args.has("--ui") {
        let parsed = (|| {
            Some(ui::Args {
                hwnd: args.hex("--hwnd")?,
                name: args.get("--name")?,
                props: args.get("--props")?,
                hint_dir: opts.hint_dir.clone(),
                src_path: args.get("--src-path"),
            })
        })();
        match parsed {
            Some(a) => std::process::exit(ui::run(a)),
            None => std::process::exit(2),
        }
    }
    if args.has("--watch") || install::is_installed_copy(&opts) {
        std::process::exit(watcher::run(opts));
    }
    std::process::exit(install::run(&opts));
}
