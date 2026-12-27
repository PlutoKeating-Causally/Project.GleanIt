//! 把图标与版本信息放进 Windows 程序。

#[path = "windows_resource.rs"]
mod windows_resource;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    windows_resource::embed("gleanit-tray", "gleanit-tray.exe", "GleanIt Tray", "")
}
