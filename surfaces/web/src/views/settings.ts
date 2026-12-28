// 设置：上次送出去的原样，匿名反馈，和版本。
import { DaemonUnreachable, SeaError } from "../api/client.js";
import type { SentView } from "../api/types.js";
import { viewInfo } from "../shell/routes.js";
import { h, redraw } from "../ui/dom.js";
import { feedbackSection } from "../ui/feedback.js";
import { formatAgo } from "../ui/format.js";
import { panel, panelBody } from "../ui/panel.js";
import { describeError } from "../ui/situation.js";
import { BaseView, type ViewContext } from "./base.js";

interface Failed {
  failure: string;
}

/** 没读出来时写明原因，反馈和版本照常用。 */
type Data = SentView["last"] | Failed;

const failed = (last: Data): last is Failed => last !== null && "failure" in last;

export class SettingsView extends BaseView<Data> {
  readonly #feedback: HTMLElement;
  #sentOpen = false;

  constructor(ctx: ViewContext) {
    super(ctx, viewInfo("settings"));
    this.#feedback = feedbackSection(ctx, ctx.feedback);
  }

  protected async fetch(): Promise<Data> {
    try {
      return (await this.ctx.api.sent()).last;
    } catch (error) {
      // 联系不上、接口还不认识：整页一起说明。
      if (error instanceof DaemonUnreachable || (error instanceof SeaError && error.notReady)) throw error;
      return { failure: `没有读出来：${describeError(error)}` };
    }
  }

  protected render(last: Data): void {
    const version = this.ctx.feedback.app?.() ?? null;
    redraw(this.body, [
      h(
        "div",
        { class: "gleanit-pair" },
        this.#sent(last),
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

  #retry({ failure }: Failed): HTMLElement {
    return h(
      "p",
      { class: "gleanit-sentence", "data-role": "sent-failed" },
      h("span", { class: "gleanit-field-hint is-amber" }, failure),
      h(
        "button",
        { type: "button", class: "gleanit-btn-text", "data-focus-key": "sent-failed", onclick: () => void this.reload() },
        "重试",
      ),
    );
  }

  /** 他回想时送给编程工具和它的模型的：上一次的原样。 */
  #sent(last: Data): HTMLElement {
    return panel(
      {
        key: "sent",
        title: "上次送出去的样子",
        note: "他回想时要用你接上的编程工具和它的模型，你们说过的话照原样送过去。",
      },
      failed(last)
        ? panelBody(this.#retry(last))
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
