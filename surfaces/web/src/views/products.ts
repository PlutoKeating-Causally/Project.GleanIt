// 你的产品：SayIt、JellIt 各一张纸——接没接上、下一步点哪里；接上以后，交回去的是哪几条也写在同一张纸上。
import type { AccessCategory, Giving, HostView, ProductAct, ProductRow, ProductsView as ProductsPayload } from "../api/types.js";
import { viewInfo } from "../shell/routes.js";
import { h, redraw } from "../ui/dom.js";
import { stateWord } from "../ui/marks.js";
import { panel, panelBody } from "../ui/panel.js";
import { describeError } from "../ui/situation.js";
import { accessSwitches, setAccess } from "./access.js";
import { BaseView, type ViewContext } from "./base.js";

interface Data extends ProductsPayload {
  hosts: HostView[];
}

/** 按了就要去浏览器里同意的几个。 */
const CONSENTS: readonly ProductAct[] = ["login", "connect", "renew", "disconnect"];
const POLL_MS = 2_000;

export class ProductsView extends BaseView<Data> {
  #accessFailure: { host: string; text: string } | null = null;
  #problem: { product: string; text: string } | null = null;
  #poll: ReturnType<typeof setTimeout> | null = null;

  constructor(ctx: ViewContext) {
    super(ctx, viewInfo("products"));
  }

  protected async fetch(): Promise<Data> {
    const [{ hosts }, products] = await Promise.all([this.ctx.api.hosts(), this.ctx.api.products()]);
    return { ...products, hosts };
  }

  protected render(data: Data): void {
    this.#watch(data);
    redraw(this.body, [
      h("div", { class: "gleanit-pair", "data-role": "products" }, ...data.products.map((row) => this.#product(row, data.hosts))),
    ]);
  }

  #product(row: ProductRow, hosts: readonly HostView[]): HTMLElement {
    const problem = this.#problem?.product === row.product ? this.#problem.text : row.problem;
    const tone = row.connected ? "ice" : row.state === "没接" ? "neutral" : "amber";
    const back = hosts.find((host) => host.giving?.product === row.product);
    const card = panel(
      { key: `product-${row.product}`, title: row.name, note: row.note, aside: stateWord(tone, row.state) },
      panelBody(
        row.code === null
          ? null
          : h(
              "output",
              { class: "gleanit-code", dir: "ltr", "data-role": "product-code" },
              row.code.replace(/(\d{3})(?=\d)/u, "$1 "),
            ),
        problem === null ? null : h("p", { class: "gleanit-field-hint is-amber", "data-role": "product-problem" }, problem),
        h(
          "div",
          { class: "gleanit-actions" },
          ...row.buttons.map(({ act, label, url }) =>
            act === "open"
              ? h("a", { class: "gleanit-btn-outline is-compact", href: url ?? "", target: "_blank", rel: "noopener", "data-act": act }, label)
              : this.ctx.guard(
                  h(
                    "button",
                    {
                      type: "button",
                      class: "gleanit-btn-outline is-compact",
                      "data-act": act,
                      "data-focus-key": `product:${row.product}:${act}`,
                      onclick: () => void this.#act(row, act),
                    },
                    label,
                  ),
                ),
          ),
        ),
      ),
      back?.giving ? this.#giving(back, back.giving) : null,
    );
    card.dataset["product"] = row.product;
    card.dataset["connected"] = String(row.connected);
    return card;
  }

  /** 会交回去的每一条原文，和还差的那一步。 */
  #giving(host: HostView, giving: Giving): HTMLElement {
    const items = giving.items.filter((item) => !item.refused);
    return h(
      "div",
      { class: "gleanit-panel-part gleanit-panel-body", "data-role": "host-giving", "data-host": host.host },
      h("h3", { class: "gleanit-panel-title is-minor" }, "交回去的"),
      giving.paired
        ? null
        : h(
            "p",
            { class: "gleanit-sentence", "data-role": "giving-pair" },
            stateWord("amber", giving.stopped ? `${host.name} 换过钥匙，要重新接一下` : "还差一步"),
            "核对过六位数才开始送。",
          ),
      giving.paused ? h("p", { class: "gleanit-meta" }, `你在 ${host.name} 里停用了，现在什么都不送。`) : null,
      accessSwitches(
        this.ctx,
        host,
        (key, allowed, label) => this.#setAccess(host, key, allowed, label),
        this.#accessFailure?.host === host.host ? this.#accessFailure.text : null,
      ),
      h(
        "p",
        { class: "gleanit-meta" },
        items.length === 0
          ? "照现在的开关，没有要交回的。"
          : `照现在的开关，会交回这 ${items.length} 条。送之前在本机封好，只有你的 ${host.name} 设备打得开。`,
      ),
      items.length === 0
        ? null
        : h("ul", { class: "gleanit-bullets", "data-role": "giving-items" }, ...items.map((item) => h("li", null, item.text))),
      giving.refused > 0 ? h("p", { class: "gleanit-meta" }, `你在 ${host.name} 里删过的不再送。`) : null,
    );
  }

  async #setAccess(host: HostView, key: AccessCategory, allowed: boolean, label: string): Promise<void> {
    const result = await setAccess(this.ctx, host, key, allowed, label);
    this.#accessFailure = "failure" in result ? { host: host.host, text: result.failure } : null;
    if ("hosts" in result && this.data) this.data = { ...this.data, hosts: result.hosts };
    this.draw();
  }

  async #act(row: ProductRow, act: ProductAct): Promise<void> {
    // 先在点的当下开好一页，再填地址：等答复回来才开，浏览器会当成弹窗拦下。
    const tab = CONSENTS.includes(act) ? window.open("", "_blank") : null;
    if (tab) tab.opener = null;
    try {
      const view = await this.ctx.api.productAct(row.product, act, row.code);
      if (view.open !== null && tab) tab.location.href = view.open;
      else tab?.close();
      this.#problem = null;
      this.#take(view);
      const now = view.products.find((item) => item.product === row.product);
      if (now) this.ctx.say(`${now.name}：${now.state}。${now.note}`);
    } catch (error) {
      tab?.close();
      this.#problem = { product: row.product, text: describeError(error) };
      this.ctx.alert(this.#problem.text);
      this.draw();
    }
  }

  #take(view: ProductsPayload): void {
    if (!this.data) return;
    this.data = { ...this.data, ...view };
    this.draw();
  }

  /** 在等你同意、等你核对的时候，隔两秒看一次；离开这一页就停。 */
  #watch(data: Data): void {
    if (this.#poll !== null) clearTimeout(this.#poll);
    this.#poll = null;
    if (!data.products.some((row) => row.waiting)) return;
    this.#poll = setTimeout(() => {
      this.#poll = null;
      if (!this.element.isConnected) return;
      const before = JSON.stringify(this.data?.products);
      this.ctx.api.products().then(
        (view) => {
          if (!this.data) return;
          if (JSON.stringify(view.products) === before) this.#watch(this.data);
          else if (view.products.some((row) => row.waiting)) this.#take(view);
          else this.reload();
        },
        () => {
          if (this.data) this.#watch(this.data);
        },
      );
    }, POLL_MS);
  }
}
