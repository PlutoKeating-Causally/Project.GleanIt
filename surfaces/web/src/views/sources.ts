// 外部来源：他会去读的文件夹、订阅和 Notion。每个来源一行：读了多少、什么时候读的、哪里不通。
import type { Source, SourceKind, SourcesView as SourcesPayload } from "../api/types.js";
import { viewInfo } from "../shell/routes.js";
import { choice } from "../ui/choice.js";
import { h, redraw, uniqueId } from "../ui/dom.js";
import { formatAgo } from "../ui/format.js";
import { count, panel, panelBody } from "../ui/panel.js";
import { describeError } from "../ui/situation.js";
import { BaseView, type ViewContext } from "./base.js";

interface KindInfo {
  key: SourceKind;
  label: string;
  /** 地址那一栏问什么，举什么例子。 */
  field: string;
  example: string;
  hint: string;
}

const KINDS: readonly KindInfo[] = [
  {
    key: "folder",
    label: "文件夹",
    field: "文件夹的位置",
    example: "/home/you/notes",
    hint: "Obsidian 仓库就填它所在的文件夹。只读里面的文字，不改动它们。",
  },
  {
    key: "feed",
    label: "订阅",
    field: "订阅的地址",
    example: "https://example.org/feed.xml",
    hint: "RSS 或 Atom 都行。",
  },
  {
    key: "notion",
    label: "Notion",
    field: "页面或数据库的链接",
    example: "https://www.notion.so/…",
    hint: "先在 Notion 里建一个内部集成，把这一页分享给它，再把它的密钥填在下面。密钥只存在这台机器上。",
  },
];

export class SourcesView extends BaseView<SourcesPayload> {
  #kind: SourceKind = "folder";
  #location = "";
  #token = "";
  #failure: string | null = null;
  #busy = false;

  constructor(ctx: ViewContext) {
    super(ctx, viewInfo("sources"));
  }

  protected fetch(): Promise<SourcesPayload> {
    return this.ctx.api.sources();
  }

  protected render({ sources }: SourcesPayload): void {
    redraw(this.body, [
      sources.length === 0
        ? null
        : panel(
            {
              key: "sources",
              title: "他在读的",
              note: "读来的东西没有核实过，他只当参考。",
              aside: count(`${sources.length} 处`),
            },
            h("ul", { class: "gleanit-list", "data-role": "sources" }, ...sources.map((source) => this.#row(source))),
          ),
      this.#form(),
    ]);
  }

  #row(source: Source): HTMLElement {
    const kind = KINDS.find((item) => item.key === source.kind)?.label ?? source.kind;
    const action = (key: string, label: string, run: () => void): HTMLElement =>
      this.ctx.guard(
        h(
          "button",
          {
            type: "button",
            class: "gleanit-btn-outline is-compact",
            "aria-label": `${label}「${source.name}」`,
            "data-action": key,
            "data-focus-key": `${key}:${source.id}`,
            onclick: run,
          },
          label,
        ),
      );
    return h(
      "li",
      { class: "gleanit-row is-plain has-action", "data-source": source.id },
      h(
        "div",
        null,
        h("span", { class: "gleanit-row-text" }, source.name),
        h(
          "div",
          { class: "gleanit-row-meta" },
          h("span", { class: "gleanit-meta" }, `${kind} · ${source.items} 篇`),
          h(
            "span",
            { class: "gleanit-meta" },
            source.last_read_ms === null ? "还没有读过" : `${formatAgo(source.last_read_ms, this.ctx.now())}读过`,
          ),
          h("span", { class: "gleanit-meta is-location", dir: "ltr" }, source.location),
        ),
        source.problem === null
          ? null
          : h("p", { class: "gleanit-field-hint is-amber", "data-role": "source-problem" }, source.problem),
      ),
      h(
        "div",
        { class: "gleanit-actions" },
        action("source-read", "现在读一遍", () =>
          void this.#run("没有读成", () => this.ctx.api.sourceRead(source.id), `读过「${source.name}」了。`),
        ),
        action("source-remove", "不再读", () => this.#remove(source)),
      ),
    );
  }

  #remove(source: Source): void {
    void this.ctx
      .confirm({
        title: `不再读「${source.name}」？`,
        word: "可以再加回来",
        paragraphs: ["他从这里读到、记下的内容会一起拿掉。原来的文件和页面不动。"],
        confirmLabel: "不再读",
        action: async () => {
          this.data = await this.ctx.api.sourceRemove(source.id);
        },
      })
      .then((done) => {
        if (!done) return;
        this.ctx.say(`不再读「${source.name}」了。`);
        this.draw();
        this.focusHeading();
      });
  }

  async #run(prefix: string, work: () => Promise<SourcesPayload>, said: string): Promise<boolean> {
    if (this.#busy) return false;
    this.#busy = true;
    try {
      this.data = await work();
      this.#failure = null;
      this.ctx.say(said);
      return true;
    } catch (error) {
      this.#failure = `${prefix}：${describeError(error)}`;
      this.ctx.alert(this.#failure);
      return false;
    } finally {
      this.#busy = false;
      this.draw();
    }
  }

  #form(): HTMLElement {
    const kind = KINDS.find((item) => item.key === this.#kind) ?? KINDS[0];
    if (!kind) throw new Error("没有任何来源种类");
    const locationId = uniqueId("source-location");
    const tokenId = uniqueId("source-token");
    const hintId = uniqueId("source-hint");
    const location = this.ctx.guard(
      h("input", {
        id: locationId,
        type: "text",
        dir: "ltr",
        autocomplete: "off",
        spellcheck: "false",
        placeholder: kind.example,
        value: this.#location,
        "aria-describedby": hintId,
        "data-role": "source-location",
        "data-focus-key": "source-location",
        oninput: () => {
          this.#location = location.value;
        },
      }),
    );
    const token = this.ctx.guard(
      h("input", {
        id: tokenId,
        type: "password",
        autocomplete: "off",
        value: this.#token,
        "data-role": "source-token",
        "data-focus-key": "source-token",
        oninput: () => {
          this.#token = token.value;
        },
      }),
    );
    const form = h(
      "form",
      { class: "gleanit-clause-form", novalidate: true, "data-role": "source-form" },
      choice({
        role: "source-kind",
        label: "哪一种来源",
        options: KINDS,
        current: kind.key,
        pick: (key) => {
          this.#kind = key as SourceKind;
          this.#failure = null;
          this.draw();
        },
      }),
      h(
        "div",
        { class: "gleanit-field" },
        h("label", { class: "gleanit-field-label", for: locationId }, kind.field),
        h("div", { class: "gleanit-input" }, location),
        h("p", { class: "gleanit-field-hint", id: hintId }, kind.hint),
      ),
      kind.key === "notion"
        ? h(
            "div",
            { class: "gleanit-field" },
            h("label", { class: "gleanit-field-label", for: tokenId }, "集成的密钥"),
            h("div", { class: "gleanit-input is-secret" }, token),
          )
        : null,
      this.#failure === null
        ? null
        : h("p", { class: "gleanit-field-hint is-amber", "data-role": "source-error" }, this.#failure),
      h(
        "div",
        { class: "gleanit-actions" },
        this.ctx.guard(
          h(
            "button",
            { type: "submit", class: "gleanit-btn-solid", "data-action": "source-add", "data-focus-key": "source-add" },
            "让他读",
          ),
        ),
      ),
    );
    form.addEventListener("submit", (event) => {
      event.preventDefault();
      void this.#add(kind);
    });
    return panel({ key: "source-add", title: "加一处", note: "加上以后他会隔一阵自己去看有没有新的。" }, panelBody(form));
  }

  async #add(kind: KindInfo): Promise<void> {
    const location = this.#location.trim();
    const token = this.#token.trim();
    if (location === "" || (kind.key === "notion" && token === "")) {
      this.#failure = location === "" ? `先填${kind.field}。` : "先填集成的密钥。";
      this.ctx.alert(this.#failure);
      this.draw();
      return;
    }
    const done = await this.#run(
      "没有加上",
      () => (kind.key === "notion" ? this.ctx.api.sourceAdd(kind.key, location, token) : this.ctx.api.sourceAdd(kind.key, location)),
      "加上了。",
    );
    if (!done) return;
    this.#location = "";
    this.#token = "";
    this.draw();
  }
}
