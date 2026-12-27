# GleanIt Windows 端

一个窗口，只用 Windows 自带的接口（Win32、Direct2D、DirectWrite、DWM、UI Automation），不带运行时。「打开管理页」调用旁边的 `glit open`。下面是「接你的产品」：先登录，再点「接上」去浏览器里同意 JellIt 或 SayIt，回来核对六位数，之后在同一处停用或断开。再下面是「送给编程工具的」：看上次送出去的原样。两块都经本机接口问后台程序，后台程序没在运行时不出现。

- `src/lib.rs` 不碰系统接口：`daemon.rs` 问后台程序，`words.rs` 是中英文案，`page.rs` 决定页面上有哪几块。在任何系统上都能测。
- `src/win/` 直接调用系统接口：排版、绘制、读屏、窗口。
- 颜色取自 `packages/design-system/tokens`，拉丁字母用 Sora，中文用系统字体。没选过深浅时跟着系统，日月图标切换；选回与系统相同时重新跟随。系统界面是中文就显示中文，否则显示英文；环境变量 `GLEANIT_LANG=zh` 或 `en` 可以指定。
- 只开一个窗口：再次打开或从托盘菜单打开，都是把它叫到前面。

需要 mingw-w64（`x86_64-w64-mingw32-gcc` 与 `windres`）：

```bash
cargo build --release --target x86_64-pc-windows-gnu -p gleanit-window
cargo test -p gleanit-window     # GLEANIT_TEST_HOME 指向临时后台程序的家目录时，会对着它走一遍
```

登记登录自启、接上编程工具由安装包做。安装包由 `installer/gleanit.iss` 描述，用 [`scripts/releases/windows.sh`](../../scripts/releases/windows.sh) 构建，见[发版手册](../../docs/RELEASE.md)。
