# `surfaces/web`：网页版控制台

用来看他是谁、他记得什么，也能改往事、管设备。想和他聊天，打开编程工具。

规范在 [`docs/CONSOLE.md`](../../docs/CONSOLE.md)：五个标签各放什么、版面与对齐、与后台程序的接口。样式在 [`packages/design-system/components/console.css`](../../packages/design-system/components/console.css)，取值在它的 `tokens/`；这里不带任何样式，也不重述数值。

TypeScript（`strict`、`noUncheckedIndexedAccess`、无裸 `any`），原生 DOM，无框架，无远程依赖。页面由本机 `gleanitd` 同源托管，`glit open` 打开。

页头的日月按钮在原页切换 `dark | morning`，默认浅色；选择只保存在控制台的浏览器来源下，和官网互不影响。首屏脚本 `assets/theme.js` 在样式前恢复选择。浅色取值就是官网那一份（`tokens/morning.css`、`product.css`、`site.css`），深色在 `tokens/console.css`。

## 构建与测试

```bash
npm --prefix surfaces/web ci
npm --prefix surfaces/web run typecheck
npm --prefix surfaces/web run test:unit   # vitest + jsdom
npm --prefix surfaces/web run test:e2e    # Playwright：假后台程序 + 真 gleanitd 冒烟
npm --prefix surfaces/web run build       # → dist/
npm --prefix surfaces/web run preview     # 构建并起假后台程序：http://127.0.0.1:43117
```

- `build`：esbuild 打出 `dist/assets/app.js`；设计系统的 `styles.css` 与 `components/console.css` 连同字体打成 `dist/assets/styles.css` 与 `dist/assets/fonts/*`。墙纸、总览上的画和纸纹在 `art/`：前两张与官网 `website/public/art/` 是同一张，按控制台显示的大小另存；纸纹半透明，明暗两套都能铺。`design/brand/gleanit-rounded.svg` 复制为 `dist/assets/favicon.svg`，页头标志与标签页图标共用。产物是纯静态文件，无内联脚本、无内联样式。
- `test:e2e` 的 `e2e/global-setup.ts` 会构建 `dist`，并以临时 `GLEANIT_HOME` 启动**真实**的 `gleanitd`（`target/debug/gleanitd`，或 `GLEANIT_DAEMON_BIN` 指定的二进制；都没有时现场 `cargo build`）。启动不了时测试直接失败，不跳过。
- `preview` 可加 `-- --scenario fresh` 看刚装好、什么都没有的样子。

## 地址

| 标签 | 地址 |
| --- | --- |
| 总览 | `#/` |
| 记忆 | `#/memories` `#/user` `#/us` `#/audit` |
| 他 | `#/self` `#/changes` `#/ways` |
| 连接 | `#/hosts` `#/products` `#/sources` `#/devices` |
| 设置 | `#/settings` |

不认识的地址回到总览。每一页的结构见规范第 1、2 节。

## 与后台程序的接口

握手沿用本机会话：`POST /auth/local`（浏览器自带同源 `Origin`）取得会话令牌；之后每次调用是一次 `POST /rpc`，带 `Authorization: Bearer <token>`。

```jsonc
// 请求（没有参数的方法不带 params）
{"method": "sea_memories", "params": {"query": "咖啡", "limit": 50}}
// 成功
{"kind": "sea_memories", "data": {"items": [], "next_cursor": null, "total": 0}}
// 失败
{"kind": "error", "data": {"code": "PASSPHRASE_MISMATCH", "detail": "口令不对。"}}
```

二十八个方法的参数与载荷类型在 `src/api/types.ts`，类型化客户端在 `src/api/client.ts`。答复在进入界面之前逐字段解码（`src/api/decode.ts`）；形状不符时指出是哪个字段，界面显示「读取失败」而不是在渲染中途崩溃。会话令牌作废（401）时重新握手并重试一次。

## 状态

| 情形 | 判定 | 界面 |
| --- | --- | --- |
| 联系不上 | 握手或请求没有回来 | 页头上方一行琥珀色状态词与 `glit up`；读过的页面保留上一次的内容，所有写动作停用；每 4 秒自动再试，连上后自己恢复。从没读过的页面显示「联系不上」的版面 |
| 接口未就绪 | 握手成功，但方法不被认识（`403 PERMISSION_DENIED`、未知变体、`404`/`501`） | 「接口未就绪」的版面：现状、三步、方法名与答复、重试 |
| 读取失败 | 其它 `kind: "error"`，或答复读不懂 | 「读取失败」的版面：原因、方法、代码、重试 |
| 空 | 这一页或它的一部分还没有内容 | 每页各自的版面：它为什么是空的、内容从哪里来、下一步 |
| 写入失败 | 写方法返回错误 | 原内容不动，动作旁写明原因，并经断言通道播报 |

写操作成功后，被改的那一条就地更新，便笺上多一行（「刚刚由你修改」等），经礼貌通道播报。不弹提示条，不跳转。

## 无障碍

- 地标：`header`（品牌）、两个 `nav`（标签、本标签的各页）、`main`、`aside`（便笺）。每页恰好一个 `h1`；换页后焦点落到它上面。
- 第一个 Tab 停靠点是「跳到正文」。所有控件都有 1px 身份色（`--gleanit-ice`）的可见焦点环。
- 一组可选的条目只占一个 Tab 停靠点，组内用方向键、Home、End 移动；分段控件同理。
- 重绘之后焦点回到原来的控件；写操作在途时用 `aria-disabled` 而不是 `disabled`，焦点不会掉出页面。
- 抹除与吊销用原生 `<dialog>`：焦点圈在里面，Esc 取消，关闭后回到触发它的按钮。
- 颜色从不是唯一信号：身份色（沿用名冰蓝，已生效、已验证、通）与琥珀（需要你、是你说的、不通）总带着文字。

## 假后台程序

`e2e/mock-daemon.mjs` 按契约应答全部方法，静态托管 `dist`，供预览与 Playwright 使用。数据全部是合成的。写操作真的改变它内存里的数据并追加一条记录。

测试专用的控制口（不需要令牌）：

| 路径 | 作用 |
| --- | --- |
| `POST /__mock/reset` `{"scenario": "full" \| "fresh"}` | 换一套数据 |
| `POST /__mock/fail` `{"method", "code", "detail", "status"?, "times"?}` | 让某个方法接下来失败 |
| `GET /__mock/state` | 看内存里的现状 |

`full` 场景里的口令是 `mock-passphrase`。

## 目录

```
surfaces/web/
├── index.html              # 骨架
├── build.mjs
├── src/
│   ├── main.ts
│   ├── app.ts              # 页头、标签、路由、连接状态、写动作的停用
│   ├── api/{types,decode,client}.ts
│   ├── shell/{routes,provenance}.ts
│   ├── ui/                 # 控件：纸、状态版面、单选、写字框、对话框……
│   ├── views/              # 一页一个文件；base、entry、access 是共用的
├── tests/                  # vitest
└── e2e/                    # Playwright、假后台程序、真后台程序冒烟
```
