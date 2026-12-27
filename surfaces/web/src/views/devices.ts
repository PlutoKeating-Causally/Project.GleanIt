// 设备：这台设备与同步并排在最上；其余设备按最近在线排序，行末是吊销（需要再次确认）。
import type { Device, DevicesView as DevicesPayload } from "../api/types.js";
import type { Provenance } from "../shell/provenance.js";
import { viewInfo } from "../shell/routes.js";
import { cls, h, redraw } from "../ui/dom.js";
import { formatAgo, formatDate, formatDateTime, hubHost } from "../ui/format.js";
import { stateWord } from "../ui/marks.js";
import { count, panel, panelBody } from "../ui/panel.js";
import { commandBlock, situation } from "../ui/situation.js";
import { BaseView, type ViewContext } from "./base.js";

export class DevicesView extends BaseView<DevicesPayload> {
  constructor(ctx: ViewContext) {
    super(ctx, viewInfo("devices"));
  }

  protected fetch(): Promise<DevicesPayload> {
    return this.ctx.api.devices();
  }

  /** 其余设备：不含这一台，最近在线的在前，从没在线过的在最后。 */
  #others(data: DevicesPayload): Device[] {
    return data.devices
      .filter((device) => device.id !== data.this_device.id)
      .sort((a, b) => (b.last_seen_ms ?? -Infinity) - (a.last_seen_ms ?? -Infinity));
  }

  protected render(data: DevicesPayload): void {
    const { hub, this_device: mine } = data;
    const others = this.#others(data);
    this.setState(
      hub.url === null
        ? stateWord("neutral", "仅本机")
        : hub.connected
          ? stateWord("ice", "已同步")
          : stateWord("amber", "同步不通"),
    );
    redraw(this.body, [
      h(
        "div",
        { class: "gleanit-pair", "data-role": "this-device" },
        h(
          "div",
          { class: cls("gleanit-panel is-pickable", this.currentClass(mine.id)), "data-entry": mine.id },
          h(
            "header",
            { class: "gleanit-panel-head" },
            h(
              "div",
              null,
              h("h2", { class: "gleanit-panel-title" }, this.pick(mine.id, mine.name)),
              h("p", { class: "gleanit-panel-note" }, `${formatDate(mine.added_ms)} 加入`),
            ),
            stateWord("neutral", "这一台"),
          ),
        ),
        panel({
          key: "hub",
          title: "同步",
          note:
            hub.url === null
              ? "没有接，他只在这台设备上。设备丢了，他也就丢了。"
              : hub.connected
                ? `各台设备经 ${hubHost(hub.url)} 找到对方，内容只在设备之间直接传。`
                : `连不上 ${hubHost(hub.url)}。改动先留在本机，连上之后再对账。`,
          aside:
            hub.url === null
              ? stateWord("neutral", "没有接")
              : hub.connected
                ? stateWord("ice", "连着")
                : stateWord("amber", "连不上"),
        }),
      ),
      panel(
        {
          key: "others",
          title: "其余设备",
          note: others.length === 0 ? undefined : "最近在线的在前。",
          aside: others.length === 0 ? null : count(`${others.length} 台`),
        },
        others.length === 0
          ? panelBody(
              situation({
                kind: "devices-only-this",
                tone: "neutral",
                word: "只有这一台",
                title: "他只在这台设备上",
                body: "再加一台设备，他会跟着你走：两边是同一个他，不需要重新介绍。配对时两台设备都要在你手上。",
                compact: true,
                headingLevel: 3,
              }),
              commandBlock("在这台设备的终端开始配对：", "glit pair start"),
            )
          : h(
              "ul",
              { class: "gleanit-list", "data-roving": true, "data-role": "other-devices" },
              ...others.map((device) => this.#row(device)),
            ),
      ),
    ]);
  }

  #row(device: Device): HTMLElement {
    return h(
      "li",
      { class: cls("gleanit-row has-action", this.currentClass(device.id)), "data-entry": device.id },
      h(
        "div",
        null,
        this.pick(device.id, h("span", { class: "gleanit-row-text" }, device.name)),
        h(
          "div",
          { class: "gleanit-row-meta" },
          h(
            "span",
            { class: "gleanit-meta" },
            device.last_seen_ms === null ? "从没在线过" : `最近在线 ${formatAgo(device.last_seen_ms, this.ctx.now())}`,
          ),
        ),
      ),
      h(
        "div",
        { class: "gleanit-actions" },
        this.ctx.guard(
          h(
            "button",
            {
              type: "button",
              class: "gleanit-btn-outline is-compact",
              "data-action": "revoke",
              "data-focus-key": `revoke:${device.id}`,
              "aria-label": `吊销「${device.name}」`,
              onclick: () => this.#revoke(device),
            },
            "吊销",
          ),
        ),
      ),
    );
  }

  #revoke(device: Device): void {
    void this.ctx
      .confirm({
        title: `吊销「${device.name}」？`,
        word: "不可撤回",
        paragraphs: [
          "这台设备会立刻失去读取和同步他的资格，已经同步过去的内容在它下次联网时作废。",
          "吊销之后不能撤回。要再用它，得重新配对。",
        ],
        confirmLabel: "吊销",
        passphrase: this.data?.needs_passphrase
          ? { label: "口令", hint: "你导出备份或配对时设定的那个口令。" }
          : undefined,
        action: async ({ passphrase }) => {
          this.data = await this.ctx.api.deviceRevoke(device.id, passphrase);
        },
      })
      .then((done) => {
        if (!done) return;
        const next = this.data ? (this.#others(this.data)[0]?.id ?? this.data.this_device.id) : null;
        if (this.selected === device.id) this.selected = this.ctx.narrow() ? null : next;
        this.recent = `「${device.name}」已经吊销`;
        this.ctx.say(`已吊销「${device.name}」。`);
        this.ctx.overviewChanged();
        this.draw();
        this.focusPick(this.selected ?? next ?? undefined);
      });
  }

  protected override first(data: DevicesPayload): string | null {
    return this.#others(data)[0]?.id ?? data.this_device.id;
  }

  protected override describe(id: string): Provenance | null {
    const data = this.data;
    if (!data) return null;
    if (id === data.this_device.id) {
      return {
        title: data.this_device.name,
        lead: "你正在用的这一台。它不能在这里吊销自己；要让它退出，在另一台设备上吊销它。",
        facts: [
          { term: "加入", value: formatDateTime(data.this_device.added_ms) },
          { term: "标识", value: id, mono: true },
        ],
      };
    }
    const device = data.devices.find((item) => item.id === id);
    if (!device) return null;
    return {
      title: device.name,
      lead: "这台设备上的他，和你眼前的是同一个。",
      facts: [
        { term: "加入", value: formatDateTime(device.added_ms) },
        { term: "在线", value: device.last_seen_ms === null ? "从没在线过" : formatDateTime(device.last_seen_ms) },
        { term: "标识", value: device.id, mono: true },
      ],
    };
  }
}
