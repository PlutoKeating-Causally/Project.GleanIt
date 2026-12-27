# Linux 桌面版控制台（`surfaces/linux`）

`gleanit-desktop` 是控制台的 Linux 原生版本：GTK4 + 动态链接 `libadwaita-1`。页名、分组与动作同网页版，规范见 [`docs/CONSOLE.md`](../../docs/CONSOLE.md)。

它目前不在安装包里，需要从源码构建。平时用 `glit open` 打开网页版就够了。

## 1. 九页

侧栏分组与网页版的标签一致：

| 组 | 页 |
| --- | --- |
| | 总览 |
| 记忆 | 往事、关于你（含上次送出去的样子、不离开这台机器的词）、你们之间（含他更迎合谁）、改动记录 |
| 他 | 他是谁（含最近变化与独处时）、底线 |
| 连接 | 编程工具、设备 |

你的产品、外部来源和匿名反馈在网页版里。

`Ctrl+1` 到 `Ctrl+9` 切换页面，`Ctrl+R` 重读。

视觉 token 来自 `packages/design-system`。标题栏的「晨光主题」改变本进程所有窗口，选择以 `dark | morning` 保存在独立的桌面外观配置中，不跟随系统外观。

## 2. 数据

- 只经本机认证通道调用后台程序的 `sea_*` 方法，不直接打开 `spine.sqlite`。
- 联系不上后台程序时保留上次内容，停用写动作。
- 窗口尺寸、最大化状态与上次停留页写在 `$XDG_CONFIG_HOME/gleanit-desktop/desktop.json`。

## 3. 构建与运行

系统依赖：GTK 4.14+、动态链接 `libadwaita-1`（LGPL-2.1）。

```bash
cargo build -p gleanit-desktop --release
./target/release/gleanit-desktop
cargo install --path surfaces/linux --locked   # 可选：安装到 ~/.cargo/bin
```

桌面入口文件在 `resources/org.gleanit.Desktop.desktop`，图标在 `resources/icons/hicolor/`（由 `design/brand/build-icons.mjs` 生成并入库）。

无头自检：

```bash
xvfb-run -a ./target/release/gleanit-desktop --self-test --home /tmp/gleanit-linux-smoke
```

## 4. 无障碍

- 原生控件带 `GtkAccessible` 标签；颜色之外总有文字。
- 抹除与吊销需要再次确认，并写明不可恢复。
- 320px 窄窗与 200% 字号不裁切；键盘可达。
- 屏幕阅读器实机走查（Orca/AT-SPI）还没有做，见 `docs/ACCESSIBILITY_CHECKLIST.md`。

## 5. 测试

```bash
xvfb-run -a cargo test -p gleanit-desktop
```

覆盖动态链接（`libadwaita-1` 必须动态链接以满足 LGPL-2.1）与无头 UI 契约。
