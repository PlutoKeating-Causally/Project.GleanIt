// 便笺：当前选中条目的全文、动作与来历。没有选中时是这一页的一句话说明，永不留空。
// 窄屏下它跟着选中的那一条，出现在它正下方；没有选中就不出现。
import { h, redraw, type Child } from "../ui/dom.js";
import { formatDateTime, isoTime } from "../ui/format.js";
import { stateWord, type Tone } from "../ui/marks.js";

export interface ProvenanceFact {
  term: string;
  value: string;
  mono?: boolean;
}

export interface ProvenanceEvent {
  at_ms: number | null;
  text: string;
  tone?: Tone;
}

export interface Provenance {
  /** 选中条目的原文或名字；没有选中时省略。 */
  title?: string;
  /** 标题下的几个标记：「你说的」「不主动提」「已过期」。 */
  marks?: readonly HTMLElement[];
  /** 对这一条能做的事。 */
  actions?: HTMLElement;
  /** 一句话：必填，便笺因此永不留空。 */
  lead: string;
  facts?: readonly ProvenanceFact[];
  events?: { label: string; items: readonly ProvenanceEvent[] };
  list?: { label: string; items: readonly string[] };
  link?: { label: string; href: string };
  /** 正在读取这一条更完整的来历。 */
  pending?: boolean;
  /** 写操作刚刚成功时追加的那一行，例如「刚刚由你修改」。 */
  recent?: string | null;
}

export class ProvenancePane {
  readonly element: HTMLElement;
  readonly #body: HTMLElement;
  readonly #narrow: () => boolean;
  #home: HTMLElement | null = null;
  #anchor: HTMLElement | null = null;

  constructor(narrow: () => boolean) {
    this.#narrow = narrow;
    this.#body = h("div", { class: "gleanit-note-body", "data-role": "provenance-body" });
    this.element = h(
      "aside",
      { class: "gleanit-note", "aria-label": "选中的这一条", "data-role": "provenance" },
      this.#body,
    );
  }

  /** 换页：便笺回到这一页里；这一页没有便笺就收起来。 */
  attach(home: HTMLElement | null): void {
    this.#home = home;
    this.#anchor = null;
    this.place();
  }

  /**
   * @param anchor 选中的那一条所在的元素；窄屏下便笺跟到它里面。
   */
  show(content: Provenance, anchor: HTMLElement | null = null): void {
    this.#anchor = anchor;
    redraw(this.#body, this.#render(content));
    this.element.dataset["selected"] = content.title === undefined ? "false" : "true";
    this.place();
  }

  /** 视口在宽窄之间切换，或选中的条目被重绘之后，重新摆放。 */
  place(): void {
    const anchor = this.#anchor;
    const following = this.#home !== null && this.#narrow() && anchor !== null && anchor.isConnected;
    this.element.classList.toggle("is-following", following);
    const parent = following ? anchor : this.#home;
    if (parent === null) this.element.remove();
    else if (this.element.parentElement !== parent) parent.append(this.element);
  }

  #render(content: Provenance): Node[] {
    const nodes: Child[] = [];
    if (content.title !== undefined) {
      nodes.push(h("p", { class: "gleanit-note-title", "data-role": "provenance-title" }, content.title));
    }
    if (content.marks && content.marks.length > 0) {
      nodes.push(h("div", { class: "gleanit-row-meta" }, ...content.marks));
    }
    if (content.actions) nodes.push(content.actions);
    nodes.push(h("p", { class: "gleanit-note-lead", "data-role": "provenance-lead" }, content.lead));
    if (content.facts && content.facts.length > 0) {
      nodes.push(
        h(
          "dl",
          { class: "gleanit-deflist gleanit-note-block", "data-role": "provenance-facts" },
          ...content.facts.flatMap((fact) => [
            h("dt", null, fact.term),
            h("dd", { class: fact.mono ? "is-mono" : null }, fact.value),
          ]),
        ),
      );
    }
    if (content.list && content.list.items.length > 0) {
      nodes.push(
        h(
          "div",
          { class: "gleanit-note-block" },
          h("p", { class: "gleanit-note-label" }, content.list.label),
          h(
            "ul",
            { class: "gleanit-signals" },
            ...content.list.items.map((item) => h("li", { class: "gleanit-signal" }, item)),
          ),
        ),
      );
    }
    if (content.events && content.events.items.length > 0) {
      nodes.push(
        h(
          "div",
          { class: "gleanit-note-block", "data-role": "provenance-events" },
          h("p", { class: "gleanit-note-label" }, content.events.label),
          h(
            "ol",
            { class: "gleanit-timeline is-compact" },
            ...content.events.items.map((event) =>
              h(
                "li",
                { class: event.tone === "amber" ? "gleanit-timeline-item is-amber" : "gleanit-timeline-item" },
                event.at_ms === null
                  ? null
                  : h(
                      "time",
                      { class: "gleanit-timeline-time", datetime: isoTime(event.at_ms) },
                      formatDateTime(event.at_ms),
                    ),
                h("p", { class: "gleanit-timeline-text" }, event.text),
              ),
            ),
          ),
        ),
      );
    }
    if (content.pending) {
      nodes.push(h("p", { class: "gleanit-meta gleanit-note-block", role: "status" }, "正在读取它的来历"));
    }
    if (content.link) {
      nodes.push(
        h(
          "p",
          { class: "gleanit-note-block" },
          h("a", { class: "gleanit-btn-outline is-compact", href: content.link.href }, content.link.label),
        ),
      );
    }
    if (content.recent) {
      const recent = stateWord("amber", content.recent);
      recent.dataset["role"] = "provenance-recent";
      nodes.push(h("p", { class: "gleanit-note-block" }, recent));
    }
    return nodes.filter((node): node is Node => node instanceof Node);
  }
}
