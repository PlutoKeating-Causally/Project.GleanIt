// 你们之间：一起走过的事，可以亲手写一条；和双方都认的承诺。
import type { MemoryItem, Relation, SeaUs } from "../api/types.js";
import type { Provenance } from "../shell/provenance.js";
import { hrefFor, viewInfo } from "../shell/routes.js";
import { cls, h, redraw } from "../ui/dom.js";
import { percent } from "../ui/format.js";
import { count, panel, panelBody } from "../ui/panel.js";
import { situation } from "../ui/situation.js";
import { writer } from "../ui/writer.js";
import type { ViewContext } from "./base.js";
import { EntryView, rowOf, type EntryRow } from "./entry.js";

export class UsView extends EntryView<SeaUs> {
  /** 同一个文本框一直留着：别处重绘时，写到一半的字还在。 */
  #writer: HTMLElement;

  constructor(ctx: ViewContext) {
    super(ctx, viewInfo("us"));
    this.#writer = this.#newWriter();
  }

  #newWriter(): HTMLElement {
    return writer({
      ctx: this.ctx,
      role: "us-writer",
      label: "写一条你们的事",
      submit: "写下",
      whenEmpty: "写一句再点。",
      save: async (text) => {
        const written = await this.ctx.api.entryAdd("us", text);
        this.#writer = this.#newWriter();
        this.recent = "刚刚由你写下";
        this.selected = written.id;
        this.ctx.overviewChanged();
        await this.reread();
        this.loadDetail(written.id);
        this.ctx.say("写下了。");
      },
    });
  }

  protected fetch(): Promise<SeaUs> {
    return this.ctx.api.us();
  }

  protected async reread(): Promise<void> {
    this.data = await this.ctx.api.us();
    this.draw();
  }

  protected find(id: string): EntryRow | null {
    const moment = this.data?.moments.find((item) => item.id === id);
    return moment ? rowOf(moment) : null;
  }

  protected neighbour(id: string): string | undefined {
    const moments: readonly MemoryItem[] = this.data?.moments ?? [];
    const index = moments.findIndex((item) => item.id === id);
    return (moments[index + 1] ?? moments[index - 1])?.id;
  }

  /** 承诺没有自己的编号，用「关系:第几条」指它；它没有别的来历要读。 */
  #commitment(key: string): { relation: Relation; text: string } | null {
    for (const relation of this.data?.relations ?? []) {
      const index = relation.commitments.findIndex((_, at) => `${relation.id}:${at}` === key);
      const text = relation.commitments[index];
      if (text !== undefined) return { relation, text };
    }
    return null;
  }

  protected override first({ moments, relations }: SeaUs): string | null {
    const kept = relations.find((relation) => relation.commitments.length > 0);
    return moments[0]?.id ?? (kept ? `${kept.id}:0` : null);
  }

  protected override opened(key: string): void {
    if (this.#commitment(key) === null) super.opened(key);
  }

  protected override describe(key: string): Provenance | null {
    const found = this.#commitment(key);
    if (found === null) return super.describe(key);
    const { relation, text } = found;
    return {
      title: text,
      lead: `这是他和${relation.peer}之间的承诺。`,
      facts: [{ term: "信任", value: `${percent(relation.trust)} / 100` }],
      list: { label: `他眼里的${relation.peer}`, items: relation.their_model },
    };
  }

  protected render(data: SeaUs): void {
    redraw(this.body, [
      panel(
        {
          key: "moments",
          title: "一起走过的",
          note: "约定、共同经历、你们之间的默契。",
          aside: count(`${data.moments.length} 条`),
        },
        data.moments.length === 0
          ? panelBody(
              h("p", { class: "gleanit-meta", "data-role": "moments-empty" }, "还没有。相处里值得记的他会写下，你也可以先写一条。"),
            )
          : this.entryList("一起走过的", data.moments.map(rowOf)),
        h("div", { class: "gleanit-panel-foot" }, this.#writer),
      ),
      this.#commitments(data.relations.filter((relation) => relation.commitments.length > 0)),
    ]);
  }

  #commitments(relations: readonly Relation[]): HTMLElement {
    const total = relations.reduce((sum, relation) => sum + relation.commitments.length, 0);
    return panel(
      { key: "commitments", title: "共同的承诺", note: "一起定下、双方都认的事。", aside: count(`${total} 条`) },
      relations.length === 0
        ? panelBody(
            situation({
              kind: "commitments-empty",
              tone: "neutral",
              word: "还没有",
              title: "你们还没有共同的承诺",
              body: "在相处里一起定下、双方都认的事会列在这里。",
              compact: true,
              headingLevel: 3,
              link: { label: "先看他眼里的你", href: hrefFor("user") },
            }),
          )
        : h(
            "ul",
            { class: "gleanit-list", "data-roving": true, "data-role": "commitments", "aria-label": "共同的承诺" },
            ...relations.flatMap((relation) =>
              relation.commitments.map((commitment, index) => {
                const key = `${relation.id}:${index}`;
                return h(
                  "li",
                  { class: cls("gleanit-row", this.currentClass(key)), "data-entry": key },
                  this.pick(key, h("span", { class: "gleanit-row-text" }, commitment)),
                  relations.length > 1 ? h("span", { class: "gleanit-row-date" }, `和${relation.peer}`) : null,
                );
              }),
            ),
          ),
    );
  }
}
