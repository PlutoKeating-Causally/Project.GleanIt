//! 把图标与版本信息放进 Windows 程序。

#[path = "../gleanit-tray/windows_resource.rs"]
mod windows_resource;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    windows_resource::embed("glit", "glit.exe", "GleanIt CLI", "")?;
    windows_resource::embed("gleanitd", "gleanitd.exe", "GleanIt Daemon", "")
}
