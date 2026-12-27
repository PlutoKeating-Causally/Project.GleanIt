// 设置：什么不送出这台机器（先抹掉哪些词、上次送出去的原样），匿名反馈，和版本。
import { DaemonUnreachable, SeaError } from "../api/client.js";
import type { PrivateTerms, SentView } from "../api/types.js";
import { viewInfo } from "../shell/routes.js";
import { h, redraw } from "../ui/dom.js";
import { feedbackSection } from "../ui/feedback.js";
import { formatAgo } from "../ui/format.js";
import { panel, panelBody } from "../ui/panel.js";
import { describeError } from "../ui/situation.js";
import { writer } from "../ui/writer.js";
import { BaseView, type ViewContext } from "./base.js";

interface Failed {
  failure: string;
}

/** 两段各读各的：一段没读出来，写明原因，另一段和反馈照常用。 */
interface Data {
  terms: PrivateTerms["terms"] | Failed;
  sent: SentView["last"] | Failed;
}

const failed = (part: Data[keyof Data]): part is Failed => part !== null && "failure" in part;

function settle<R, V>(result: PromiseSettledResult<R>, value: (read: R) => V): V | Failed {
  if (result.status === "fulfilled") return value(result.value);
  const { reason } = result;
  // 联系不上、接口还不认识：整页一起说明。
  if (reason instanceof DaemonUnreachable || (reason instanceof SeaError && reason.notReady)) throw reason;
  return { failure: `没有读出来：${describeError(reason)}` };
}

export class SettingsView extends BaseView<Data> {
  readonly #feedback: HTMLElement;
  #sentOpen = false;
  #dropFailure: string | null = null;
  /** 一直留着：别处重绘时，写到一半的词还在。 */
  #writer: HTMLElement;

  constructor(ctx: ViewContext) {
    super(ctx, viewInfo("settings"));
    this.#feedback = feedbackSection(ctx, ctx.feedback);
    this.#writer = this.#newWriter();
  }

  protected async fetch(): Promise<Data> {
    const [terms, sent] = await Promise.allSettled([this.ctx.api.privateTerms(), this.ctx.api.sent()]);
    return { terms: settle(terms, (read) => read.terms), sent: settle(sent, (read) => read.last) };
  }

  #newWriter(): HTMLElement {
    return writer({
      ctx: this.ctx,
      role: "private-writer",
      label: "一个词，例如公司名、项目代号、街道名",
      submit: "加上",
      rows: 1,
      whenEmpty: "写一个词再点。",
      save: async (text) => {
        await this.#setTerm(text, true);
        this.#writer = this.#newWriter();
        this.draw();
        this.ctx.say("加上了。");
      },
    });
  }

  async #setTerm(text: string, keep: boolean): Promise<void> {
    const { terms } = await this.ctx.api.privateTermSet(text, keep);
    this.#dropFailure = null;
    if (this.data) this.data = { ...this.data, terms };
  }

  protected render({ terms, sent }: Data): void {
    const version = this.ctx.feedback.app?.() ?? null;
    redraw(this.body, [
      h(
        "div",
        { class: "gleanit-pair" },
        h("div", { class: "gleanit-stack" }, this.#private(terms), this.#sent(sent)),
        h(
          "div",
          { class: "gleanit-stack" },
          // 同一张表单一直留着：这一页重读时，写到一半的字还在。
          this.#feedback,
          version === null
            ? null
            : panel({ key: "version", title: "版本", aside: h("span", { class: "gleanit-meta", dir: "ltr" }, version) }),
        ),
      ),
    ]);
  }

  #retry(part: Failed, role: string): HTMLElement {
    return h(
      "p",
      { class: "gleanit-sentence", "data-role": role },
      h("span", { class: "gleanit-field-hint is-amber" }, part.failure),
      h(
        "button",
        { type: "button", class: "gleanit-btn-text", "data-focus-key": role, onclick: () => void this.reload() },
        "重试",
      ),
    );
  }

  #terms(terms: readonly string[]): HTMLElement | null {
    if (terms.length === 0) return null;
    return h(
      "ul",
      { class: "gleanit-words", "data-role": "private-terms" },
      ...terms.map((term) =>
        h(
          "li",
          null,
          h("span", null, term),
          this.ctx.guard(
            h(
              "button",
              {
                type: "button",
                class: "gleanit-btn-text",
                "aria-label": `去掉「${term}」`,
                "data-drop-term": term,
                "data-focus-key": `drop:${term}`,
                onclick: () => void this.#dropTerm(term),
              },
              "去掉",
            ),
          ),
        ),
      ),
    );
  }

  #private(terms: Data["terms"]): HTMLElement {
    return panel(
      {
        key: "private-terms",
        title: "不离开这台机器的词",
        note: "他回想和出去读的时候，你的姓名、电话、邮箱、地址、证件号和密码会先抹掉。还有别的，写在这里。",
      },
      panelBody(
        failed(terms) ? this.#retry(terms, "terms-failed") : this.#terms(terms),
        this.#dropFailure === null
          ? null
          : h("p", { class: "gleanit-field-hint is-amber", "data-role": "drop-error" }, this.#dropFailure),
        this.#writer,
      ),
    );
  }

  async #dropTerm(term: string): Promise<void> {
    try {
      await this.#setTerm(term, false);
      this.ctx.say("去掉了。");
    } catch (error) {
      this.#dropFailure = `没有去掉「${term}」：${describeError(error)}`;
      this.ctx.alert(this.#dropFailure);
    }
    this.draw();
  }

  /** 他回想时送给云端模型的：上一次送出去的原样。 */
  #sent(last: Data["sent"]): HTMLElement {
    return panel(
      {
        key: "sent",
        title: "上次送出去的样子",
        note: "他回想时要用云端模型。认得出你的部分先换成代号，回来再换回原字；你提到的别人的名字不会。密码一类始终不送。",
      },
      failed(last)
        ? panelBody(this.#retry(last, "sent-failed"))
        : panelBody(
        last === null
          ? h("p", { class: "gleanit-meta" }, "还没有送出去过。")
          : h(
              "button",
              {
                type: "button",
                class: "gleanit-btn-outline is-compact",
                "data-role": "sent-open",
                "data-focus-key": "sent-open",
                "aria-expanded": this.#sentOpen,
                onclick: () => {
                  this.#sentOpen = !this.#sentOpen;
                  this.draw();
                },
              },
              this.#sentOpen ? "收起" : `看原文（${formatAgo(last.at_ms, this.ctx.now())}）`,
            ),
        last !== null && this.#sentOpen
          ? h("pre", { class: "gleanit-sent", "data-role": "sent-text", tabindex: "0" }, last.text)
          : null,
      ),
    );
  }
}
