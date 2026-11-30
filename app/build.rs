use std::path::{Path, PathBuf};
use std::process::Command;

const RT_ICON: u16 = 3;
const RT_GROUP_ICON: u16 = 14;

fn res_entry(out: &mut Vec<u8>, kind: u16, id: u16, data: &[u8]) {
    out.extend((data.len() as u32).to_le_bytes());
    out.extend(32u32.to_le_bytes());
    out.extend([0xFF, 0xFF]);
    out.extend(kind.to_le_bytes());
    out.extend([0xFF, 0xFF]);
    out.extend(id.to_le_bytes());
    out.extend(0u32.to_le_bytes());
    out.extend(0x1030u16.to_le_bytes());
    out.extend(0u16.to_le_bytes());
    out.extend(0u32.to_le_bytes());
    out.extend(0u32.to_le_bytes());
    out.extend(data);
    while out.len() % 4 != 0 {
        out.push(0);
    }
}

fn add_icon(out: &mut Vec<u8>, path: &Path, group: u16, first_id: u16) {
    let ico = std::fs::read(path).expect("cannot read the icon file");
    let count = u16::from_le_bytes([ico[4], ico[5]]) as usize;
    let mut dir = Vec::new();
    dir.extend(0u16.to_le_bytes());
    dir.extend(1u16.to_le_bytes());
    dir.extend((count as u16).to_le_bytes());
    for i in 0..count {
        let e = &ico[6 + 16 * i..6 + 16 * (i + 1)];
        let size = u32::from_le_bytes([e[8], e[9], e[10], e[11]]) as usize;
        let offset = u32::from_le_bytes([e[12], e[13], e[14], e[15]]) as usize;
        let id = first_id + i as u16;
        res_entry(out, RT_ICON, id, &ico[offset..offset + size]);
        dir.extend(&e[..12]);
        dir.extend(id.to_le_bytes());
    }
    res_entry(out, RT_GROUP_ICON, group, &dir);
}

fn main() {
    println!("cargo:rerun-if-changed=app.manifest");
    println!("cargo:rerun-if-changed=wdiag.ico");
    println!("cargo:rerun-if-changed=wdiag-update.ico");
    println!("cargo:rerun-if-changed=../hook/src");
    println!("cargo:rerun-if-changed=../hook/Cargo.toml");
    println!("cargo:rerun-if-changed=../Cargo.toml");
    println!("cargo:rerun-if-env-changed=WDIAG_VERSION_OVERRIDE");
    let dir = std::env::var("CARGO_MANIFEST_DIR").unwrap();
    let version = std::env::var("WDIAG_VERSION_OVERRIDE").unwrap_or_else(|_| std::env::var("CARGO_PKG_VERSION").unwrap());
    println!("cargo:rustc-env=WDIAG_VERSION={version}");
    println!("cargo:rustc-link-arg-bins=/NODEFAULTLIB:libucrt.lib");
    println!("cargo:rustc-link-arg-bins=/DEFAULTLIB:ucrt.lib");
    println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
    println!("cargo:rustc-link-arg-bins=/MANIFESTINPUT:{dir}/app.manifest");
    println!("cargo:rustc-link-arg-bins=delayimp.lib");
    println!("cargo:rustc-link-arg-bins=/DELAYLOAD:winhttp.dll");

    let out_dir = PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
    let mut res = vec![0u8; 0];
    res.extend([0, 0, 0, 0, 0x20, 0, 0, 0, 0xFF, 0xFF, 0, 0, 0xFF, 0xFF, 0, 0]);
    res.extend([0u8; 16]);
    add_icon(&mut res, &PathBuf::from(&dir).join("wdiag.ico"), 1, 1);
    add_icon(&mut res, &PathBuf::from(&dir).join("wdiag-update.ico"), 2, 100);
    let res_path = out_dir.join("wdiag-icons.res");
    std::fs::write(&res_path, res).expect("cannot write the resource file");
    println!("cargo:rustc-link-arg-bins={}", res_path.display());

    let workspace = PathBuf::from(&dir).join("..").join("Cargo.toml");
    let target = out_dir.join("hook-target");
    let status = Command::new(std::env::var_os("CARGO").unwrap())
        .args(["build", "--release", "--package", "wdiag_hook", "--manifest-path"])
        .arg(&workspace)
        .arg("--target-dir")
        .arg(&target)
        .status()
        .expect("cannot run cargo for the hook crate");
    assert!(status.success(), "building the hook crate failed");
    let dll = target.join("release").join("wdiag_hook.dll");
    println!("cargo:rustc-env=WDIAG_HOOK_DLL={}", dll.display());
}
