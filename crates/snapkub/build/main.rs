//! Puts into the program what Windows reads from its file: the manifest (real pixels on every
//! monitor, and no administrator rights), the icon, and the name and version.

mod resources;

use std::{env, error::Error, fs, path::Path};

const MANIFEST: &str = "app.manifest";
const ICON: &str = "../../assets/icon/snapkub.ico";
const NAME: &str = "SnapKub";
/// Names the file with the licences of everything that the program is made of. `release/pack.ps1` makes
/// it and sets this, because the installer puts that file next to the program.
const LICENCES: &str = "SNAPKUB_LICENCES";

fn main() -> Result<(), Box<dyn Error>> {
    for file in [MANIFEST, ICON, "build"] {
        println!("cargo:rerun-if-changed={file}");
    }
    let folder = env::var("CARGO_MANIFEST_DIR")?;
    let manifest = Path::new(&folder).join(MANIFEST);
    let version = env::var("CARGO_PKG_VERSION")?;
    if !fs::read_to_string(&manifest)?.contains(&format!("name=\"{NAME}\" version=\"{version}.0\""))
    {
        return Err(format!("{MANIFEST} does not say that this is version {version}").into());
    }
    for argument in [
        "/MANIFEST:EMBED".to_owned(),
        format!("/MANIFESTINPUT:{}", manifest.display()),
        // Libraries named by the program itself come from the Windows folder only.
        "/DEPENDENTLOADFLAG:0x800".to_owned(),
    ] {
        println!("cargo:rustc-link-arg-bins={argument}");
        println!("cargo:rustc-link-arg-examples={argument}");
    }
    write_licences()?;
    let icon = fs::read(Path::new(&folder).join(ICON))?;
    let resources = resources::file(&icon, NAME, &version)?;
    let path = Path::new(&env::var("OUT_DIR")?).join("snapkub.res");
    fs::write(&path, resources)?;
    println!("cargo:rustc-link-arg-bins={}", path.display());
    Ok(())
}

fn write_licences() -> Result<(), Box<dyn Error>> {
    println!("cargo:rerun-if-env-changed={LICENCES}");
    let text = match env::var_os(LICENCES) {
        Some(path) => {
            println!("cargo:rerun-if-changed={}", Path::new(&path).display());
            fs::read(path)?
        }
        None => {
            b"This copy was not made with release/pack.ps1, so the licences are missing.\n".into()
        }
    };
    fs::write(Path::new(&env::var("OUT_DIR")?).join("LICENSES.txt"), text)?;
    Ok(())
}
