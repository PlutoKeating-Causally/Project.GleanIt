// 小页的共同骨架：墙纸上的页首（名字、一句话、状态词、同一标签下的小页）与纸上的正文。
// 读取的四种结局在这里统一处理：读出来、联系不上、接口未就绪、读取失败。
// 选中一条也在这里：一页最多选中一条，它的全文、动作与来历写在便笺上。
import { DaemonUnreachable, SeaError, type SeaApi } from "../api/client.js";
import type { SeaOverview } from "../api/types.js";
import type { Provenance } from "../shell/provenance.js";
import type { ViewInfo } from "../shell/routes.js";
import type { ConfirmRequest } from "../ui/dialog.js";
import type { FeedbackOptions } from "../ui/feedback.js";
import { byData, h, type Child } from "../ui/dom.js";
import { failedSituation, notReadySituation, unreachableSituation } from "../ui/situation.js";

/** 可以被「写动作不可用」统一停用的控件。 */
export type WriteControl = HTMLButtonElement | HTMLInputElement | HTMLTextAreaElement;

export interface ViewContext {
  readonly api: SeaApi;
  now(): number;
  /** 当前是否窄屏（≤ 900px）。 */
  narrow(): boolean;
  /**
   * 登记一个写控件：守护进程联系不上时它会被停用。
   * @param blocked 视图自己的停用理由（例如还有没填完的内容）。
   */
  guard<T extends WriteControl>(control: T, blocked?: boolean): T;
  /** 更新便笺。`anchor` 是选中条目所在的元素。 */
  provenance(content: Provenance, anchor?: HTMLElement | null): void;
  /** 读屏播报：成功。 */
  say(message: string): void;
  /** 读屏播报：失败。 */
  alert(message: string): void;
  confirm(request: ConfirmRequest): Promise<boolean>;
  /** 读总览并刷新标签旁的信号。 */
  loadOverview(): Promise<SeaOverview>;
  /** 一次写入之后：标签旁的信号可能变了。 */
  overviewChanged(): void;
  readonly feedback: FeedbackOptions;
}

export interface View {
  readonly info: ViewInfo;
  readonly element: HTMLElement;
  /** 同一标签下的小页入口放在这里。 */
  readonly subnav: HTMLElement;
  /** 便笺放在这里；没有便笺的页是 null。 */
  readonly noteHome: HTMLElement | null;
  /** 进入这一页：读取并呈现。 */
  show(param: string | null): Promise<void>;
  /** 重新连上守护进程之后：留在原处重读。 */
  reload(): Promise<void>;
  /** 把焦点交给这一页的标题。 */
  focusHeading(): void;
}

export abstract class BaseView<T> implements View {
  readonly info: ViewInfo;
  readonly element: HTMLElement;
  readonly subnav: HTMLElement;
  readonly noteHome: HTMLElement | null;
  protected readonly ctx: ViewContext;
  protected readonly body: HTMLElement;
  protected data: T | null = null;
  protected param: string | null = null;
  /** 选中的那一条，等于它的 `data-entry`。 */
  protected selected: string | null = null;
  /** 写操作刚刚成功时便笺上的那一行。 */
  protected recent: string | null = null;
  readonly #head: HTMLElement;
  readonly #stateSlot: HTMLElement;
  #generation = 0;
  #met = false;

  constructor(ctx: ViewContext, info: ViewInfo) {
    this.ctx = ctx;
    this.info = info;
    this.#stateSlot = h("div", { class: "gleanit-view-state", "data-role": "view-state" });
    this.#head = h("header", { class: "gleanit-view-head" });
    this.subnav = h("div", { class: "gleanit-view-sub" });
    this.body = h("div", { class: "gleanit-view-body", "data-role": "view-body" });
    const columns = h("div", { class: "gleanit-view-columns" }, this.body);
    this.element = h(
      "div",
      { class: "gleanit-view", "data-view": info.key, "data-note": info.sentence !== "" },
      h("div", { class: "gleanit-view-top" }, this.#head, this.subnav),
      columns,
    );
    this.noteHome = info.sentence === "" ? null : columns;
    this.setHead(null);
  }

  async show(param: string | null): Promise<void> {
    this.param = param;
    this.#generation += 1;
    const generation = this.#generation;
    if (this.data === null) this.#renderWaiting();
    this.element.setAttribute("aria-busy", "true");
    try {
      const data = await this.fetch();
      if (generation !== this.#generation) return;
      this.data = data;
      this.element.removeAttribute("aria-busy");
      this.element.dataset["state"] = "ready";
      this.arrived();
      // 右边的便笺一进来就有内容；窄屏下它会把列表顶开，等人自己点。
      const first = this.#met || this.selected !== null || this.ctx.narrow() ? null : this.first(data);
      this.#met = true;
      if (first !== null) this.selected = first;
      this.draw();
      if (first !== null) this.opened(first);
    } catch (error) {
      if (generation !== this.#generation) return;
      this.element.removeAttribute("aria-busy");
      this.#renderFailure(error);
    }
  }

  focusHeading(): void {
    this.element.querySelector<HTMLElement>("h1")?.focus();
  }

  protected abstract fetch(): Promise<T>;

  /** 用 `this.data` 画出正文。 */
  protected abstract render(data: T): void;

  /** 第一次进来时便笺上写哪一条。 */
  protected first(_data: T): string | null {
    return null;
  }

  /** 刚读出来、还没画之前。 */
  protected arrived(): void {}

  /** 选中的那一条写什么；它已经不在了就回答 null。 */
  protected describe(_key: string): Provenance | null {
    return null;
  }

  /** 没有选中时，便笺上除了那句话还写什么。 */
  protected idle(): Omit<Provenance, "lead" | "title"> {
    return {};
  }

  /** 刚选中一条：要另外读的东西在这里读。 */
  protected opened(_key: string): void {}

  protected draw(): void {
    if (this.data === null) return;
    // 窄屏下便笺长在条目里面，跟着正文一起重画：画完把焦点还给同一个控件。
    const active = document.activeElement;
    const key = active instanceof HTMLElement && this.element.contains(active) ? active.dataset["focusKey"] : undefined;
    this.render(this.data);
    this.drawNote();
    if (key !== undefined && !this.element.contains(document.activeElement)) {
      byData(this.element, "focus-key", key)?.focus();
    }
  }

  protected drawNote(): void {
    const content = this.selected === null ? null : this.describe(this.selected);
    if (content === null || this.selected === null) {
      this.selected = null;
      this.ctx.provenance({ lead: this.info.sentence, recent: this.recent, ...this.idle() });
      return;
    }
    this.ctx.provenance({ recent: this.recent, ...content }, byData(this.body, "entry", this.selected));
  }

  protected select(key: string): void {
    this.recent = null;
    this.selected = this.selected === key ? null : key;
    this.draw();
    if (this.selected !== null) this.opened(this.selected);
  }

  /** 条目上那个可以点的部分：点它就选中整条。 */
  protected pick(key: string, ...children: Child[]): HTMLButtonElement {
    return h(
      "button",
      {
        type: "button",
        class: "gleanit-pick",
        "aria-current": this.selected === key ? "true" : null,
        "data-focus-key": `pick:${key}`,
        onclick: () => this.select(key),
      },
      ...children,
    );
  }

  /** 选中的那一条要画得不一样。 */
  protected currentClass(key: string): string | null {
    return this.selected === key ? "is-current" : null;
  }

  protected focusPick(key: string | undefined): void {
    const target = key === undefined ? null : byData(this.body, "focus-key", `pick:${key}`);
    if (target) target.focus();
    else this.focusHeading();
  }

  /** 页首右边的状态词。 */
  protected setState(node: Node | null): void {
    this.#stateSlot.replaceChildren(...(node ? [node] : []));
  }

  /** 页首：缺省是这一页的名字与一句话；总览读出来之后换成他的名字。 */
  protected setHead(custom: Node | null): void {
    this.#head.replaceChildren(
      custom ??
        h(
          "div",
          { class: "gleanit-view-heading" },
          h("h1", { class: "gleanit-view-title", tabindex: "-1", "data-role": "view-title" }, this.info.label),
          h("p", { class: "gleanit-view-lead" }, this.info.lead),
        ),
      this.#stateSlot,
    );
  }

  /** 就地重读：选中的、翻过的页和写到一半的字都留着。 */
  reload(): Promise<void> {
    return this.show(this.param);
  }

  #renderWaiting(): void {
    this.setHead(null);
    this.element.dataset["state"] = "waiting";
    this.body.replaceChildren(h("p", { class: "gleanit-meta", role: "status" }, "正在读取"));
    this.drawNote();
  }

  #renderFailure(error: unknown): void {
    if (error instanceof DaemonUnreachable && this.data !== null) {
      // 联系不上时整页保留上一次的内容；骨架负责状态词，并停用写动作。
      this.drawNote();
      return;
    }
    this.data = null;
    this.selected = null;
    this.setHead(null);
    this.setState(null);
    const retry = (): void => void this.reload();
    if (error instanceof DaemonUnreachable) {
      this.element.dataset["state"] = "unreachable";
      this.body.replaceChildren(unreachableSituation(retry));
    } else if (error instanceof SeaError && error.notReady) {
      this.element.dataset["state"] = "not-ready";
      this.body.replaceChildren(notReadySituation(error, retry));
    } else {
      this.element.dataset["state"] = "failed";
      this.body.replaceChildren(failedSituation(error, retry));
    }
    this.drawNote();
  }
}
