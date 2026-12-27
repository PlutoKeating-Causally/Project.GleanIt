// 条目（偏好、事实、往事、约定）共用的部分：一行怎么画，便笺上写什么，三个固定动作怎么做。
import { SeaError } from "../api/client.js";
import type {
  MemoryDetail,
  MemoryHistoryAction,
  MemoryItem,
} from "../api/types.js";
import type { Provenance, ProvenanceEvent, ProvenanceFact } from "../shell/provenance.js";
import { cls, h, redraw, uniqueId, type Child } from "../ui/dom.js";
import { excerpt, formatDate, formatDay } from "../ui/format.js";
import { mutedMark, ownerMark, stateWord } from "../ui/marks.js";
import { describeError } from "../ui/situation.js";
import { BaseView, type ViewContext } from "./base.js";

const HISTORY_ACTION: Record<MemoryHistoryAction, string> = {
  created: "记下",
  corrected: "纠正",
  muted: "设为不主动提",
  unmuted: "恢复主动提",
  expired: "过期",
};

const ACTOR: Record<string, string> = {
  owner: "你",
  owner_evidence: "你原话中的证据",
  arbiter: "自动判断",
  import: "导入",
  self: "他自己",
  system: "系统",
};

export function actorLabel(actor: string): string {
  return ACTOR[actor] ?? actor;
}

/** 来历的一句话由后台程序写好，各端说法一致。 */
export function sourceLabel(item: Pick<MemoryItem, "source">): string {
  return item.source.label;
}

/** 「生效时间」的一句话。 */
export function validityText(item: Pick<MemoryItem, "since_ms" | "valid_until_ms">, now: number): string {
  const since = `自 ${formatDate(item.since_ms)} 起`;
  if (item.valid_until_ms === null) return `${since}，一直有效`;
  const until = formatDate(item.valid_until_ms);
  return item.valid_until_ms <= now ? `${since}，已在 ${until} 过期` : `${since}，到 ${until} 为止`;
}

export function isExpired(item: Pick<MemoryItem, "valid_until_ms">, now: number): boolean {
  return item.valid_until_ms !== null && item.valid_until_ms <= now;
}

/** 事情本身发生在什么时候；和它被记下的时间是两回事。 */
export function happensText(item: Pick<MemoryItem, "happens_from_ms" | "happens_until_ms">): string | null {
  const { happens_from_ms: from, happens_until_ms: until } = item;
  if (from === null) return until === null ? null : `${formatDay(until)} 之前`;
  if (until === null) return formatDay(from);
  return formatDay(from) === formatDay(until) ? formatDay(from) : `${formatDay(from)} 到 ${formatDay(until)}`;
}

/** 一条来历读取的四种状态。 */
export type DetailState = MemoryDetail | "loading" | "missing" | null;

export interface EntryProvenanceInput {
  text: string;
  since_ms: number;
  by_owner: boolean;
  /** 列表里已经带着的部分（事实、往事有；偏好没有）。 */
  item: MemoryItem | null;
  detail: DetailState;
  recent: string | null;
  now: number;
}

/** 一条偏好、事实或往事的出处：它从哪次相处来，有没有被纠正过。 */
export function entryProvenance(input: EntryProvenanceInput): Provenance {
  const detail = typeof input.detail === "object" ? input.detail : null;
  const known = detail ?? input.item;
  const facts: ProvenanceFact[] = [];
  if (known) {
    facts.push({ term: "来历", value: sourceLabel(known) });
    facts.push({ term: "生效", value: validityText(known, input.now) });
    const happens = happensText(known);
    if (happens !== null) facts.push({ term: "发生", value: happens });
    if (known.untrusted) facts.push({ term: "核实", value: "来自外部，没有经过核实" });
  } else {
    facts.push({ term: "记下", value: `自 ${formatDate(input.since_ms)} 起` });
  }
  if (detail) {
    const corrections = detail.history.filter((entry) => entry.action === "corrected").length;
    facts.push({
      term: "纠正",
      value: corrections === 0 ? "没有被纠正过" : `被纠正过 ${corrections} 次`,
    });
  }
  const events: ProvenanceEvent[] = detail
    ? detail.history.map((entry) => ({
        at_ms: entry.at_ms,
        text: `${HISTORY_ACTION[entry.action]} · ${actorLabel(entry.by)}`,
        tone: entry.by === "owner" ? ("amber" as const) : ("neutral" as const),
      }))
    : [];
  let lead: string;
  if (input.detail === "missing") {
    lead = "这一条更早的来历读不出来，下面是已经知道的部分。";
  } else if (input.by_owner) {
    lead = "这一条由你亲手写过或改过。";
  } else {
    lead = "这一条是他从相处里记下的，你没有改过它。";
  }
  return {
    title: input.text,
    lead,
    facts,
    events: { label: "经过", items: events },
    pending: input.detail === "loading",
    recent: input.recent,
  };
}

export interface EntryActionsOptions {
  ctx: ViewContext;
  id: string;
  text: string;
  muted: boolean;
  /** 改好之后：它换了编号，原来那一条留在记录里。 */
  onUpdated(id: string): void;
  onMuted(muted: boolean): void;
  onErased(): void;
}

/**
 * 条目上固定的三个动作：改、不主动提、抹除。
 * 「改」就地换成一个文本框；「抹除」要再确认一次。
 */
export function entryActions(options: EntryActionsOptions): HTMLElement {
  const { ctx, id } = options;
  const container = h("div", { "data-role": "entry-actions", "data-for": id });
  let editing = false;
  let busy = false;
  let failure: string | null = null;
  // 文本框里正在写的内容：重绘（保存中、保存失败）不会把它丢掉。
  let draft = options.text;

  const fail = (prefix: string, error: unknown): void => {
    failure = `${prefix}：${describeError(error)}`;
    ctx.alert(failure);
  };

  // 写操作在途时不停用按钮：停用会让键盘焦点掉到页面外面。只标记忙碌，并挡住重复触发。
  const run = async (prefix: string, work: () => Promise<void>): Promise<void> => {
    if (busy) return;
    busy = true;
    failure = null;
    container.setAttribute("aria-busy", "true");
    try {
      await work();
    } catch (error) {
      fail(prefix, error);
      draw();
    } finally {
      busy = false;
      container.removeAttribute("aria-busy");
    }
  };

  const failureNode = (): Child =>
    failure === null
      ? null
      : h("p", { class: "gleanit-field-hint is-amber", "data-role": "entry-error" }, failure);

  const drawButtons = (): Child[] => [
    h(
      "div",
      { class: "gleanit-actions" },
      ctx.guard(
        h(
          "button",
          {
            type: "button",
            class: "gleanit-btn-outline is-compact",
            "data-action": "edit",
            "data-focus-key": `edit:${id}`,
            onclick: () => {
              editing = true;
              failure = null;
              draft = options.text;
              draw();
              container.querySelector<HTMLTextAreaElement>("textarea")?.focus();
            },
          },
          "改",
        ),
      ),
      ctx.guard(
        h(
          "button",
          {
            type: "button",
            class: "gleanit-btn-outline is-compact",
            "aria-pressed": options.muted,
            "data-action": "mute",
            "data-focus-key": `mute:${id}`,
            onclick: () => {
              const next = !options.muted;
              void run("没有改成", async () => {
                await ctx.api.entryMute(id, next);
                ctx.say(next ? "已设为不主动提。" : "已恢复主动提。");
                options.onMuted(next);
              });
            },
          },
          "不主动提",
        ),
      ),
      ctx.guard(
        h(
          "button",
          {
            type: "button",
            class: "gleanit-btn-outline is-compact",
            "data-action": "erase",
            "data-focus-key": `erase:${id}`,
            onclick: () => {
              void ctx
                .confirm({
                  title: "抹除这一条？",
                  word: "不可恢复",
                  quote: options.text,
                  paragraphs: [
                    "它会从所有设备上消失，而且不可恢复。",
                    "如果只是不想让他主动提起，用「不主动提」就够了。",
                  ],
                  confirmLabel: "抹除",
                  action: async () => {
                    await ctx.api.entryErase(id);
                  },
                })
                .then((done) => {
                  if (!done) return;
                  ctx.say("已抹除这一条。");
                  options.onErased();
                });
            },
          },
          "抹除",
        ),
      ),
    ),
    failureNode(),
  ];

  const drawEditor = (): Child[] => {
    const fieldId = uniqueId("edit");
    const textarea = ctx.guard(
      h(
        "textarea",
        {
          id: fieldId,
          rows: 4,
          "data-role": "entry-edit-text",
          "data-focus-key": `edit-text:${id}`,
          oninput: () => {
            draft = textarea.value;
          },
        },
        draft,
      ),
    );
    const close = (): void => {
      editing = false;
      failure = null;
      draw();
      container.querySelector<HTMLElement>('[data-action="edit"]')?.focus();
    };
    const form = h(
      "form",
      { class: "gleanit-clause-form", novalidate: true, "data-role": "entry-editor" },
      h(
        "div",
        { class: "gleanit-field" },
        h("label", { class: "gleanit-field-label", for: fieldId }, "改成"),
        h("div", { class: "gleanit-input is-multiline" }, textarea),
      ),
      failureNode(),
      h(
        "div",
        { class: "gleanit-actions" },
        ctx.guard(
          h(
            "button",
            {
              type: "submit",
              class: "gleanit-btn-solid",
              "data-action": "save",
              "data-focus-key": `save:${id}`,
            },
            "保存",
          ),
        ),
        h(
          "button",
          { type: "button", class: "gleanit-btn-text", "data-action": "cancel-edit", onclick: close },
          "取消",
        ),
      ),
    );
    form.addEventListener("submit", (event) => {
      event.preventDefault();
      const next = textarea.value.trim();
      if (next === "") {
        failure = "改成什么？这一条不能是空的。";
        ctx.alert(failure);
        draw();
        return;
      }
      if (next === options.text) {
        close();
        return;
      }
      void run("没有改成", async () => {
        const written = await ctx.api.entryUpdate(id, next);
        ctx.say("已改好这一条。");
        editing = false;
        options.onUpdated(written.id);
      });
    });
    return [form];
  };

  function draw(): void {
    redraw(container, editing ? drawEditor() : drawButtons());
  }

  draw();
  return container;
}

/** 列表里的一条：左边是原文，右边是日期；下面是来历与标记。 */
export interface EntryRow {
  id: string;
  text: string;
  since_ms: number;
  by_owner: boolean;
  muted: boolean;
  item: MemoryItem | null;
}

export function rowOf(item: MemoryItem): EntryRow {
  return { id: item.id, text: item.text, since_ms: item.since_ms, by_owner: item.by_owner, muted: item.muted, item };
}

const ROW_EXCERPT = 96;

/** 有条目列表的几页：选中一条，便笺上是全文、动作与来历。 */
export abstract class EntryView<T> extends BaseView<T> {
  readonly #details = new Map<string, DetailState>();
  /** 便笺重画时动作还是同一组：写到一半的字不会丢。 */
  #actions: { key: string; element: HTMLElement } | null = null;

  /** 眼前读到的条目里的一条。 */
  protected abstract find(id: string): EntryRow | null;

  /** 写过之后重读这一页；`id` 是接下来选中的那一条。 */
  protected abstract reread(id: string | null): Promise<void>;

  /** 被抹除那一条的邻居：焦点交给它。 */
  protected abstract neighbour(id: string): string | undefined;

  protected override arrived(): void {
    this.#details.clear();
    if (this.selected !== null) this.opened(this.selected);
  }

  protected override opened(id: string): void {
    this.loadDetail(id);
  }

  protected detailOf(id: string): MemoryDetail | null {
    const state = this.#details.get(id);
    return typeof state === "object" ? state : null;
  }

  protected loadDetail(id: string): void {
    if (this.#details.has(id)) return;
    this.#details.set(id, "loading");
    this.drawNote();
    this.ctx.api.memory(id).then(
      (detail) => this.#settle(id, detail),
      // 这一条的来历读不出来不影响它本身：便笺照常显示已经知道的部分。
      (error: unknown) => this.#settle(id, error instanceof SeaError ? "missing" : null),
    );
  }

  #settle(id: string, state: DetailState): void {
    if (state === null) this.#details.delete(id);
    else this.#details.set(id, state);
    if (this.selected === id) this.drawNote();
  }

  protected override describe(id: string): Provenance | null {
    const state = this.#details.get(id) ?? null;
    const detail = this.detailOf(id);
    const known = this.find(id) ?? (detail ? rowOf(detail) : null);
    if (known === null) {
      if (state === "loading") return { title: "正在读取这一条", lead: "" };
      return state === "missing" ? { title: "这一条读不出来", lead: "它可能已经被抹除，或者链接里的编号不对。" } : null;
    }
    const muted = detail?.muted ?? known.muted;
    const item = detail ?? known.item;
    const expired = item !== null && isExpired(item, this.ctx.now());
    return {
      ...entryProvenance({
        text: known.text,
        since_ms: known.since_ms,
        by_owner: detail?.by_owner ?? known.by_owner,
        item: known.item,
        detail: state,
        recent: this.recent,
        now: this.ctx.now(),
      }),
      marks: [
        ...(known.by_owner ? [ownerMark()] : []),
        ...(muted ? [mutedMark()] : []),
        ...(expired ? [stateWord("neutral", "已过期")] : []),
      ],
      actions: this.#actionsFor(known, muted),
    };
  }

  #actionsFor(entry: EntryRow, muted: boolean): HTMLElement {
    const key = `${entry.id}\n${muted}\n${entry.text}`;
    if (this.#actions?.key === key) return this.#actions.element;
    const element = entryActions({
      ctx: this.ctx,
      id: entry.id,
      text: entry.text,
      muted,
      onUpdated: (id) => void this.#wrote("刚刚由你修改", id, "edit"),
      onMuted: () => void this.#wrote("刚刚由你修改", entry.id, "mute"),
      onErased: () => {
        const next = this.neighbour(entry.id);
        // 便笺接着写焦点所在的那一条；窄屏只把焦点交过去，不替人摊开。
        const shown = this.ctx.narrow() ? null : (next ?? null);
        void this.#wrote("刚才那一条已经抹除", shown).then(() => this.focusPick(next));
      },
    });
    this.#actions = { key, element };
    return element;
  }

  async #wrote(recent: string, id: string | null, action?: "edit" | "mute"): Promise<void> {
    this.recent = recent;
    this.#details.clear();
    this.selected = id;
    this.ctx.overviewChanged();
    await this.reread(id);
    if (id === null || this.data === null) return;
    this.loadDetail(id);
    if (action !== undefined) this.#focusAction(id, action);
  }

  #focusAction(id: string, action: string): void {
    const target = Array.from(document.querySelectorAll<HTMLElement>("[data-focus-key]")).find(
      (element) => element.dataset["focusKey"] === `${action}:${id}`,
    );
    target?.focus();
  }

  protected entryList(label: string, entries: readonly EntryRow[]): HTMLElement {
    return h(
      "ul",
      { class: "gleanit-list", "data-roving": true, "aria-label": label },
      ...entries.map((entry) => this.#row(entry)),
    );
  }

  #row(entry: EntryRow): HTMLElement {
    const { item } = entry;
    const muted = this.detailOf(entry.id)?.muted ?? entry.muted;
    const happens = item === null ? null : happensText(item);
    return h(
      "li",
      { class: cls("gleanit-row", this.currentClass(entry.id)), "data-entry": entry.id },
      this.pick(entry.id, h("span", { class: "gleanit-row-text" }, excerpt(entry.text, ROW_EXCERPT))),
      h("time", { class: "gleanit-row-date" }, formatDate(entry.since_ms)),
      h(
        "div",
        { class: "gleanit-row-meta" },
        item === null ? null : h("span", { class: "gleanit-meta" }, sourceLabel(item)),
        happens === null ? null : h("span", { class: "gleanit-meta" }, `发生在 ${happens}`),
        entry.by_owner ? ownerMark() : null,
        muted ? mutedMark() : null,
        item !== null && isExpired(item, this.ctx.now()) ? stateWord("neutral", "已过期") : null,
      ),
    );
  }
}
