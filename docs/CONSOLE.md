# 控制台：版面、交互与接口

控制台用来看他是谁、他记得什么，也能改往事、管设备。想和他聊天，打开编程工具。

先讲每一页回答什么，再讲网页版的版面与交互，最后是它和后台程序之间的接口。视觉数值一律取自 `packages/design-system`，这里不重复。

## 1. 五个标签，十三页

| 标签 | 页 | 回答什么 | 能做的事 |
| --- | --- | --- | --- |
| 总览 | 总览 | 他在不在、有没有事等我、最近记了什么 | 从数字和标题跳到对应的页 |
| 记忆 | 往事 | 他记得那件事吗、记对了吗 | 搜索；改、不主动提、抹除 |
| | 关于你 | 他眼里的我是什么样 | 改、不主动提、抹除 |
| | 你们之间 | 我们走到哪了 | 写一条；改、不主动提、抹除 |
| | 改动记录 | 这条是谁、什么时候写的 | 按时间看每一次写入 |
| 他 | 他是谁 | 名字、自述、核心价值、性情、底线 | 改自述；看每一条的来历 |
| | 最近的变化 | 他变了什么，从哪几次相处里来 | 看证据 |
| | 相处方式 | 他更听谁的、什么时候先开口、我不在时他做什么 | 拨滑杆；选见面时与不打扰的时段 |
| 连接 | 编程工具 | 他住在哪些工具里，每一步通不通 | 拨每个工具的六个开关；看四项检查 |
| | 你的产品 | SayIt、JellIt 接没接上，交回去什么 | 接上、核对六位数、停用、断开；拨交回的范围 |
| | 外部来源 | 他在读哪些文件夹、订阅和 Notion | 加一处、现在读一遍、不再读 |
| | 设备 | 哪些设备上有他，丢了怎么办 | 吊销 |
| 设置 | 设置 | 什么不送出这台机器 | 写下不离开这台机器的词；看上次送出去的样子；匿名反馈 |

分类的依据是人来时心里想的那件事：看记得什么、看他是谁、接东西、调设置。一件事只出现在一页；总览只摘要，点过去才能改。

名字、自述和底线由他自己写，经编程工具里的 `myself` 工具改动。控制台可以改自述：旧的一版留在记录里，下次开场会告诉他你改过。名字和底线没有修改入口。

## 2. 版面

### 2.1 一间屋子

材质与官网同一份：深靛色麦穗墙纸、纸纹、木画框。墙上写着这是哪一页，桌上放着这一页的纸。

| 部分 | 内容 |
| --- | --- |
| 墙：页头 | 标志与字标、五个标签、明暗切换；有事的标签旁有一个短词（「N 处」「未接上」「落后」），带读屏文字 |
| 墙：页首 | 页名、一句话、右边的状态词；下沿插着本标签各页的小标签，眼前这张和桌面连成一片 |
| 桌：正文 | 一张张纸。相关的事放在同一张纸上，用发丝线分开 |
| 桌：便笺 | 选中的那一条的全文、动作与来历，挂在一根木条下，跟着滚动停在视野里 |

总览的页首换成他的名字、「相处第 N 天」、三个可以点的数字和一幅画。宽屏进到有便笺的页，第一条就摊开着。没有条目可选的页（总览、你的产品、外部来源、设置）没有便笺。

窄屏（≤ 900px）排成一列，便笺跟到选中的那一条下面，没有选中就不出现；≤ 640px 页头分两行，画收起来。

默认浅色。日月按钮切换，选择留在这台机器的浏览器里。

### 2.2 对齐

- 内框 1200，左右留白 80 / 40 / 20，页头 72，与官网同尺。
- 纸的外沿落在内框上；纸里的标题、行、按钮、脚注落在同一条左线上（内边距 24，窄屏 16）。小标签的纸边与卡片边对齐，标签里的字与卡片里的字对齐。
- 日期、数量、状态词靠右成一列，等宽数字。记录的时间、动作、对象、谁各自成列。
- 名目与说明成对出现时，名目占固定的一列，几行之间对齐。
- 纸与纸之间 24；行与行之间一条发丝线，不再套框。

### 2.3 动作

- 一张纸上最多一个实心按钮，用在把写好的东西交出去的时候；其余是描边按钮或文字链接。
- 条目上的三个动作固定为：**改**、**不主动提**、**抹除**，都在便笺上。「抹除」必须二次确认，并说明它会从所有设备上消失且不可恢复。
- 写操作成功后，那一条就地更新，便笺上多一行「刚刚由你修改」。不弹提示条，不跳转。
- 文本输入只有这几处：往事搜索、改一条时的文本、写一条「你们之间」、改自述、外部来源的地址与密钥、不离开这台机器的词、口令、匿名反馈。没有一处是对他说话。

### 2.4 状态与颜色

颜色只表示语义，并且总带着文字。状态用文字或版式表达，不用圆点。

| 颜色 | 含义 | 出现的位置 |
| --- | --- | --- |
| 靛蓝 | 已生效、已验证、通 | 通的检查项、已同步、开着的开关 |
| 琥珀 | 需要你、是你说的、不通 | 等你的事、不通的检查项、由你亲手改过的条目 |
| 次要色 | 陈述事实 | 日期、来历、没接的产品 |

联系不上后台程序时，保留上一次的内容，页头上方多一行状态词与下一步（在终端运行 `glit up`），所有写动作不可用。

## 3. 接口

控制台经本机认证通道调用后台程序，不另开端口。共二十八个方法：十四个读，十四个写。

请求体形如 `{"method": "<方法名>", "params": {…}}`，响应体形如 `{"kind": "<方法名>", "data": {…}}`，失败时是 `{"kind": "error", "data": {"code": "…", "detail": "…"}}`。时间一律是毫秒时间戳。

### 3.1 读

| 方法 | 参数 | 返回 |
| --- | --- | --- |
| `sea_overview` | 无 | `SeaOverview` |
| `sea_self` | 无 | `SeaSelf` |
| `sea_user` | 无 | `SeaUser` |
| `sea_us` | 无 | `SeaUs` |
| `sea_memories` | `{query?, state?, cursor?, limit?}` | `{items: MemoryItem[], next_cursor: string \| null, total: number}` |
| `sea_memory` | `{id}` | `MemoryDetail` |
| `sea_baseline` | 无 | `Baseline` |
| `sea_hosts` | 无 | `{hosts: HostView[]}` |
| `sea_devices` | 无 | `DevicesView` |
| `sea_audit` | `{cursor?, limit?}` | `{items: AuditItem[], next_cursor: string \| null}` |
| `sea_private_terms` | 无 | `{terms: string[]}` |
| `sea_products` | 无 | `ProductsView` |
| `sea_sources` | 无 | `{sources: SourceView[]}`：接上的外部资料 |
| `sea_sent` | 无 | `{last: {at_ms, text} \| null}`：上次送出去的样子 |

`state` 取 `active`（默认）、`muted`、`expired`、`all`。「关于你」的每一条都是往事，所以 `sea_memory` 与三个写方法对它们同样适用。`limit` 默认 50，上限 200。

### 3.2 写

| 方法 | 参数 | 返回 |
| --- | --- | --- |
| `sea_entry_update` | `{id, text}` | `{id, audit_seq}` |
| `sea_entry_mute` | `{id, muted}` | `{id, audit_seq}` |
| `sea_entry_erase` | `{id}` | `{id, audit_seq}` |
| `sea_entry_add` | `{about: "user" \| "us" \| "world", text}` | `{id, audit_seq}` |
| `sea_self_write` | `{about}` | `SeaSelf` |
| `sea_host_access_set` | `{host, category?, allowed}` | `{hosts: HostView[]}` |
| `sea_product_act` | `{product: "jellit" \| "sayit", act, code?}` | `ProductsView` |
| `sea_private_term_set` | `{text, keep}` | `{terms: string[]}` |
| `sea_focus_set` | `{self_weight}` | `SeaUs` |
| `sea_rhythm_set` | `{speak_first, quiet_hours: [开始, 结束] \| null}` | `SeaSelf` |
| `sea_device_revoke` | `{device_id, passphrase}` | `DevicesView` |
| `sea_source_add` | `{kind: "folder" \| "feed" \| "notion", location, token?}` | `{sources: SourceView[]}` |
| `sea_source_read` | `{id}` | `{sources: SourceView[]}` |
| `sea_source_remove` | `{id}` | `{sources: SourceView[]}` |

`sea_host_access_set` 不给 `category` 表示看过了、就这样。`sea_private_term_set` 的 `keep` 为假是去掉这个词。

`ProductsView` 是 `{products: ProductRow[], open: string | null}`。每款产品一行：状态、一句说明、要核对的六位数、上一步没成的原因，以及此刻能按的按钮，都由后台程序写好，网页与各个桌面端照着画。`act` 取按钮上写的那个：`login`、`open`、`connect`、`renew`、`link`、`same`、`different`、`pause`、`resume`、`disconnect`、`cancel`、`forget`。`open` 不为空时，界面在浏览器里打开它：这是后台程序在本机开的一次性地址，用户在账号服务上同意之后回到这里，授权码和令牌都不经过界面。答 `same` 与 `different` 时把行里看着的六位数作为 `code` 带上，那一次已经过去的不收。`waiting` 为真时隔两秒再读一次。`sea_product_act` 的答复以 `sea_products` 为 `kind`。

三个 `sea_source_*` 写方法的答复都以 `sea_sources` 为 `kind`。`location` 是本机目录的完整路径、https 地址或 Notion 页面地址；只有 `notion` 要给 `token`，它封存在本机，不出现在任何答复里。同一处再接一次不会多一行，只换令牌并重读。接上与重读最多等二十秒就答复，没读完的在后台继续：`last_read_ms` 还是空的，过一会儿再取 `sea_sources`。地址不对时返回 `error`，不登记；登记了但没读成，原因写在那一行的 `problem` 里，上次读到的仍然查得到。

写方法都由你在控制台上亲手触发，按你本人的意思处理。无参方法的请求体可以不带 `params`。

口令至少 8 个字符，用来锁住根密钥。设过以后，磁盘上只留根公钥；导出恢复包、吊销设备、批准新设备（`glit pair approve`）和第一次登记账号时才用口令解开它，平时启动不需要。

只有设过口令时，`sea_device_revoke` 才核对 `passphrase`，界面按 `DevicesView.needs_passphrase` 决定要不要问。口令不对时错误码是 `PASSPHRASE_MISMATCH`。

### 3.3 载荷

```text
SeaOverview {
  agent:    { name, since_ms }
  counts:   { core_values, about_user, memories, muted }
  pending:  { disclosures, approvals }
  hosts:    [{ host, name, connected, last_seen_ms | null }]
  sync:     { state: "local-only" | "synced" | "behind", cloud_url | null, devices, last_synced_ms | null }
}

SeaSelf {
  identity:     [{ id, label, text, layer, since_ms, source }]
  core_values:  [{ id, statement, rationale | null, since_ms, evidence_count, source }]
  temperament:  [{ id, statement, since_ms, source }]
  changes:      [{ id, target_id, summary, at_ms, acknowledged, evidence: [{ episode_id, host, at_ms }] }]
  lately:       { last_reflected_ms | null, last_explored_ms | null, curious: string[], bring_up | null,
                  read: [{ id, text, at_ms }], speak_first, quiet_hours: [开始, 结束] | null }
  elsewhere?:   [{ version, device_id, at_ms, identity }]   // 别的设备上另一版名字或自述；没有时不带这个字段
}

SourceView {
  id, kind: "folder" | "feed" | "notion", name, location,
  items,                    // 读到了几篇
  last_read_ms | null,      // 上次读成的时间
  problem | null            // 没读成、或没读全的原因，可以直接给人看
}

SeaUser {
  preferences: [{ id, statement, since_ms, by_owner, muted }]   // USER_PREF 层的往事
  facts:       MemoryItem[]
}

SeaUs {
  moments:   MemoryItem[]      // 约定、共同经历与默契，最近的在前
  relations: [{ id, peer, commitments: string[], their_model: string[], trust }]
  focus:     { self_weight, us_weight, floor_self, floor_locked }
}

MemoryItem {
  id, text, layer, topic | null,
  since_ms, valid_until_ms | null,          // 从什么时候起知道、到什么时候被接替
  happens_from_ms?, happens_until_ms?,      // 事情本身从哪天到哪天，那一天 UTC 零点；没说过就不带
  muted, untrusted, by_owner,
  source: Source
}

Source {
  kind: "owner" | "owner_evidence" | "self" | "host" | "reflection" | "explore"
      | "sayit" | "jellit" | "import" | "system",
  label      // 一句人话，例如「你在 Claude Code 里说的」
}

MemoryDetail = MemoryItem + {
  supersedes | null,
  history: [{ at_ms, action: "created" | "corrected" | "muted" | "unmuted" | "expired", by }]
}

外部来源 Source {
  id, kind: "folder" | "feed" | "notion", name, location, items, last_read_ms | null, problem | null
}

Baseline {
  directives: [{ id, title, text, since_ms, why }],   // 他给自己立的
  deployment: [{ id, title, text, since_ms, why }]    // 自带的约束，why 为空
}

HostView {
  host, name, installed, version | null, connected,
  checks: [{ key: "core" | "recall" | "signal" | "compaction", ok, detail }],
  access: { myself, about_you, us, past, products, write, origin: "default" | "carried_over" | "chosen" }
}

DevicesView {
  this_device: { id, name, added_ms },
  devices:     [{ id, name, added_ms, last_seen_ms | null }],
  hub:         { url | null, connected },
  needs_passphrase
}

AuditItem { seq, at_ms, kind, summary, actor: "self" | "owner" | "owner_evidence" | "arbiter" | "import" | "system", entry_id | null }
```

`actor` 为 `self` 表示这一条是他自己写的。`by_owner` 为真表示这一条由本人亲手写过或改过，界面上用琥珀色标记「你说的」。

### 3.4 每个工具的开关

开关记在本机的 `hosts/access.json`，拨了立刻生效，不同步到别的设备。

| 开关 | 开着时 |
| --- | --- |
| `myself` | 看得到他的名字、自述、底线、核心与性情 |
| `about_you` | 看得到关于你的偏好与事实 |
| `us` | 看得到你们的约定、共同经历与关系 |
| `past` | 看得到其余往事 |
| `products` | 看得到从 SayIt、JellIt 来的内容 |
| `write` | 能记下新的、改已有的、让他改自己 |

默认值：

- `glit connect` 认得的四个（Claude Code、Codex、OpenCode、DeepSeek Harness）：`products` 关着，其余开着。
- 别的工具，和没有写明自己是谁的调用：只开 `myself`。第一次出现就会列在这一页。
- 有这组开关之前就接上的：第一次启动新版本时六项全开，标成 `carried_over`，页面请你看一眼。范围不会变宽也不会变窄，拨过或点「就这样」以后标成 `chosen`。
- 文件读不懂时，全部工具按「别的工具」处理。

一次调用属于哪个工具，先看编程工具钩子登记的那一次，再看 `glit mcp --host <名字>` 写明的名字。

## 4. 各端落地

- **网页版**（`surfaces/web`）：随安装包提供，由后台程序托管，`glit open` 打开。直接引用 `packages/design-system` 的 tokens 与组件。
- **Linux 桌面版**（`surfaces/linux`）：GTK4 + libadwaita，侧栏导航，分组、页名与动作同网页版；底线单独一页，你的产品、外部来源和匿名反馈在网页版里，「设置」页前两段并在「关于你」里。需要从源码构建，不在安装包里。
- **macOS**（`surfaces/macos`）：一个窗口，第一次打开时登记登录自启并接上编程工具，之后用来打开控制台、重新接上或停用；下半是「送出去之前」，与「设置」页那两段一致。
- **Windows**：安装包带托盘与窗口。托盘打开网页控制台，菜单里也能打开窗口；开始菜单打开窗口，窗口能打开控制台，也有「接你的产品」与「送给编程工具的」。
