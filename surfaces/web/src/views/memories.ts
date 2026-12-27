// 往事：一条搜索、三个筛选、按页读取的列表。全文、来历与动作都在便笺上。
import { DaemonUnreachable } from "../api/client.js";
import type { MemoriesPage, MemoryItem, MemoryState } from "../api/types.js";
import { hrefFor, viewInfo } from "../shell/routes.js";
import { choice } from "../ui/choice.js";
import { h, redraw, searchIcon, type Child } from "../ui/dom.js";
import { panelBody } from "../ui/panel.js";
import { describeError, situation } from "../ui/situation.js";
import type { ViewContext } from "./base.js";
import { EntryView, rowOf, type EntryRow } from "./entry.js";

type Filter = "all" | MemoryState;

const FILTERS: ReadonlyArray<{ key: Filter; label: string }> = [
  { key: "all", label: "全部" },
  { key: "muted", label: "不主动提" },
  { key: "expired", label: "已过期" },
];

const PAGE_SIZE = 50;
const SEARCH_DELAY_MS = 250;

export class MemoriesView extends EntryView<MemoriesPage> {
  #query = "";
  #filter: Filter = "all";
  #items: MemoryItem[] = [];
  #loadingMore = false;
  #failure: string | null = null;
  #searchTimer: ReturnType<typeof setTimeout> | null = null;
  #listGeneration = 0;

  readonly #search: HTMLInputElement;
  readonly #filters = h("div", null);
  readonly #count = h("span", { class: "gleanit-meta", "data-role": "memory-total", role: "status" });
  readonly #content = h("div", { "data-role": "memory-list" });
  readonly #panel: HTMLElement;

  constructor(ctx: ViewContext) {
    super(ctx, viewInfo("memories"));
    this.#search = h("input", {
      type: "search",
      placeholder: "搜索往事",
      "aria-label": "搜索往事",
      autocomplete: "off",
      "data-role": "memory-search",
      oninput: () => {
        if (this.#searchTimer !== null) clearTimeout(this.#searchTimer);
        this.#searchTimer = setTimeout(() => {
          this.#searchTimer = null;
          const next = this.#search.value.trim();
          if (next === this.#query) return;
          this.#query = next;
          void this.#relist();
        }, SEARCH_DELAY_MS);
      },
    });
    this.#panel = h(
      "section",
      { class: "gleanit-panel", "aria-label": "往事", "data-section": "memories" },
      h(
        "div",
        { class: "gleanit-toolbar" },
        h("label", { class: "gleanit-input" }, searchIcon(), this.#search),
        this.#filters,
        this.#count,
      ),
      this.#content,
    );
  }

  protected fetch(): Promise<MemoriesPage> {
    return this.ctx.api.memories(this.#listQuery());
  }

  protected override arrived(): void {
    super.arrived();
    this.#items = [...(this.data?.items ?? [])];
    this.#failure = null;
    if (this.param !== null) {
      // 从别的页带着一条往事的 id 过来：直接选中它，即使它不在这一页结果里。
      this.selected = this.param;
      this.param = null;
    } else if (this.selected === null || this.find(this.selected) === null) {
      this.selected = this.#first();
    }
    if (this.selected !== null) this.loadDetail(this.selected);
  }

  protected find(id: string): EntryRow | null {
    const item = this.#items.find((entry) => entry.id === id);
    return item ? rowOf(item) : null;
  }

  protected neighbour(id: string): string | undefined {
    const index = this.#items.findIndex((item) => item.id === id);
    return (this.#items[index + 1] ?? this.#items[index - 1])?.id;
  }

  /** 已经往下翻了几页的，重读之后仍然是那么多。 */
  protected async reread(id: string | null): Promise<void> {
    await this.#relist(id, Math.max(PAGE_SIZE, this.#items.length));
  }

  /** 宽屏自动选中第一条，便笺不空着；窄屏先看列表。 */
  #first(): string | null {
    return this.ctx.narrow() ? null : (this.#items[0]?.id ?? null);
  }

  #listQuery(cursor?: string, limit = PAGE_SIZE): { query?: string; state?: MemoryState; cursor?: string; limit: number } {
    return {
      ...(this.#query === "" ? {} : { query: this.#query }),
      ...(this.#filter === "all" ? {} : { state: this.#filter }),
      ...(cursor === undefined ? {} : { cursor }),
      limit,
    };
  }

  async #relist(keep: string | null = null, limit = PAGE_SIZE): Promise<void> {
    this.#listGeneration += 1;
    const generation = this.#listGeneration;
    this.#content.setAttribute("aria-busy", "true");
    try {
      const page = await this.ctx.api.memories(this.#listQuery(undefined, limit));
      if (generation !== this.#listGeneration) return;
      const items = [...page.items];
      if (keep !== null && !items.some((item) => item.id === keep)) {
        // 刚改过状态的那一条不再属于这一组：仍留在原处，不在眼前突然消失。
        const at = this.#items.findIndex((item) => item.id === keep);
        if (at >= 0) items.splice(at, 0, await this.ctx.api.memory(keep));
        if (generation !== this.#listGeneration) return;
      }
      this.data = page;
      this.#items = items;
      this.#failure = null;
      this.selected = keep ?? this.#first();
      if (this.selected !== null) this.loadDetail(this.selected);
    } catch (error) {
      if (generation !== this.#listGeneration) return;
      this.#fail(error);
    }
    this.#content.removeAttribute("aria-busy");
    this.draw();
  }

  #fail(error: unknown): void {
    this.#failure = error instanceof DaemonUnreachable ? null : `没有读出来：${describeError(error)}`;
    if (this.#failure !== null) this.ctx.alert(this.#failure);
  }

  async #loadMore(): Promise<void> {
    const cursor = this.data?.next_cursor ?? null;
    if (cursor === null || this.#loadingMore) return;
    this.#loadingMore = true;
    this.draw();
    try {
      const page = await this.ctx.api.memories(this.#listQuery(cursor));
      const known = new Set(this.#items.map((item) => item.id));
      this.#items.push(...page.items.filter((item) => !known.has(item.id)));
      this.data = page;
      this.#failure = null;
      this.ctx.say(`又读出 ${page.items.length} 件，共显示 ${this.#items.length} 件。`);
    } catch (error) {
      this.#fail(error);
    }
    this.#loadingMore = false;
    this.draw();
  }

  #setFilter(filter: Filter): void {
    this.#filter = filter;
    this.draw();
    void this.#relist();
  }

  protected render(page: MemoriesPage): void {
    const untouched = this.#query === "" && this.#filter === "all";
    if (this.#items.length === 0 && untouched && this.selected === null && this.#failure === null) {
      redraw(this.body, [
        situation({
          kind: "memories-empty",
          tone: "neutral",
          word: "还没有",
          title: "他还没有任何往事",
          body: "往事从相处里来。你和他聊过的事会收回来，单独审过一遍才写下。也可以把过去带进来。",
          steps: [
            { title: "接上编程工具", text: "在终端运行 glit connect。" },
            { title: "照常相处", text: "聊过的会自己沉淀，不需要你确认。" },
            { title: "回来核对", text: "每一件都能在这里搜到、改掉、不主动提或抹除。" },
          ],
          link: { label: "看编程工具接上没有", href: hrefFor("hosts") },
        }),
      ]);
      return;
    }
    // 搜索框一直留在原处：正在打字时重画列表，焦点不动。
    if (this.#panel.parentElement !== this.body) this.body.replaceChildren(this.#panel);
    this.#count.textContent = `共 ${page.total} 件`;
    redraw(this.#filters, [
      choice({
        role: "memory-filter",
        label: "按状态看往事",
        options: FILTERS,
        current: this.#filter,
        pick: (key) => this.#setFilter(key as Filter),
      }),
    ]);
    redraw(this.#content, this.#items.length === 0 ? [panelBody(this.#emptyList())] : this.#list(page));
  }

  #list(page: MemoriesPage): Child[] {
    const remaining = Math.max(0, page.total - this.#items.length);
    return [
      this.entryList("往事", this.#items.map(rowOf)),
      this.#failure === null
        ? null
        : h("p", { class: "gleanit-field-hint is-amber gleanit-panel-body", "data-role": "memory-list-error" }, this.#failure),
      page.next_cursor === null
        ? null
        : h(
            "div",
            { class: "gleanit-list-foot" },
            h("span", { class: "gleanit-meta", "data-role": "memory-shown" }, `已显示 ${this.#items.length} / ${page.total}`),
            h(
              "button",
              {
                type: "button",
                class: "gleanit-btn-outline is-compact",
                "aria-disabled": this.#loadingMore,
                "data-action": "load-more",
                "data-focus-key": "load-more",
                onclick: () => void this.#loadMore(),
              },
              this.#loadingMore ? "正在读取" : remaining > 0 ? `再看 ${Math.min(PAGE_SIZE, remaining)} 件` : "再看一些",
            ),
          ),
    ];
  }

  #emptyList(): HTMLElement {
    if (this.#failure !== null) {
      return situation({
        kind: "memories-failed",
        tone: "amber",
        word: "读取失败",
        title: "这一组往事没有读出来",
        body: this.#failure,
        compact: true,
        headingLevel: 3,
        action: { label: "重试", run: () => void this.#relist() },
      });
    }
    if (this.#query !== "") {
      return situation({
        kind: "memories-no-match",
        tone: "neutral",
        word: "没有找到",
        title: `没有找到「${this.#query}」`,
        body: "换一个更短的词，或者换一种说法。他记下的是事情本身，不一定是你当时的原话。",
        compact: true,
        headingLevel: 3,
        action: {
          label: "清空搜索",
          run: () => {
            this.#search.value = "";
            this.#query = "";
            void this.#relist();
            this.#search.focus();
          },
        },
      });
    }
    const muted = this.#filter === "muted";
    return situation({
      kind: muted ? "memories-none-muted" : "memories-none-expired",
      tone: "neutral",
      word: "没有",
      title: muted ? "没有不主动提的往事" : "没有已过期的往事",
      body: muted
        ? "在一件往事上点「不主动提」，他仍然记得，但不会再主动提起。那样的往事会列在这里。"
        : "有些事只在一段时间里成立。过了期限，它们不再送进编程工具，但仍然列在这里备查。",
      compact: true,
      headingLevel: 3,
      action: { label: "看全部往事", run: () => this.#setFilter("all") },
    });
  }
}
