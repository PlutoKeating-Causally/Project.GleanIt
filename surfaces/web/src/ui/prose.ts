// 他写自述时会用标题、加粗和列表。这里只认这三样，别的照原样；一律是文本节点，不解析标记。
import { h, type Child } from "./dom.js";

function inline(text: string): Child[] {
  return text
    .split(/(\*\*[^*]+\*\*)/u)
    .filter((part) => part !== "")
    .map((part) => (part.startsWith("**") && part.endsWith("**") ? h("strong", null, part.slice(2, -2)) : part));
}

export function prose(text: string): HTMLElement {
  const blocks: HTMLElement[] = [];
  let list: HTMLElement | null = null;
  for (const raw of text.split("\n")) {
    const line = raw.trim();
    const item = /^[-*]\s+(.*)$/u.exec(line);
    if (item) {
      if (list === null) {
        list = h("ul", null);
        blocks.push(list);
      }
      list.append(h("li", null, ...inline(item[1] ?? "")));
      continue;
    }
    list = null;
    if (line === "") continue;
    const heading = /^#{1,6}\s+(.*)$/u.exec(line);
    blocks.push(
      heading
        ? h("p", { class: "gleanit-prose-heading" }, ...inline(heading[1] ?? ""))
        : h("p", null, ...inline(line)),
    );
  }
  return h("div", { class: "gleanit-self-text" }, ...blocks);
}
