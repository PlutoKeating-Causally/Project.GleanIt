// 改动记录：按天分组，每条一行——时间、动作、对象、谁写的；选中后便笺上是完整内容。
import { DaemonUnreachable, SeaError } from "../api/client.js";
import type { AuditItem, AuditPage, MemoryDetail } from "../api/types.js";
import type { Provenance } from "../shell/provenance.js";
import { hrefFor, viewInfo } from "../shell/routes.js";
import { cls, h, redraw, type Child } from "../ui/dom.js";
import { formatClock, formatDate, formatDateTime, formatDayHeading, isoTime } from "../ui/format.js";
import { describeError, situation } from "../ui/situation.js";
import { BaseView, type ViewContext } from "./base.js";
import { actorLabel } from "./entry.js";

const PAGE_SIZE = 50;

/** 写入的种类怎么读出来；不认识的种类原样显示。 */
const KIND_LABEL: Record<string, string> = {
  entry_created: "记下",
  entry_update: "改",
  entry_mute: "不主动提",
  entry_unmute: "恢复主动提",
  entry_erase: "抹除",
  entry_expired: "过期",
  core_change: "核心变化",
  focus_set: "调节",
  device_added: "加入设备",
  device_revoke: "吊销设备",
  import: "导入",
};

export function auditKindLabel(kind: string): string {
  return KIND_LABEL[kind] ?? kind;
}

type EntryState = MemoryDetail | "loading" | "gone";

export class AuditView extends BaseView<AuditPage> {
  #items: AuditItem[] = [];
  #loadingMore = false;
  #failure: string | null = null;
  readonly #entries = new Map<string, EntryState>();

  constructor(ctx: ViewContext) {
    super(ctx, viewInfo("audit"));
  }

  protected fetch(): Promise<AuditPage> {
    return this.ctx.api.audit({ limit: Math.max(PAGE_SIZE, this.#items.length) });
  }

  protected override arrived(): void {
    this.#items = [...(this.data?.items ?? [])];
    this.#failure = null;
    // 那几条往事可能在别的页改过、抹过：完整内容重新读。
    this.#entries.clear();
    if (this.selected !== null) this.opened(this.selected);
  }

  protected render(page: AuditPage): void {
    if (this.#items.length === 0) {
      redraw(this.body, [
        situation({
          kind: "audit-empty",
          tone: "neutral",
          word: "还没有",
          title: "还没有任何写入",
          body: "他记下一件事、你改了一条、他改了自己的底线、设备被吊销，每一次写入都会在这里留下一行：谁，在什么时候，写了什么。",
          steps: [
            { title: "他写下的", text: "从相处里沉淀的往事，经过独立审查才写入。" },
            { title: "你写下的", text: "你在这里改的、抹的、写的每一步。" },
            { title: "系统写下的", text: "导入、过期、设备的加入与吊销。" },
          ],
          link: { label: "看他记得的往事", href: hrefFor("memories") },
        }),
      ]);
      return;
    }

    const now = this.ctx.now();
    const days = new Map<string, AuditItem[]>();
    for (const item of this.#items) {
      const day = formatDate(item.at_ms);
      days.set(day, [...(days.get(day) ?? []), item]);
    }
    const groups = Array.from(days, ([day, items]): Child => {
      const first = items[0];
      return h(
        "section",
        { class: "gleanit-panel-part", "data-day": day },
        h("h2", { class: "gleanit-day" }, first ? formatDayHeading(first.at_ms, now) : day),
        h("ol", { class: "gleanit-list" }, ...items.map((item) => this.#row(item))),
      );
    });

    redraw(this.body, [
      h(
        "div",
        { class: "gleanit-panel" },
        h("div", { "data-role": "audit-timeline", "data-roving": true }, ...groups),
        this.#failure === null
          ? null
          : h("p", { class: "gleanit-field-hint is-amber", "data-role": "audit-error" }, this.#failure),
        page.next_cursor === null
          ? null
          : h(
              "div",
              { class: "gleanit-list-foot" },
              h("span", { class: "gleanit-meta", "data-role": "audit-shown" }, `已显示 ${this.#items.length} 条`),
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
                this.#loadingMore ? "正在读取" : "更早的记录",
              ),
            ),
      ),
    ]);
  }

  #row(item: AuditItem): HTMLElement {
    const key = String(item.seq);
    return h(
      "li",
      { class: cls("gleanit-row is-ledger", this.currentClass(key)), "data-entry": key, "data-actor": item.actor },
      h("time", { class: "gleanit-ledger-time", datetime: isoTime(item.at_ms) }, formatClock(item.at_ms)),
      h("span", { class: "gleanit-ledger-kind" }, auditKindLabel(item.kind)),
      this.pick(key, h("span", { class: "gleanit-row-text" }, item.summary)),
      h("span", { class: "gleanit-ledger-actor" }, actorLabel(item.actor)),
    );
  }

  /** 记录只带一句摘要；它写的那一条的完整内容另外读。 */
  protected override first({ items }: AuditPage): string | null {
    return items[0] ? String(items[0].seq) : null;
  }

  protected override opened(key: string): void {
    const entryId = this.#find(key)?.entry_id ?? null;
    if (entryId === null || this.#entries.has(entryId)) return;
    this.#entries.set(entryId, "loading");
    this.drawNote();
    this.ctx.api.memory(entryId).then(
      (detail) => {
        this.#entries.set(entryId, detail);
        this.drawNote();
      },
      (error: unknown) => {
        if (error instanceof SeaError) this.#entries.set(entryId, "gone");
        else this.#entries.delete(entryId);
        this.drawNote();
      },
    );
  }

  #find(key: string): AuditItem | undefined {
    return this.#items.find((item) => String(item.seq) === key);
  }

  async #loadMore(): Promise<void> {
    const cursor = this.data?.next_cursor ?? null;
    if (cursor === null || this.#loadingMore) return;
    this.#loadingMore = true;
    this.draw();
    try {
      const page = await this.ctx.api.audit({ cursor, limit: PAGE_SIZE });
      const known = new Set(this.#items.map((item) => item.seq));
      this.#items.push(...page.items.filter((item) => !known.has(item.seq)));
      this.data = page;
      this.#failure = null;
      this.ctx.say(`又读出 ${page.items.length} 条更早的记录。`);
    } catch (error) {
      this.#failure = error instanceof DaemonUnreachable ? null : `没有读出来：${describeError(error)}`;
      if (this.#failure !== null) this.ctx.alert(this.#failure);
    }
    this.#loadingMore = false;
    this.draw();
  }

  protected override describe(key: string): Provenance | null {
    const item = this.#find(key);
    if (!item) return null;
    const entry = item.entry_id === null ? null : (this.#entries.get(item.entry_id) ?? null);
    const written = typeof entry === "object" ? entry : null;
    return {
      title: item.summary,
      lead:
        item.entry_id === null
          ? "这一次写入没有落在某一条往事上。"
          : entry === "gone"
            ? "这一次写入落在一条往事上，那一条现在已经不在了。"
            : written === null
              ? "这一次写入落在一条往事上。"
              : "这一次写入落在下面这条往事上。",
      facts: [
        { term: "时间", value: formatDateTime(item.at_ms) },
        { term: "动作", value: auditKindLabel(item.kind) },
        { term: "由", value: actorLabel(item.actor) },
      ],
      ...(written === null
        ? {}
        : {
            list: { label: "它现在的内容", items: [written.text] },
            link: { label: "在往事里看它", href: hrefFor("memories", written.id) },
          }),
      pending: entry === "loading",
    };
  }
}
