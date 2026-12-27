//! 把图标与版本信息放进 Windows 程序。

#[path = "../../crates/gleanit-tray/windows_resource.rs"]
mod windows_resource;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    println!("cargo::rerun-if-changed=app.manifest");
    windows_resource::embed(
        "gleanit-window",
        "GleanIt.App.exe",
        "GleanIt",
        "1 24 \"app.manifest\"",
    )
}
