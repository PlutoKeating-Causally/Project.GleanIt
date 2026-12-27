//! 把图标、清单与版本信息编成资源放进窗口程序。

use std::path::Path;
use std::process::Command;
use std::{env, fs};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    const ICON: &str = "../../crates/gleanit-tray/resources/gleanit.ico";
    println!("cargo::rerun-if-changed={ICON}");
    println!("cargo::rerun-if-changed=app.manifest");
    if env::var("CARGO_CFG_TARGET_OS")? != "windows" {
        return Ok(());
    }
    let version = env::var("CARGO_PKG_VERSION")?;
    let numbers = version.replace('.', ",");
    let out = env::var("OUT_DIR")?;
    let script = Path::new(&out).join("window.rc");
    let object = Path::new(&out).join("window.o");
    fs::write(
        &script,
        format!(
            r#"1 ICON "{ICON}"
1 24 "app.manifest"
1 VERSIONINFO
FILEVERSION {numbers},0
PRODUCTVERSION {numbers},0
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904B0"
    BEGIN
      VALUE "CompanyName", "Causally Inc."
      VALUE "FileDescription", "GleanIt"
      VALUE "FileVersion", "{version}"
      VALUE "OriginalFilename", "GleanIt.App.exe"
      VALUE "ProductName", "GleanIt"
      VALUE "ProductVersion", "{version}"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x409, 1200
  END
END
"#
        ),
    )?;
    let done = Command::new("x86_64-w64-mingw32-windres")
        .arg(&script)
        .arg(&object)
        .status()?;
    if !done.success() {
        return Err(format!("windres: {done}").into());
    }
    println!("cargo::rustc-link-arg-bins={}", object.display());
    Ok(())
}
