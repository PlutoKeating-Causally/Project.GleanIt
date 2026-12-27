// 五个标签，每个标签下若干小页（docs/CONSOLE.md 第 1 节）。地址只认小页，标签由小页推出来。

export type ViewKey =
  | "overview"
  | "memories"
  | "user"
  | "us"
  | "audit"
  | "self"
  | "changes"
  | "ways"
  | "hosts"
  | "products"
  | "sources"
  | "devices"
  | "settings";

export interface ViewInfo {
  key: ViewKey;
  /** 地址里 `#/` 之后的那一段；总览是空串。 */
  path: string;
  label: string;
  /** 页首的一句话：这一页回答什么。 */
  lead: string;
  /** 便笺在没有选中任何条目时说的那句话；空着表示这一页没有便笺。 */
  sentence: string;
}

export type TabKey = "overview" | "memory" | "self" | "links" | "settings";

export interface Tab {
  key: TabKey;
  label: string;
  /** 第一页就是点标签时去的那一页。 */
  views: readonly ViewInfo[];
}

export const OVERVIEW: ViewInfo = {
  key: "overview",
  path: "",
  label: "总览",
  lead: "有没有在运行，接了哪些编程工具，有没有事等你处理。",
  sentence: "",
};

export const TABS: readonly Tab[] = [
  { key: "overview", label: "总览", views: [OVERVIEW] },
  {
    key: "memory",
    label: "记忆",
    views: [
      {
        key: "memories",
        path: "memories",
        label: "往事",
        lead: "他记得的事。搜一搜，看他记得对不对。",
        sentence: "选一件往事，这里写着全文、它从哪里来，也在这里改它。",
      },
      {
        key: "user",
        path: "user",
        label: "关于你",
        lead: "他眼里的你：照着做的偏好，和据此理解你的事实。",
        sentence: "选一条，这里写着它来自哪次相处，也在这里改它。",
      },
      {
        key: "us",
        path: "us",
        label: "你们之间",
        lead: "一起走过的事，和双方都认的承诺。",
        sentence: "选一条，这里写着它从哪里来，也在这里改它。",
      },
      {
        key: "audit",
        path: "audit",
        label: "改动记录",
        lead: "每一次写入：谁，在什么时候，写了什么。",
        sentence: "选一条记录，这里会显示它写入的完整内容。",
      },
    ],
  },
  {
    key: "self",
    label: "他",
    views: [
      {
        key: "self",
        path: "self",
        label: "他是谁",
        lead: "名字、自述、核心价值、性情，和他无论如何不做的事。",
        sentence: "选一条，这里写着它从哪里来、为什么。",
      },
      {
        key: "changes",
        path: "changes",
        label: "最近的变化",
        lead: "他变了什么，是从哪几次相处里长出来的。",
        sentence: "选一次变化，这里写着长出它的那几次相处。",
      },
      {
        key: "ways",
        path: "ways",
        label: "相处方式",
        lead: "他更听谁的，什么时候先开口，你不在时他做什么。",
        sentence: "选一条他读到的，这里写着出处。",
      },
    ],
  },
  {
    key: "links",
    label: "连接",
    views: [
      {
        key: "hosts",
        path: "hosts",
        label: "编程工具",
        lead: "他住在哪些工具里，每个能看多少，每一步通不通。",
        sentence: "选一项检查，这里写着它查的是什么，结果是什么。",
      },
      {
        key: "products",
        path: "products",
        label: "你的产品",
        lead: "从 SayIt 和 JellIt 接进来，也可以交回去。",
        sentence: "",
      },
      {
        key: "sources",
        path: "sources",
        label: "外部来源",
        lead: "让他读你的笔记文件夹、订阅和 Notion。",
        sentence: "",
      },
      {
        key: "devices",
        path: "devices",
        label: "设备",
        lead: "哪些设备上有他。丢了的那一台，在这里吊销。",
        sentence: "选一台设备，这里写着它什么时候加入、最近什么时候在线。",
      },
    ],
  },
  {
    key: "settings",
    label: "设置",
    views: [
      {
        key: "settings",
        path: "settings",
        label: "设置",
        lead: "什么不送出这台机器，和跟我们说说用得怎么样。",
        sentence: "",
      },
    ],
  },
];

export const ALL_VIEWS: readonly ViewInfo[] = TABS.flatMap((tab) => tab.views);

export function viewInfo(key: ViewKey): ViewInfo {
  const info = ALL_VIEWS.find((view) => view.key === key);
  if (!info) throw new Error(`没有「${key}」这个视图`);
  return info;
}

export function tabOf(key: ViewKey): Tab {
  const tab = TABS.find((item) => item.views.some((view) => view.key === key));
  if (!tab) throw new Error(`「${key}」不在任何标签下`);
  return tab;
}

export interface Route {
  info: ViewInfo;
  /** 路径里视图名之后的那一段，例如 `#/memories/<id>` 里的 id。 */
  param: string | null;
}

export function parseRoute(hash: string): Route {
  const [head = "", ...rest] = hash.replace(/^#\/?/u, "").split("/");
  const info = ALL_VIEWS.find((view) => view.path === head) ?? OVERVIEW;
  const tail = rest.join("/");
  let param: string | null = null;
  if (tail !== "") {
    try {
      param = decodeURIComponent(tail);
    } catch {
      param = tail;
    }
  }
  return { info, param };
}

export function hrefFor(key: ViewKey, param?: string): string {
  const base = `#/${viewInfo(key).path}`;
  return param === undefined ? base : `${base}/${encodeURIComponent(param)}`;
}
