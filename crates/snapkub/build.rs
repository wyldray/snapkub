//! Puts the manifest into the program: real pixels on every monitor, and no administrator rights.

use std::{env, path::Path};

const MANIFEST: &str = "app.manifest";

fn main() {
    println!("cargo:rerun-if-changed={MANIFEST}");
    let folder = env::var("CARGO_MANIFEST_DIR").unwrap_or_default();
    let manifest = Path::new(&folder).join(MANIFEST);
    for argument in [
        "/MANIFEST:EMBED".to_owned(),
        format!("/MANIFESTINPUT:{}", manifest.display()),
        // Libraries named by the program itself come from the Windows folder only.
        "/DEPENDENTLOADFLAG:0x800".to_owned(),
    ] {
        println!("cargo:rustc-link-arg-bins={argument}");
        println!("cargo:rustc-link-arg-examples={argument}");
    }
}
