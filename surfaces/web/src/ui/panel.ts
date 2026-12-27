// 一张纸：控制台里每一块内容都放在这样一张卡片上。标题、一句说明、右边的状态或数量，下面是内容。
// 内容的左边缘与标题对齐；列表行铺满整张纸，行内的字仍落在同一条线上。
import { h, uniqueId, type Child } from "./dom.js";

export interface PanelSpec {
  /** 机器可读的名字，写进 `data-section`。 */
  key: string;
  title: string;
  /** 标题下的一句话。 */
  note?: string | undefined;
  /** 标题右边：状态词、数量或一个去别处的链接。 */
  aside?: Child;
  level?: 2 | 3;
}

export function panel(spec: PanelSpec, ...children: Child[]): HTMLElement {
  const id = uniqueId(spec.key);
  return h(
    "section",
    { class: "gleanit-panel", "data-section": spec.key, "aria-labelledby": id },
    h(
      "header",
      { class: "gleanit-panel-head" },
      h(
        "div",
        null,
        h(spec.level === 3 ? "h3" : "h2", { class: "gleanit-panel-title", id }, spec.title),
        spec.note === undefined ? null : h("p", { class: "gleanit-panel-note" }, spec.note),
      ),
      spec.aside ?? null,
    ),
    ...children,
  );
}

/** 卡片里不是列表的内容：左右留白与标题一致。 */
export function panelBody(...children: Child[]): HTMLElement {
  return h("div", { class: "gleanit-panel-body" }, ...children);
}

/** 数量：标题右边那几个安静的字。 */
export function count(text: string, role?: string): HTMLElement {
  return h("span", { class: "gleanit-meta", "data-role": role ?? null }, text);
}
