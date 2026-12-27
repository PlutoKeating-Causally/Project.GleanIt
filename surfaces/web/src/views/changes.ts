// 最近的变化：他的核心每变一次多一条；选中一条，便笺上是长出它的那几次相处。
import type { SeaSelf, SelfChange } from "../api/types.js";
import type { Provenance } from "../shell/provenance.js";
import { viewInfo } from "../shell/routes.js";
import { cls, h, redraw } from "../ui/dom.js";
import { excerpt, formatDate, formatDateTime, isoTime, spanDays } from "../ui/format.js";
import { stateWord } from "../ui/marks.js";
import { panel, panelBody } from "../ui/panel.js";
import { situation } from "../ui/situation.js";
import { BaseView, type ViewContext } from "./base.js";

export class ChangesView extends BaseView<SeaSelf> {
  constructor(ctx: ViewContext) {
    super(ctx, viewInfo("changes"));
  }

  protected fetch(): Promise<SeaSelf> {
    return this.ctx.api.self();
  }

  #target(change: SelfChange): string | null {
    const data = this.data;
    return (
      data?.core_values.find((value) => value.id === change.target_id)?.statement ??
      data?.temperament.find((item) => item.id === change.target_id)?.statement ??
      data?.identity.find((item) => item.id === change.target_id)?.label ??
      null
    );
  }

  protected render(data: SeaSelf): void {
    const waiting = data.changes.filter((change) => !change.acknowledged).length;
    this.setState(waiting > 0 ? stateWord("amber", `${waiting} 处变化等你看`) : null);
    redraw(this.body, [
      panel(
        { key: "changes", title: "他变了什么", note: "他的变化不需要你批准，但每一次都告诉你。" },
        data.changes.length === 0
          ? panelBody(
              situation({
                kind: "changes-empty",
                tone: "neutral",
                word: "没有变化",
                title: "他最近没有变",
                body: "他的核心每变一次，这里就多一条，并写明是从哪几次相处里长出来的。",
                compact: true,
                headingLevel: 3,
              }),
            )
          : h(
              "ol",
              { class: "gleanit-list", "data-role": "changes", "data-roving": true },
              ...data.changes.map((change) => this.#row(change)),
            ),
      ),
    ]);
  }

  #row(change: SelfChange): HTMLElement {
    const target = this.#target(change);
    return h(
      "li",
      { class: cls("gleanit-row", this.currentClass(change.id)), "data-entry": change.id },
      this.pick(change.id, h("span", { class: "gleanit-row-text" }, change.summary)),
      h("time", { class: "gleanit-row-date", datetime: isoTime(change.at_ms) }, formatDate(change.at_ms)),
      h(
        "div",
        { class: "gleanit-row-meta" },
        h("span", { class: "gleanit-meta" }, evidenceText(change)),
        target === null ? null : h("span", { class: "gleanit-meta" }, `落在「${excerpt(target, 18)}」`),
        change.acknowledged ? null : stateWord("amber", "等你看"),
      ),
    );
  }

  protected override first({ changes }: SeaSelf): string | null {
    return changes[0]?.id ?? null;
  }

  protected override describe(id: string): Provenance | null {
    const change = this.data?.changes.find((item) => item.id === id);
    if (!change) return null;
    const target = this.#target(change);
    return {
      title: change.summary,
      lead: target === null ? "这次变化落在一条已经不在的条目上。" : `这次变化落在「${target}」上。`,
      facts: [
        { term: "时间", value: formatDateTime(change.at_ms) },
        { term: "证据", value: evidenceText(change) },
      ],
      events: {
        label: "长出它的相处",
        items: change.evidence.map((evidence) => ({ at_ms: evidence.at_ms, text: `在 ${evidence.host} 里` })),
      },
    };
  }
}

function evidenceText(change: SelfChange): string {
  const { evidence } = change;
  return evidence.length === 0
    ? "没有附带证据"
    : `${evidence.length} 次相处，跨 ${spanDays(evidence.map((item) => item.at_ms))} 天`;
}
