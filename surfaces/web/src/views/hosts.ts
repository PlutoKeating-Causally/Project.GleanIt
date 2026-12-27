// 编程工具：接上的每个一张纸——它看得到哪几类、能不能记，和四项检查；没接上的收在最下面一张纸里。
import type { AccessCategory, HostCheck, HostCheckKey, HostView, HostsView as HostsPayload } from "../api/types.js";
import type { Provenance } from "../shell/provenance.js";
import { viewInfo } from "../shell/routes.js";
import { cls, h, redraw, type Child } from "../ui/dom.js";
import { stateWord } from "../ui/marks.js";
import { panel, panelBody } from "../ui/panel.js";
import { commandBlock, situation } from "../ui/situation.js";
import { accessSwitches, setAccess } from "./access.js";
import { BaseView, type ViewContext } from "./base.js";

interface CheckInfo {
  key: HostCheckKey;
  label: string;
  /** 这一项查的是什么。 */
  meaning: string;
}

/** 四项的顺序固定：先送进去，再收回来，最后看压缩之后还在不在。 */
export const HOST_CHECKS: readonly CheckInfo[] = [
  { key: "core", label: "送核心", meaning: "每次模型调用之前，把他的核心和他的底线送进去。" },
  { key: "recall", label: "送往事", meaning: "把和眼前这件事相关的往事送进去。" },
  { key: "signal", label: "收新事", meaning: "聊完一轮，把新的事收回来。" },
  { key: "compaction", label: "压缩后不丢", meaning: "编程工具压缩上下文之后，他的核心和往事仍然在。" },
];

export class HostsView extends BaseView<HostsPayload> {
  #failure: { host: string; text: string } | null = null;

  constructor(ctx: ViewContext) {
    super(ctx, viewInfo("hosts"));
  }

  protected fetch(): Promise<HostsPayload> {
    return this.ctx.api.hosts();
  }

  protected render(data: HostsPayload): void {
    // 产品交回去的那一份在「你的产品」里，这里只有编程工具。
    const hosts = data.hosts.filter((host) => host.giving === null);
    if (hosts.length === 0) {
      this.setState(stateWord("amber", "还没有接上"));
      redraw(this.body, [
        situation({
          kind: "hosts-empty",
          tone: "amber",
          word: "还没有接上",
          title: "还没有接上任何编程工具",
          body: "编程工具是你已经在用的工具。聊天和思考都在那里；每次开口前把该记得的带进去，聊完再把新的收回来。",
          steps: [
            { title: "装一个编程工具", text: "Claude Code、Codex、OpenCode 都可以。已经在用的那个最好。" },
            { title: "接上一个", text: "在终端运行 glit connect。" },
            { title: "回来看四项", text: "每个编程工具会在这里列出四项检查，逐项写明通不通。" },
          ],
          command: { label: "在终端接上这台机器的编程工具：", text: "glit connect" },
        }),
      ]);
      return;
    }

    const connected = hosts.filter((host) => host.connected);
    // 断开了但你给它定过范围的：开关仍然摆出来，重新接上之前就能收窄。
    const kept = hosts.filter((host) => !host.connected && host.access.origin === "chosen");
    const others = hosts.filter((host) => !host.connected && host.access.origin !== "chosen");
    const failing = connected.flatMap((host) => host.checks).filter((check) => !check.ok).length;
    this.setState(
      connected.length === 0
        ? stateWord("amber", "还没有接上")
        : failing === 0
          ? stateWord("ice", "每一步都通")
          : stateWord("amber", `${failing} 步不通`),
    );
    redraw(this.body, [
      ...connected.map((host) => this.#host(host)),
      ...kept.map((host) => this.#host(host)),
      others.length === 0 ? null : this.#others(others),
      connected.length === 0
        ? null
        : panel(
            { key: "doctor", title: "重新体检", note: "改过编程工具的配置之后，在终端再查一遍。" },
            panelBody(commandBlock("逐个编程工具查这四项：", "glit doctor")),
          ),
    ]);
  }

  #host(host: HostView): HTMLElement {
    const card = panel(
      {
        key: `host-${host.host}`,
        title: host.name,
        aside: h(
          "span",
          { class: "gleanit-panel-aside" },
          host.version === null ? null : h("span", { class: "gleanit-meta", dir: "ltr" }, host.version),
          host.connected ? stateWord("ice", "已接上") : stateWord("neutral", "没接上"),
        ),
      },
      panelBody(
        accessSwitches(
          this.ctx,
          host,
          (key, allowed, label) => this.#setAccess(host, key, allowed, label),
          this.#failure?.host === host.host ? this.#failure.text : null,
        ),
        host.access.origin === "carried_over"
          ? h(
              "p",
              { class: "gleanit-sentence", "data-role": "access-carried" },
              stateWord("amber", "沿用以前的范围"),
              "有这些开关之前它就接上了，所以全开着。",
              this.ctx.guard(
                h(
                  "button",
                  {
                    type: "button",
                    class: "gleanit-btn-text",
                    "data-action": "access-keep",
                    "data-focus-key": `access-keep:${host.host}`,
                    onclick: () => void this.#setAccess(host, null, true, ""),
                  },
                  "就这样",
                ),
              ),
            )
          : null,
      ),
      !host.connected
        ? h(
            "div",
            { class: "gleanit-panel-foot" },
            commandBlock("重新接上之后，照这里的范围来：", "glit connect"),
          )
        : host.checks.length === 0
        ? h(
            "p",
            { class: "gleanit-panel-foot gleanit-meta", "data-role": "host-unlisted" },
            "它自己连上来的，不在 glit connect 的名单里，所以没有检查可看。",
          )
        : h(
            "div",
            { class: "gleanit-checks", "data-role": "host-checks" },
            ...HOST_CHECKS.map((info) => this.#check(host, info)),
          ),
    );
    card.dataset["host"] = host.host;
    card.dataset["connected"] = String(host.connected);
    return card;
  }

  /** 没接上的：原因相同，一行一个，下一步只说一遍。 */
  #others(hosts: readonly HostView[]): HTMLElement {
    return panel(
      { key: "others", title: "还没接上" },
      h(
        "ul",
        { class: "gleanit-list" },
        ...hosts.map((host) =>
          h(
            "li",
            { class: "gleanit-row is-plain", "data-host": host.host, "data-connected": "false" },
            h("span", { class: "gleanit-row-text" }, host.name),
            stateWord("neutral", host.installed ? "装了，没接上" : "这台设备上没有"),
          ),
        ),
      ),
      h("div", { class: "gleanit-panel-foot" }, commandBlock("装好之后，在终端接上：", "glit connect")),
    );
  }

  async #setAccess(host: HostView, key: AccessCategory | null, allowed: boolean, label: string): Promise<void> {
    const result = await setAccess(this.ctx, host, key, allowed, label);
    this.#failure = "failure" in result ? { host: host.host, text: result.failure } : null;
    if ("hosts" in result) this.data = { hosts: result.hosts };
    this.draw();
  }

  #result(host: HostView, info: CheckInfo): HostCheck | null {
    return host.checks.find((check) => check.key === info.key) ?? null;
  }

  #check(host: HostView, info: CheckInfo): HTMLElement {
    const key = `${host.host}:${info.key}`;
    const result = this.#result(host, info);
    const state: Child =
      result === null
        ? stateWord("neutral", "没有检查")
        : result.ok
          ? stateWord("ice", "通")
          : stateWord("amber", "不通");
    return h(
      "div",
      {
        class: cls("gleanit-check", this.currentClass(key)),
        "data-entry": key,
        "data-check": info.key,
        "data-ok": result === null ? "unknown" : String(result.ok),
      },
      h("h3", null, this.pick(key, info.label)),
      state,
      result?.ok === false ? h("p", null, result.detail) : null,
    );
  }

  /** 有不通的先写不通的那一项。 */
  protected override first({ hosts }: HostsPayload): string | null {
    const all = hosts
      .filter((host) => host.giving === null && host.connected)
      .flatMap((host) => host.checks.map((check) => ({ key: `${host.host}:${check.key}`, ok: check.ok })));
    return (all.find((check) => !check.ok) ?? all[0])?.key ?? null;
  }

  protected override describe(key: string): Provenance | null {
    for (const host of this.data?.hosts ?? []) {
      const info = HOST_CHECKS.find((item) => `${host.host}:${item.key}` === key);
      if (!info) continue;
      const result = this.#result(host, info);
      return {
        title: `${host.name} · ${info.label}`,
        lead: info.meaning,
        facts: [{ term: "结果", value: result === null ? "没有检查" : result.ok ? "通" : "不通" }],
        ...(result === null
          ? {}
          : { list: { label: result.ok ? "后台程序报告" : "下一步", items: [result.detail] } }),
      };
    }
    return null;
  }
}
