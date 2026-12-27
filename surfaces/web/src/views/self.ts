// 他是谁：名字与自述（自述可以改），核心价值，性情，和他给自己立的底线。
import type { Baseline, IdentityItem, SeaSelf } from "../api/types.js";
import type { Provenance } from "../shell/provenance.js";
import { hrefFor, viewInfo } from "../shell/routes.js";
import { cls, h, redraw, type Child } from "../ui/dom.js";
import { formatDate, ordinal } from "../ui/format.js";
import { count, panel, panelBody } from "../ui/panel.js";
import { prose } from "../ui/prose.js";
import { situation } from "../ui/situation.js";
import { writer } from "../ui/writer.js";
import { BaseView, type ViewContext } from "./base.js";

interface Data {
  self: SeaSelf;
  baseline: Baseline;
}

/** 自述与名字的编号。 */
const ABOUT_ID = "soul";
const NAME_ID = "name";
/** 自述超过这么长就先收着。 */
const ABOUT_FOLD = 220;

export class SelfView extends BaseView<Data> {
  #editing: HTMLElement | null = null;
  #unfolded = false;

  constructor(ctx: ViewContext) {
    super(ctx, viewInfo("self"));
  }

  protected async fetch(): Promise<Data> {
    const [self, baseline] = await Promise.all([this.ctx.api.self(), this.ctx.api.baseline()]);
    return { self, baseline };
  }

  protected render({ self, baseline }: Data): void {
    const unformed =
      self.identity.length === 0 && self.core_values.length === 0 && self.temperament.length === 0;
    redraw(this.body, [
      unformed
        ? situation({
            kind: "self-empty",
            tone: "neutral",
            word: "还没有成形",
            title: "他还没有长出自己的样子",
            body: "核心价值和性情不是填出来的。同一件事在多次相处里反复出现，经过冷却，才会沉淀成他的一部分。",
            steps: [
              { title: "接上编程工具", text: "在终端运行 glit connect，他会住进你已经在用的工具。" },
              { title: "照常相处", text: "不用专门教他。聊过的事他会自己收好。" },
              { title: "回来看", text: "他的核心每变一次，这里就多一条，并写明来处。" },
            ],
            link: { label: "看编程工具接上没有", href: hrefFor("hosts") },
          })
        : this.#identity(self.identity),
      unformed ? null : this.#core(self),
      this.#directives(baseline),
    ]);
  }

  /** 名字、自述：每条点开能看来历；自述可以改，改了他下次开场会知道。 */
  #identity(items: readonly IdentityItem[]): HTMLElement {
    const name = items.find((item) => item.id === NAME_ID);
    const about = items.find((item) => item.id === ABOUT_ID);
    const others = items.filter((item) => item.id !== NAME_ID && item.id !== ABOUT_ID);
    const long = about !== undefined && about.text.length > ABOUT_FOLD;
    return h(
      "section",
      { class: "gleanit-panel", "data-section": "identity", "aria-label": "名字与自述" },
      h(
        "div",
        { class: "gleanit-panel-body", "data-role": "identity" },
        name
          ? h(
              "p",
              { class: cls("gleanit-self-name", this.currentClass(name.id)), "data-entry": name.id },
              this.pick(name.id, name.text),
            )
          : null,
        this.#editing ??
          (about
            ? h(
                "div",
                {
                  class: cls("gleanit-self-about", long && !this.#unfolded && "is-folded", this.currentClass(about.id)),
                  "data-entry": about.id,
                },
                prose(about.text),
              )
            : null),
        this.#editing
          ? null
          : h(
              "div",
              { class: "gleanit-actions" },
              long
                ? h(
                    "button",
                    {
                      type: "button",
                      class: "gleanit-btn-outline is-compact",
                      "aria-expanded": this.#unfolded,
                      "data-action": "about-unfold",
                      "data-focus-key": "about-unfold",
                      onclick: () => {
                        this.#unfolded = !this.#unfolded;
                        this.draw();
                      },
                    },
                    this.#unfolded ? "收起" : "看全文",
                  )
                : null,
              this.ctx.guard(
                h(
                  "button",
                  {
                    type: "button",
                    class: "gleanit-btn-outline is-compact",
                    "data-action": "about-edit",
                    "data-focus-key": "about-edit",
                    onclick: () => this.#editAbout(about?.text ?? ""),
                  },
                  about ? "改自述" : "写一段自述",
                ),
              ),
              about
                ? h(
                    "button",
                    {
                      type: "button",
                      class: "gleanit-btn-outline is-compact",
                      "aria-pressed": this.selected === about.id,
                      "data-focus-key": `pick:${about.id}`,
                      onclick: () => this.select(about.id),
                    },
                    "从哪里来",
                  )
                : null,
            ),
      ),
      ...others.map((item) =>
        h(
          "div",
          { class: cls("gleanit-row", this.currentClass(item.id)), "data-entry": item.id },
          this.pick(item.id, h("span", { class: "gleanit-row-text" }, item.text)),
          h("span", { class: "gleanit-row-date" }, item.label),
        ),
      ),
    );
  }

  #editAbout(current: string): void {
    const done = (): void => {
      this.#editing = null;
      this.draw();
      this.body.querySelector<HTMLElement>('[data-action="about-edit"]')?.focus();
    };
    this.#editing = writer({
      ctx: this.ctx,
      role: "about-writer",
      label: "他的自述，用他的口吻写。旧的一版留在记录里，他下次开场会知道你改过。",
      submit: "保存",
      initial: current,
      rows: 14,
      whenEmpty: "自述不能是空的。",
      cancel: done,
      save: async (text) => {
        const self = await this.ctx.api.selfWrite(text);
        if (this.data) this.data = { ...this.data, self };
        this.selected = ABOUT_ID;
        this.recent = "刚刚由你修改";
        this.ctx.say("已改好他的自述。");
        done();
      },
    });
    this.draw();
    this.body.querySelector<HTMLTextAreaElement>('[data-role="about-writer-text"]')?.focus();
  }

  /** 核心价值在前，字大一级；性情跟在后面，在同一张纸上。 */
  #core(self: SeaSelf): HTMLElement {
    const values = self.core_values;
    return panel(
      {
        key: "core",
        title: "核心价值",
        note: "一次施压改不了它；只有反复出现的证据可以。",
        aside: count(`${values.length} 条`),
      },
      values.length === 0
        ? panelBody(
            situation({
              kind: "core-empty",
              tone: "neutral",
              word: "还没有",
              title: "他的核心还没有成形",
              body: "同一件事在多次相处里反复出现，经过冷却，才会升为核心。这个过程不需要你批准，但每一次都会告诉你。",
              compact: true,
              headingLevel: 3,
            }),
          )
        : h(
            "ol",
            { class: "gleanit-list is-major", "data-role": "core-values", "data-roving": true },
            ...values.map((value) => this.#statement(value.id, value.statement, value.since_ms)),
          ),
      self.temperament.length === 0
        ? null
        : h(
            "div",
            { class: "gleanit-panel-part" },
            h(
              "header",
              { class: "gleanit-panel-head is-minor" },
              h(
                "div",
                null,
                h("h3", { class: "gleanit-panel-title" }, "性情"),
                h("p", { class: "gleanit-panel-note" }, "他说话和做事的习惯，比核心更容易变。"),
              ),
              count(`${self.temperament.length} 条`),
            ),
            h(
              "ul",
              { class: "gleanit-list", "data-role": "temperament", "data-roving": true },
              ...self.temperament.map((item) => this.#statement(item.id, item.statement, item.since_ms)),
            ),
          ),
    );
  }

  #statement(id: string, text: string, since: number): HTMLElement {
    return h(
      "li",
      { class: cls("gleanit-row", this.currentClass(id)), "data-entry": id },
      this.pick(id, h("span", { class: "gleanit-row-text" }, text)),
      h("time", { class: "gleanit-row-date" }, formatDate(since)),
    );
  }

  #directives(baseline: Baseline): HTMLElement {
    const { directives, deployment } = baseline;
    const own: Child =
      directives.length === 0
        ? panelBody(
            situation({
              kind: "baseline-empty",
              tone: "neutral",
              word: "还没有",
              title: "他还没有立下底线",
              body: "底线是他无论如何不做的几件事，由他自己想、自己写。你有想法，聊天时跟他说，听不听由他。",
              compact: true,
              headingLevel: 3,
            }),
          )
        : h(
            "ol",
            { class: "gleanit-list", "data-role": "directives", "data-roving": true },
            ...directives.map((item, index) =>
              h(
                "li",
                { class: cls("gleanit-row is-numbered", this.currentClass(item.id)), "data-entry": item.id },
                h("span", { class: "gleanit-row-no", "aria-hidden": "true" }, ordinal(index)),
                this.pick(item.id, h("span", { class: "gleanit-row-text is-strong" }, item.title)),
                h("p", { class: "gleanit-row-sub" }, item.text),
              ),
            ),
          );
    return panel(
      {
        key: "directives",
        title: "底线",
        note: "他无论如何不做的几件事，由他自己写。每次打开编程工具都先带上。",
        aside: count(`${directives.length} 条`),
      },
      own,
      deployment.length === 0
        ? null
        : h(
            "div",
            { class: "gleanit-panel-part", "data-role": "deployment" },
            h(
              "header",
              { class: "gleanit-panel-head is-minor" },
              h(
                "div",
                null,
                h("h3", { class: "gleanit-panel-title" }, "自带的约束"),
                h("p", { class: "gleanit-panel-note" }, "装好就有的，他也不能改。"),
              ),
            ),
            h(
              "dl",
              { class: "gleanit-pairs" },
              ...deployment.map((item) => h("div", null, h("dt", null, item.title), h("dd", null, item.text))),
            ),
          ),
    );
  }

  protected override first({ self }: Data): string | null {
    return self.core_values[0]?.id ?? null;
  }

  protected override describe(id: string): Provenance | null {
    if (!this.data) return null;
    const { self, baseline } = this.data;
    const identity = self.identity.find((item) => item.id === id);
    if (identity) {
      return {
        title: identity.id === ABOUT_ID ? identity.label : identity.text,
        lead: identity.id === ABOUT_ID ? "他怎么说自己。他自己会改，你也可以改。" : "名字由他自己取。",
        facts: [
          { term: "来历", value: identity.source.label },
          { term: "自", value: formatDate(identity.since_ms) },
        ],
      };
    }
    const value = self.core_values.find((item) => item.id === id);
    if (value) {
      return {
        title: value.statement,
        lead: value.rationale ?? "他没有写下为什么。",
        facts: [
          { term: "来历", value: value.source.label },
          { term: "自", value: formatDate(value.since_ms) },
          { term: "证据", value: `${value.evidence_count} 次相处` },
        ],
        events: {
          label: "它的变化",
          items: self.changes
            .filter((change) => change.target_id === value.id)
            .map((change) => ({ at_ms: change.at_ms, text: change.summary })),
        },
      };
    }
    const temper = self.temperament.find((item) => item.id === id);
    if (temper) {
      return {
        title: temper.statement,
        lead: "性情跟着相处慢慢变，不需要证据链。",
        facts: [
          { term: "来历", value: temper.source.label },
          { term: "自", value: formatDate(temper.since_ms) },
        ],
      };
    }
    const directive = baseline.directives.find((item) => item.id === id);
    if (!directive) return null;
    return {
      title: directive.title,
      lead: directive.why === "" ? "他自己立下的。" : `他说：${directive.why}`,
      facts: [{ term: "立下", value: formatDate(directive.since_ms) }],
    };
  }
}
