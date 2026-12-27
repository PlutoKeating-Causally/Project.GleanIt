// 给 Windows 程序带上图标与版本信息；安装包里的每个 exe 都从各自的 build.rs 引用这一份。

use std::path::Path;
use std::process::Command;
use std::{env, fs};

const ICON: &str = "../../crates/gleanit-tray/resources/gleanit.ico";

/// 编一份资源，只链进 `bin`。`description` 是任务管理器与启动应用列表里显示的名字，
/// `file` 是装好以后的文件名，`extra` 是另外要放进资源脚本的几行。
pub fn embed(
    bin: &str,
    file: &str,
    description: &str,
    extra: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-changed=../../crates/gleanit-tray/windows_resource.rs");
    println!("cargo::rerun-if-changed={ICON}");
    if env::var("CARGO_CFG_TARGET_OS")? != "windows" {
        return Ok(());
    }
    let version = env::var("CARGO_PKG_VERSION")?;
    let numbers = version.replace('.', ",");
    let out = env::var("OUT_DIR")?;
    let script = Path::new(&out).join(format!("{bin}.rc"));
    let object = Path::new(&out).join(format!("{bin}.o"));
    fs::write(
        &script,
        format!(
            r#"1 ICON "{ICON}"
{extra}
1 VERSIONINFO
FILEVERSION {numbers},0
PRODUCTVERSION {numbers},0
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904B0"
    BEGIN
      VALUE "CompanyName", "Causally Inc."
      VALUE "FileDescription", "{description}"
      VALUE "FileVersion", "{version}"
      VALUE "OriginalFilename", "{file}"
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
    println!("cargo::rustc-link-arg-bin={bin}={}", object.display());
    Ok(())
}
