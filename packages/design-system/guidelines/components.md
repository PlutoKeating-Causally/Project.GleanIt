# 组件规范

全部样式在 `components/components.css`。类名以 `.gleanit-` 开头；状态用 `.is-*`。所有组件都假定放在 `--gleanit-void`（深色 `#161827`）的页面上，背景是纯底色，不放光学地平线。下文的「冰蓝」是 `--gleanit-ice` 这个信号角色的历史名字，按产品家族定稿取身份色（深色 `#9097F5`，浅色 `#4950C2`）。

通用规则：

- 没有卡片组件。需要并列内容时用**发丝线栅格**。
- 冰蓝与琥珀只通过下文明确列出的位置出现。
- 所有间距、方向用逻辑属性，组件在 RTL 下无需额外样式。

---

## 页面骨架

```html
<div class="gleanit-grain" aria-hidden="true"></div>
<div class="gleanit-page">
  <header class="gleanit-nav">…</header>
  <main>…</main>
  <footer class="gleanit-footer">…</footer>
</div>
```

`.gleanit-page` 是透明背景且 `z-index: 1`，压在颗粒层上。`.gleanit-container` 提供 1180px 的内容宽度。

## 导航栏 `.gleanit-nav`

- 结构：`.gleanit-nav-inner` 内左侧 `.gleanit-brand`（标志 SVG 28px 高 + 字标），右侧 `.gleanit-nav-links`。
- 74px 高，sticky，84% 底色 + 16px 模糊，底部一条发丝线。
- 链接默认 `--gleanit-ink-secondary`，悬停变主墨色，150ms。没有下划线，没有当前项背景。
- 字标：Sora 500、字距 -0.02em，「Glean」身份色、「It」主墨色（见下）。品牌名始终 LTR。
- 移动端不折叠成汉堡菜单：间距从 2.25rem 收到 1.05rem，所有入口保持可见。

## 字标 `.gleanit-wordmark`

```html
<a class="gleanit-brand" href="/">
  <svg aria-hidden="true">…design/brand/gleanit-rounded.svg…</svg>
  <span class="gleanit-wordmark"><span class="gleanit-wordmark-accent">Glean</span>It</span>
</a>
```

- 「Glean」用 `--gleanit-identity`（深色 `#9097F5`，浅色 `#4950C2`），「It」用 `--gleanit-ink`。
- Sora 500、字距 -0.02em；放进 `.gleanit-display` / `.gleanit-monument` 时继承标题的字号与字距。
- 每页至多两处：导航栏品牌名，加上一个大标题中的名字。正文、按钮、页脚、标签里的同一个名字用普通文字颜色。
- 品牌名始终 LTR。

## 菜单 `.gleanit-menu`

- 用原生 `<details>` / `<summary>` 实现，无需脚本即可开合；另加一个点击外部关闭的监听。
- 触发器 `.gleanit-menu-trigger`：等宽 0.78rem、4px 圆角、0.14 白边；悬停或展开时边提到 0.38 并变白。
- 浮层 `.gleanit-menu-popover`：`#070707`、6px 圆角、0.14 白边、系统中**唯一**的阴影。对齐到 `inline-end`。
- 菜单项 `.gleanit-menu-item`：左侧名称，右侧 `.gleanit-menu-item-meta`（等宽代码）。悬停 0.06 白填充；当前项 `.is-current` 0.08 白填充 + `aria-current="page"`。

## 按钮

| 类 | 角色 | 外观 |
| --- | --- | --- |
| `.gleanit-btn-white` | 主操作，一屏一个 | 纯白底黑字，5px 圆角，500 字重，悬停 0.88 不透明度 |
| `.gleanit-btn-outline` | 次操作 | 透明底，0.18 白边，6px 圆角；悬停边 0.42 + 0.05 白填充 |
| `.gleanit-link-arrow` | 第三级，跳转 | 纯文字 `#B5B5B5` + 15px 箭头，悬停变白 |
| `.gleanit-btn-copy` | 框内的小复制按钮 | 0.12 白边、4px 圆角；悬停整体反白 |

- 复制成功：加 `.is-copied`。主按钮整块变冰蓝；描边与小按钮只把边和字变冰蓝。1600–1800ms 后复原并恢复文案。
- 没有禁用态的专门样式；没有加载态。按钮内文字句首大写，不带图标（箭头只出现在跳转类）。
- 按钮**不**使用胶囊圆角，不使用琥珀色，不带阴影。
- 方向箭头加 `.gleanit-dir-arrow`，RTL 下自动翻转。

## 分段控件 `.gleanit-segmented`

- 容器：6px 圆角、发丝线边、`rgba(8,8,8,0.72)` 底、内边距 0.2rem。
- 分段 `.gleanit-segment`：0.78rem / 500；激活 `.is-active` 为 0.10 白填充 + 白字。
- 语义：容器 `role="tablist"`，分段 `role="tab"` + `aria-selected`。
- 分段也可以是页内锚点链接（`<a class="gleanit-segment">`），此时容器用 `<nav>`，当前项用 `aria-current` 标记，外观与 `.is-active` 相同。

## 输入框 `.gleanit-input`

一个带可选前置图标的单行文本输入，外观与命令条同族。

- 容器 `.gleanit-input` 承担边框与底色：6px 圆角、0.14 白边、90% 的 `#080808` 底；内部的 `<input>` 透明无边。
- 文字白色 0.86rem，占位符 `#666666`，光标是琥珀色（人在输入）。
- 悬停边提到 0.24；聚焦时边 0.42，并在容器外加 1px 冰蓝焦点环（3px 偏移）。
- 必须有可见或可被读屏读到的 `<label>`。没有错误态、禁用态的专门样式。
- 其余表单控件（复选框、开关、下拉、多行文本）仍未定义。

## 命令条 `.gleanit-command-bar`

一行等宽命令 + 右侧一个 `.gleanit-btn-white`。

- 8px 圆角、0.14 白边、90% 的 `#080808` 底；左内边距 1.25rem，右侧只留 0.42rem 让按钮贴边。
- 命令文字不换行，超长时横向滚动且隐藏滚动条。始终 `dir="ltr"`。
- 常与上方的分段控件、下方的 `.gleanit-meta-line` 组成 `.gleanit-action-stack`（纵向居中，间距 0.9rem）。

## Hero `.gleanit-hero`

- 最小高度 `100svh - 74px`，内容纵向与横向居中。
- 顺序：`.gleanit-display` 标题 → `.gleanit-lead` 副标题（最宽 66ch）→ `.gleanit-action-stack` → `.gleanit-hero-stage`（间距 3.85rem）。
- 标题与副标题使用 `text-wrap: balance`。
- hero 是唯一整体居中的区块（另一个是收尾区块）。

## 区块 `.gleanit-section` / 收尾 `.gleanit-close`

- 顶部一条发丝线，其上叠一条居中 80% 宽的高光线（`::before`），不透明度由 `--gleanit-edge` 驱动，静止回落值 0.35。
- 区块内的 `.gleanit-container` 不透明度为 `0.76 + --gleanit-lit × 0.24`。给区块加 `data-gleanit-lit` 以启用。
- `.gleanit-section-head`：`.gleanit-title` + 一段说明，最宽 72ch，下方 3.25rem。左对齐。
- `.gleanit-close`：居中的 `.gleanit-monument` 标题 + `.gleanit-close-note` + 一组操作。整页最后一个区块，语气安静。

## 发丝线栅格 `.gleanit-rail`

本系统中卡片的替代品。

- 上下各一条 0.10 白线，单元格之间 0.08 白的竖线。**没有外框，没有背景，没有圆角。**
- 默认 4 列；`.is-3` 三列；`.is-2` 两列。响应式：4 → 2（820px）→ 1（540px）；3 → 1（760px）；2 → 1（720px）。
- 单元格 `.gleanit-cell`：可选 `.gleanit-cell-num`（等宽 `01`）+ `h3` + `p`。
- **强调单元格** `.gleanit-cell.is-accent`：顶边换成 1.5px 冰蓝。一条栅格最多一个，放在代表"结果"的那一格（通常是最后一格）。
- 编号可着色：`.is-amber` 标记需要人参与的一步，`.is-ice` 标记完成的一步。
- 带状态的单元格：`.gleanit-cell-head` 内左 `h3` 右 `.gleanit-state`。
- **多行栅格** `.gleanit-rail.is-grid`：单元格数量不定、需要换行时使用（例如作品目录）。行与列之间都是 0.08 白线，最外圈的线被裁掉，只留容器上下两条。可与 `.is-2` / `.is-3` 组合决定列数，被隐藏的单元格不会留下断线。
- `.gleanit-rail-head`：栅格上方的标题行，`>` 琥珀提示符 + 名称 + 靠右的等宽元信息。

## 提示条 `.gleanit-prompt-rail` / `.gleanit-prompt-quote`

- `.gleanit-prompt-rail`：上下两条发丝线之间的一行示例文字，左侧 `.gleanit-caret`（琥珀 `>`），右侧一个描边复制按钮。
- `.gleanit-prompt-quote`：舞台内部的引用样式，左侧一条 0.30 白竖线，白字。
- 琥珀 `>` 的含义固定为"这是人说的话"。

## 信号

| 元素 | 类 | 含义 |
| --- | --- | --- |
| 6px 空心环 | `.gleanit-ring` | 选项列表里未选中的一项（控件，不表示状态） |
| 5px 方刻度 | `.gleanit-tick`（`.is-ice` 为当前） | 里程碑 |
| 状态词 | `.gleanit-state.is-ice` / `.is-amber` / `.is-quiet` | `AUTO` / `MANUAL`，等宽文字，不带圆点 |
| 提醒元信息 | `.gleanit-meta.is-amber` | 行末等宽小字改用琥珀色：这一行需要人 |
| 步骤编号 | `.gleanit-step-no` | 标题前的琥珀等宽数字 |
| 元信息 | `.gleanit-meta` | 等宽灰色小字 |

不用状态圆点（彩色小圆点表示状态）。状态一律用文字或版式表达：中性的用次要色文字，需要人的用琥珀文字；颜色不能是唯一信号。

## 展示舞台 `.gleanit-stage`

一块烟熏玻璃，用来展示产品界面的示意。

- 结构：`.gleanit-stage-wrap[data-gleanit-rim]` > `.gleanit-stage-rim` + `.gleanit-stage` > `.gleanit-stage-pane` · `.gleanit-stage-divider` · `.gleanit-stage-pane`。
- 只有顶部和左右三条边（0.10 / 0.06 白），顶部两角 10px，**没有底边**：底部用遮罩从 76% 处淡出到透明，溶进黑色。
- 顶沿叠一条 88% 宽的高光线，不透明度 `0.32 + --gleanit-rim × 0.68`。
- 两栏比例 1.05 : 1，中间 1px 的渐隐分隔线。≤900px 堆叠成单列，遮罩起点改到 88%。
- 内部可用 `.gleanit-prompt-quote`、`.gleanit-choices`（三选一，`.is-selected` 为 0.04 白填充）、`.gleanit-milestones`、`.gleanit-stage-label`。
- 舞台里的界面示意用线框 SVG 画，不放真实截图。

## 命令块 `.gleanit-cmd`

文档中可复制的命令或提示词。

- `.gleanit-cmd-frame`：`#0A0A0A` 底、0.09 白边、6px 圆角。可选 `.gleanit-cmd-head`（等宽标题栏，下方 0.07 白线）。
- `.gleanit-cmd-body`：文字 + 右上角 `.gleanit-btn-copy`。命令用 `.gleanit-cmd-text.is-mono`（0.9rem 等宽，LTR）；自然语言提示词不加 `.is-mono`（1rem Sora，随页面方向）。
- 上方可选 `.gleanit-cmd-label` 说明。
- 代码块不画假的 macOS 红黄绿圆点。

## 标注截图 `.gleanit-shot`

真实截图 + 编号标注框 + 图例。

- `.gleanit-shot-canvas`：`#0A0A0A` 底、0.09 白边、6px 圆角。手机截图加 `.is-mobile`（最宽 340px、14px 圆角）。
- `.gleanit-callout`：按百分比绝对定位的 1.5px 框，默认琥珀（需要用户操作的位置），`.is-ice` 为冰蓝（系统给出的结果）。填充为对应颜色的 0.06。
- `.gleanit-pin`：19px 圆形编号，黑字、等宽 600。默认压在框的左上角，可用 `.pin-top-right` / `.pin-bottom-left` / `.pin-bottom-right` 换角。
- `.gleanit-legend`：截图下方的图例，每项一个 `.gleanit-pin.is-small`（16px）+ 文字。标注框本身 `aria-hidden`，信息由图例承载。
- 截图容器始终 LTR。

## 侧栏导航 `.gleanit-sidenav` 与目录 `.gleanit-toc`

- 侧栏背景是**不透明**的 `--gleanit-void`，右侧一条发丝线。
- 分组标签 `.gleanit-sidenav-label`：0.79rem / 500 / 字距 +0.04em / `#666666`。分组之间 2rem。
- 链接：0.936rem、`#8F8F8F`、5px 圆角；悬停白字 + 0.035 白填充。
- 当前页 `aria-current="page"`：0.06 白填充、白字、500 字重、`inline-start` 一条 1.5px 白线。
- 目录链接 0.84rem、`#6E6E6E`，悬停或当前变白，没有背景。

## 长文 `.gleanit-prose`

- 正文 1.147rem / 1.7 / `#D4D4D4`，最宽 54rem。段落、列表、表格上方 2rem。
- `h1` 500 / -0.035em；`h2` 下方一条 0.07 白线，并叠一条随滚动点亮的高光线（`--gleanit-near`）；`h3` 无线。
- 链接：`#E5E5E5` + 低透明度下划线，悬停变白。**链接不使用冰蓝。**
- 行内代码 `#141414` 底 4px 圆角；代码块 `#0A0A0A` + 0.09 白边 + 6px 圆角，始终 LTR。
- 引用块：左侧 1.5px 的 0.28 白线，`#0A0A0A` 底，只有 `inline-end` 一侧两个 6px 圆角。
- 表格：只有行底发丝线，没有竖线和斑马纹；表头 500 白字。
- `.gleanit-seam`：页面标题块与正文之间的一条安静高光线。
- 教程步骤标题：`<h2><span class="gleanit-step-no">1</span> 标题</h2>`。

## 页脚 `.gleanit-footer`

顶部发丝线，上下 2.25rem，0.84rem `--gleanit-ink-secondary`。左侧一句版权或许可，右侧一排链接；悬停与当前项为白色。没有多列站点地图，没有 logo。

---

# 控制台组件

控制台自己的组件在 `components/console.css`，取值在 `tokens/site.css`（与官网同一份）和 `tokens/console.css`（只给控制台，含深色）。两份都由 `surfaces/web/build.mjs` 加载，官网不带。结构、对齐与动作的规则写在 [`docs/CONSOLE.md`](../../../docs/CONSOLE.md) 第 2 节，这里只列类名。

| 类 | 用处 |
| --- | --- |
| `.gleanit-app-top` / `.gleanit-view-top` | 贴着墙纸的页头与页首；墙纸从内框铺到视口两边 |
| `.gleanit-tabs` / `.gleanit-subtabs` | 五个标签；插在桌沿上的小标签 |
| `.gleanit-panel` | 一张纸。`-head`（标题、说明、靠右的状态）、`-body`、`-part`（同一张纸上的第二件事）、`-foot` |
| `.gleanit-row` | 纸上的一行：文字、靠右的日期、一行来历。`.is-plain` 不可选，`.has-action` 行末有按钮，`.is-ledger` 四列对齐，`.is-numbered` 带编号 |
| `.gleanit-pick` | 选中一条的按钮，点按范围是整条 |
| `.gleanit-note` | 便笺：选中那一条的全文、动作与来历 |
| `.gleanit-pairs` / `.gleanit-setting` | 名目与说明、名目与选项，名目各自成列 |
| `.gleanit-btn-solid` | 把写好的东西交出去，一张纸最多一个 |
| `.gleanit-switch` | 一个可以拨的词，开着的带勾 |
| `.gleanit-scale` | 两端之间的一个标记，和一段到不了的地方；全站一根 |
| `.gleanit-situation` | 空、失败、联系不上：现状与下一步 |
| `.gleanit-dialog` | 不可撤回的动作之前的再次确认；唯一有阴影的东西 |

规则：只用 token，不写颜色字面量；字重只有 400 与 500；过渡只作用于颜色；没有位移和关键帧。
