//! Embed exactly the same ordered modules the local UI preview serves.
use std::{env, fs, path::PathBuf};

fn main() {
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    println!("cargo:rerun-if-changed=src/assets.list");
    let manifest = fs::read_to_string("src/assets.list").unwrap();
    for ext in ["js", "css"] {
        let modules = manifest
            .lines()
            .filter(|name| name.ends_with(&format!(".{ext}")))
            .map(|name| {
                let path = format!("src/{name}");
                println!("cargo:rerun-if-changed={path}");
                fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"))
            })
            .collect::<Vec<_>>();
        fs::write(out.join(format!("ui.{ext}")), modules.join("\n")).unwrap();
    }
}
