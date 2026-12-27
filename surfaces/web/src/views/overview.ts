// 总览：墙上挂着他的名字与你们相处的天数；下面先是等你的事，再是最近改动，右边是工具与同步。
import type { AuditItem, OverviewHost, SeaOverview, SelfLately } from "../api/types.js";
import { hrefFor, OVERVIEW, type ViewKey } from "../shell/routes.js";
import { arrowIcon, h, redraw, type Child } from "../ui/dom.js";
import { daysTogether, formatAgo, hubHost } from "../ui/format.js";
import { command, stateWord } from "../ui/marks.js";
import { panel, panelBody } from "../ui/panel.js";
import { auditKindLabel } from "./audit.js";
import { BaseView, type ViewContext } from "./base.js";
import { actorLabel } from "./entry.js";

const RECENT = 6;

interface Data {
  overview: SeaOverview;
  lately: SelfLately;
  recent: AuditItem[];
}

/** 有几件事在等：他的变化，和要拍板的事。 */
export function pendingCount(overview: SeaOverview): number {
  return overview.pending.disclosures + overview.pending.approvals;
}

function more(key: ViewKey, label: string): HTMLElement {
  return h("a", { class: "gleanit-link-arrow", href: hrefFor(key) }, label, arrowIcon());
}

export class OverviewView extends BaseView<Data> {
  constructor(ctx: ViewContext) {
    super(ctx, OVERVIEW);
  }

  protected async fetch(): Promise<Data> {
    const [overview, self, audit] = await Promise.all([
      this.ctx.loadOverview(),
      this.ctx.api.self(),
      this.ctx.api.audit({ limit: RECENT }),
    ]);
    return { overview, lately: self.lately, recent: audit.items };
  }

  protected render({ overview, lately, recent }: Data): void {
    this.setHead(this.#presence(overview));
    redraw(this.body, [
      h(
        "div",
        { class: "gleanit-desk" },
        h(
          "div",
          { class: "gleanit-stack" },
          this.#waiting(overview, lately),
          this.#recent(recent),
        ),
        h("div", { class: "gleanit-stack" }, this.#hosts(overview.hosts), this.#sync(overview)),
      ),
    ]);
  }

  #presence(overview: SeaOverview): HTMLElement {
    const { counts } = overview;
    const number = (key: ViewKey, value: number, label: string): HTMLElement =>
      h("li", null, h("a", { href: hrefFor(key) }, h("strong", null, String(value)), h("span", null, label)));
    return h(
      "div",
      { class: "gleanit-presence" },
      h(
        "div",
        { class: "gleanit-view-heading" },
        h(
          "p",
          { class: "gleanit-presence-days", "data-role": "days-together" },
          `相处第 ${daysTogether(overview.agent.since_ms, this.ctx.now())} 天`,
        ),
        h("h1", { class: "gleanit-presence-name", tabindex: "-1", "data-role": "agent-name" }, overview.agent.name),
        h(
          "ul",
          { class: "gleanit-numbers", "data-role": "counts" },
          number("memories", counts.memories, "件往事"),
          number("user", counts.about_user, "条关于你"),
          number("self", counts.core_values, "条核心"),
        ),
      ),
      h("div", { class: "gleanit-frame" }, h("img", { src: "/assets/art/field.webp", alt: "", width: 560, height: 440 })),
    );
  }

  /** 等你的事；没有事时这张纸只留一句，并写他想先说的。 */
  #waiting(overview: SeaOverview, lately: SelfLately): HTMLElement {
    const { disclosures, approvals } = overview.pending;
    const total = pendingCount(overview);
    const rows: Child[] = [];
    if (disclosures > 0) {
      rows.push(
        h(
          "li",
          { class: "gleanit-row is-plain" },
          h("span", { class: "gleanit-row-text" }, `${disclosures} 处变化等你看`),
          more("changes", "去看"),
        ),
      );
    }
    if (approvals > 0) {
      rows.push(
        h(
          "li",
          { class: "gleanit-row is-plain" },
          h("span", { class: "gleanit-row-text" }, `${approvals} 件事等你拍板`),
          command("glit approve"),
        ),
      );
    }
    if (lately.bring_up !== null) {
      rows.push(
        h(
          "li",
          { class: "gleanit-row is-plain" },
          h("span", { class: "gleanit-row-text", "data-role": "bring-up" }, `下次见面他想先问：${lately.bring_up}`),
        ),
      );
    }
    return panel(
      {
        key: "pending",
        title: "等你的事",
        aside: total === 0 ? stateWord("neutral", "没有") : stateWord("amber", `${total} 件`),
        note: rows.length === 0 ? "他变了、有事要你拍板时，会出现在这里。" : undefined,
      },
      rows.length === 0 ? null : h("ul", { class: "gleanit-list" }, ...rows),
    );
  }

  #recent(items: readonly AuditItem[]): HTMLElement {
    const now = this.ctx.now();
    return panel(
      { key: "recent", title: "最近改动", aside: items.length === 0 ? null : more("audit", "全部记录") },
      items.length === 0
        ? panelBody(h("p", { class: "gleanit-meta" }, "还没有任何写入。他记下第一件事之后，这里会有一行。"))
        : h(
            "ol",
            { class: "gleanit-list" },
            ...items.map((item) =>
              h(
                "li",
                { class: "gleanit-row is-plain", "data-seq": String(item.seq) },
                h("span", { class: "gleanit-row-text" }, item.summary),
                h("span", { class: "gleanit-row-date" }, formatAgo(item.at_ms, now)),
                h(
                  "div",
                  { class: "gleanit-row-meta" },
                  h("span", { class: "gleanit-meta" }, `${actorLabel(item.actor)} · ${auditKindLabel(item.kind)}`),
                ),
              ),
            ),
          ),
    );
  }

  #hosts(hosts: readonly OverviewHost[]): HTMLElement {
    const now = this.ctx.now();
    const connected = hosts.filter((host) => host.connected).length;
    return panel(
      {
        key: "hosts",
        title: "编程工具",
        aside:
          hosts.length === 0
            ? stateWord("amber", "还没有")
            : connected > 0
              ? stateWord("ice", `${connected} 个通着`)
              : stateWord("amber", "都没接上"),
      },
      hosts.length === 0
        ? panelBody(h("p", null, "还没有接上任何编程工具。在终端运行 ", command("glit connect"), " 接上。"))
        : h(
            "ul",
            { class: "gleanit-list" },
            ...hosts.map((host) =>
              h(
                "li",
                { class: "gleanit-row is-plain", "data-host": host.host },
                h("span", { class: "gleanit-row-text" }, host.name),
                host.connected
                  ? h("span", { class: "gleanit-row-date" }, "通")
                  : h(
                      "span",
                      { class: "gleanit-row-date is-amber" },
                      host.last_seen_ms === null ? "未接上" : `未接上 · ${formatAgo(host.last_seen_ms, now)}见过`,
                    ),
              ),
            ),
          ),
      h("div", { class: "gleanit-panel-foot" }, more("hosts", hosts.length === 0 ? "看怎么接" : "看每一步通不通")),
    );
  }

  #sync({ sync }: SeaOverview): HTMLElement {
    const line = (term: string, value: Child): HTMLElement =>
      h("li", { class: "gleanit-row is-plain" }, h("span", { class: "gleanit-row-text" }, term), h("span", { class: "gleanit-row-date" }, value));
    const local = sync.state === "local-only";
    return panel(
      {
        key: "sync",
        title: "设备与同步",
        note: local ? "没有接同步，他只在这台设备上。" : undefined,
        aside:
          sync.state === "synced"
            ? stateWord("ice", "已同步")
            : sync.state === "behind"
              ? stateWord("amber", "落后")
              : stateWord("neutral", "仅本机"),
      },
      local
        ? null
        : h(
            "ul",
            { class: "gleanit-list" },
            line("有他的设备", `${sync.devices} 台`),
            line("上次同步", sync.last_synced_ms === null ? "还没有过" : formatAgo(sync.last_synced_ms, this.ctx.now())),
            sync.cloud_url === null ? null : line("经由", h("bdi", { dir: "ltr" }, hubHost(sync.cloud_url))),
          ),
      h("div", { class: "gleanit-panel-foot" }, more("devices", "看设备")),
    );
  }
}
