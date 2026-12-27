// 控制台的骨架：墙纸上一条页头——标志、五个标签、明暗开关；下面是当前这一页。
// 守护进程联系不上时，页头上方多一行说明。
// 这里没有任何地方可以输入一句话发给他：想和他聊天，去编程工具里。
import { DaemonUnreachable, type SeaApi } from "./api/client.js";
import type { SeaOverview } from "./api/types.js";
import { ProvenancePane, type Provenance } from "./shell/provenance.js";
import { hrefFor, OVERVIEW, parseRoute, TABS, tabOf, type Route, type TabKey, type ViewKey } from "./shell/routes.js";
import { Announcer } from "./ui/announcer.js";
import { confirmDialog, type ConfirmRequest } from "./ui/dialog.js";
import { h, onRovingKey, type Child } from "./ui/dom.js";
import { command, stateWord } from "./ui/marks.js";
import type { FeedbackOptions } from "./ui/feedback.js";
import { describeError } from "./ui/situation.js";
import { AuditView } from "./views/audit.js";
import type { View, ViewContext, WriteControl } from "./views/base.js";
import { ChangesView } from "./views/changes.js";
import { DevicesView } from "./views/devices.js";
import { HostsView } from "./views/hosts.js";
import { MemoriesView } from "./views/memories.js";
import { OverviewView } from "./views/overview.js";
import { ProductsView } from "./views/products.js";
import { SelfView } from "./views/self.js";
import { SettingsView } from "./views/settings.js";
import { SourcesView } from "./views/sources.js";
import { UsView } from "./views/us.js";
import { UserView } from "./views/user.js";
import { WaysView } from "./views/ways.js";

export type Connection = "connecting" | "online" | "unreachable";

export interface AppOptions {
  api: SeaApi;
  /** 匿名反馈会一起发的平台与版本，和发送用的通道。 */
  feedback?: FeedbackOptions;
  now?: () => number;
  /** 当前是否窄屏；默认读设计系统在骨架上声明的版面状态。 */
  narrow?: () => boolean;
  /** 联系不上时隔多久自动再试一次。 */
  retryMs?: number;
}

const VIEWS: Record<ViewKey, new (ctx: ViewContext) => View> = {
  overview: OverviewView,
  memories: MemoriesView,
  user: UserView,
  us: UsView,
  audit: AuditView,
  self: SelfView,
  changes: ChangesView,
  ways: WaysView,
  hosts: HostsView,
  products: ProductsView,
  sources: SourcesView,
  devices: DevicesView,
  settings: SettingsView,
};

const DEFAULT_RETRY_MS = 4000;
const TITLE = "GleanIt";
const SUN_PATH = "M16 12a4 4 0 1 1-8 0 4 4 0 1 1 8 0ZM12 2v2m0 16v2M2 12h2m16 0h2M5 5l1.5 1.5m11 11L19 19M5 19l1.5-1.5m11-11L19 5";
const MOON_PATH = "M20.5 14.3A9 9 0 0 1 9.7 3.5a9 9 0 1 0 10.8 10.8Z";

export type ThemeChoice = "dark" | "morning";

function themeIcon(morning: boolean): SVGSVGElement {
  const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
  svg.setAttribute("aria-hidden", "true");
  svg.setAttribute("width", "20");
  svg.setAttribute("height", "20");
  svg.setAttribute("viewBox", "0 0 24 24");
  svg.setAttribute("fill", "none");
  svg.setAttribute("stroke", "currentColor");
  svg.setAttribute("stroke-width", "1.6");
  svg.setAttribute("stroke-linecap", "round");
  svg.setAttribute("stroke-linejoin", "round");
  const path = document.createElementNS("http://www.w3.org/2000/svg", "path");
  path.dataset["role"] = "theme-glyph";
  path.setAttribute("d", morning ? MOON_PATH : SUN_PATH);
  svg.append(path);
  return svg;
}

interface NavSignal {
  /** 入口旁显示的短词（琥珀色等宽字）；读屏不读它，读 `text`。 */
  word: string;
  /** 读屏读到的那句话。 */
  text: string;
}

/** 入口旁的信号词：只表示「这一页有事在等你」，所以只有一种颜色；不用圆点。 */
export function navSignals(overview: SeaOverview | null): Partial<Record<ViewKey, NavSignal>> {
  if (!overview) return {};
  const signals: Partial<Record<ViewKey, NavSignal>> = {};
  if (overview.pending.disclosures > 0) {
    signals.changes = {
      word: `${overview.pending.disclosures} 处`,
      text: `${overview.pending.disclosures} 处变化等你看`,
    };
  }
  if (!overview.hosts.some((host) => host.connected)) {
    signals.hosts = { word: "未接上", text: "没有接上任何编程工具" };
  }
  if (overview.sync.state === "behind") signals.devices = { word: "落后", text: "同步落后" };
  return signals;
}

export class ConsoleApp {
  readonly #root: HTMLElement;
  readonly #api: SeaApi;
  readonly #now: () => number;
  readonly #narrow: () => boolean;
  readonly #retryMs: number;
  readonly #announcer = new Announcer();
  readonly #views = new Map<ViewKey, View>();
  readonly #provenance: ProvenancePane;
  readonly #status: HTMLElement;
  readonly #brand: HTMLAnchorElement;
  readonly #tabs: HTMLElement;
  readonly #main: HTMLElement;
  readonly #ctx: ViewContext;

  #connection: Connection = "connecting";
  #overview: SeaOverview | null = null;
  #overviewInFlight: Promise<SeaOverview> | null = null;
  #route: Route = { info: OVERVIEW, param: null };
  #current: View | null = null;
  #retryTimer: ReturnType<typeof setTimeout> | null = null;
  #disposed = false;
  readonly #onHashChange = (): void => void this.#navigate(true);
  readonly #onViewport = (): void => this.#provenance.place();

  constructor(root: HTMLElement, options: AppOptions) {
    this.#root = root;
    this.#now = options.now ?? (() => Date.now());
    this.#retryMs = options.retryMs ?? DEFAULT_RETRY_MS;
    // 宽窄的分界只写在设计系统里：骨架在窄屏下把 --gleanit-app-layout 声明为 narrow，这里读它。
    this.#narrow =
      options.narrow ??
      (() => getComputedStyle(root).getPropertyValue("--gleanit-app-layout").trim() === "narrow");
    this.#api = this.#observe(options.api);

    this.#status = h("div", {
      class: "gleanit-app-status",
      role: "status",
      hidden: true,
      "data-role": "daemon-status",
    });
    this.#brand = h(
      "a",
      { class: "gleanit-brand", href: hrefFor("overview"), "data-nav": "overview" },
      h("img", { src: "/assets/favicon.svg", alt: "" }),
      h("span", { class: "gleanit-wordmark" }, h("span", { class: "gleanit-wordmark-accent" }, "Glean"), "It"),
      h("span", { class: "gleanit-sr-only" }, "总览"),
    );
    this.#tabs = h("ul", { class: "gleanit-tabs-list" });
    this.#main = h("main", { class: "gleanit-app-main", id: "sea-main", tabindex: "-1" });
    this.#provenance = new ProvenancePane(this.#narrow);

    this.#ctx = {
      api: this.#api,
      now: this.#now,
      narrow: this.#narrow,
      guard: (control, blocked = false) => this.#guard(control, blocked),
      provenance: (content: Provenance, anchor: HTMLElement | null = null) =>
        this.#provenance.show(content, anchor),
      say: (message) => this.#announcer.say(message),
      alert: (message) => this.#announcer.alert(message),
      confirm: (request: ConfirmRequest) =>
        confirmDialog(
          {
            mount: this.#root,
            describe: describeError,
            alert: (message) => this.#announcer.alert(message),
          },
          request,
        ),
      loadOverview: () => this.#loadOverview(),
      overviewChanged: () => void this.#loadOverview().catch(() => undefined),
      feedback: options.feedback ?? {},
    };
  }

  async start(): Promise<void> {
    const themeChoice: ThemeChoice =
      document.documentElement.dataset["themeChoice"] === "morning" ||
      document.documentElement.dataset.theme === "light"
        ? "morning"
        : "dark";
    const morning = themeChoice === "morning";
    const theme = h(
      "button",
      {
        type: "button",
        class: "gleanit-theme-choice",
        "aria-label": "浅色",
        "aria-pressed": morning,
        "data-role": "theme-toggle",
        "data-gleanit-theme": "",
      },
      themeIcon(morning),
    );
    this.#root.replaceChildren(
      h("a", { class: "gleanit-skip-link", href: "#sea-main", "data-role": "skip-link" }, "跳到正文"),
      h(
        "header",
        { class: "gleanit-app-top" },
        this.#status,
        h(
          "div",
          { class: "gleanit-app-bar" },
          this.#brand,
          h("nav", { class: "gleanit-tabs", "aria-label": "标签" }, this.#tabs),
          theme,
        ),
      ),
      this.#main,
      this.#announcer.polite,
      this.#announcer.assertive,
    );
    this.#root.classList.add("gleanit-app");
    // 「跳到正文」只移动焦点，不改地址：地址里的 # 是页面路由。
    this.#root.querySelector<HTMLElement>('[data-role="skip-link"]')?.addEventListener("click", (event) => {
      event.preventDefault();
      this.#current?.focusHeading();
    });
    this.#main.addEventListener("keydown", onRovingKey);
    this.#renderNav();
    this.#renderStatus();
    globalThis.addEventListener("hashchange", this.#onHashChange);
    globalThis.addEventListener("resize", this.#onViewport);

    const overview = this.#loadOverview().catch(() => undefined);
    await this.#navigate(false);
    await overview;
    this.#root.removeAttribute("aria-busy");
    this.#root.dataset["boot"] = "ready";
  }

  dispose(): void {
    this.#disposed = true;
    globalThis.removeEventListener("hashchange", this.#onHashChange);
    globalThis.removeEventListener("resize", this.#onViewport);
    if (this.#retryTimer !== null) clearTimeout(this.#retryTimer);
  }

  get connection(): Connection {
    return this.#connection;
  }

  /** 每一次调用的结局都告诉骨架：守护进程此刻联系得上吗。 */
  #observe(api: SeaApi): SeaApi {
    const track = <A extends unknown[], R>(call: (...args: A) => Promise<R>) => {
      return async (...args: A): Promise<R> => {
        try {
          const result = await call(...args);
          this.#setConnection("online");
          return result;
        } catch (error) {
          // 守护进程答复了一个错误，也说明它联系得上。
          this.#setConnection(error instanceof DaemonUnreachable ? "unreachable" : "online");
          throw error;
        }
      };
    };
    return {
      overview: track(() => api.overview()),
      self: track(() => api.self()),
      user: track(() => api.user()),
      us: track(() => api.us()),
      memories: track((query?: Parameters<SeaApi["memories"]>[0]) => api.memories(query)),
      memory: track((id: string) => api.memory(id)),
      baseline: track(() => api.baseline()),
      hosts: track(() => api.hosts()),
      devices: track(() => api.devices()),
      audit: track((query?: Parameters<SeaApi["audit"]>[0]) => api.audit(query)),
      sources: track(() => api.sources()),
      sourceAdd: track((...args: Parameters<SeaApi["sourceAdd"]>) => api.sourceAdd(...args)),
      sourceRead: track((id: string) => api.sourceRead(id)),
      sourceRemove: track((id: string) => api.sourceRemove(id)),
      privateTerms: track(() => api.privateTerms()),
      products: track(() => api.products()),
      productAct: track((...args: Parameters<SeaApi["productAct"]>) => api.productAct(...args)),
      sent: track(() => api.sent()),
      entryAdd: track((...args: Parameters<SeaApi["entryAdd"]>) => api.entryAdd(...args)),
      selfWrite: track((about: string) => api.selfWrite(about)),
      hostAccessSet: track((...args: Parameters<SeaApi["hostAccessSet"]>) => api.hostAccessSet(...args)),
      privateTermSet: track((text: string, keep: boolean) => api.privateTermSet(text, keep)),
      entryUpdate: track((id: string, text: string) => api.entryUpdate(id, text)),
      entryMute: track((id: string, muted: boolean) => api.entryMute(id, muted)),
      entryErase: track((id: string) => api.entryErase(id)),
      focusSet: track((selfWeight: number) => api.focusSet(selfWeight)),
      rhythmSet: track((speakFirst: boolean, quietHours: readonly number[] | null) =>
        api.rhythmSet(speakFirst, quietHours),
      ),
      deviceRevoke: track((deviceId: string, passphrase: string) =>
        api.deviceRevoke(deviceId, passphrase),
      ),
    };
  }

  #setConnection(next: Connection): void {
    if (this.#disposed || next === this.#connection) return;
    const previous = this.#connection;
    this.#connection = next;
    this.#root.dataset["connection"] = next;
    this.#renderStatus();
    this.#applyWritable();
    if (next === "unreachable") {
      this.#announcer.alert("联系不上本机的后台程序。页面保留上一次的内容，写动作暂时不可用。");
      this.#scheduleRetry();
      return;
    }
    if (this.#retryTimer !== null) {
      clearTimeout(this.#retryTimer);
      this.#retryTimer = null;
    }
    if (previous === "unreachable") {
      this.#announcer.say("重新连上了后台程序。");
      // 重新连上：入口旁的信号和眼前这一页都重读一遍。
      void this.#loadOverview().catch(() => undefined);
      void this.#current?.show(this.#route.param);
    }
  }

  #scheduleRetry(): void {
    if (this.#retryTimer !== null || this.#disposed) return;
    this.#retryTimer = setTimeout(() => {
      this.#retryTimer = null;
      this.#loadOverview().catch(() => {
        if (this.#connection === "unreachable") this.#scheduleRetry();
      });
    }, this.#retryMs);
  }

  #loadOverview(): Promise<SeaOverview> {
    this.#overviewInFlight ??= this.#api
      .overview()
      .then((overview) => {
        this.#overview = overview;
        this.#renderNav();
        return overview;
      })
      .finally(() => {
        this.#overviewInFlight = null;
      });
    return this.#overviewInFlight;
  }

  #guard<T extends WriteControl>(control: T, blocked: boolean): T {
    control.dataset["write"] = "true";
    control.dataset["blocked"] = String(blocked);
    control.disabled = blocked || this.#connection !== "online";
    return control;
  }

  #applyWritable(): void {
    const online = this.#connection === "online";
    for (const control of this.#root.querySelectorAll<WriteControl>("[data-write]")) {
      control.disabled = !online || control.dataset["blocked"] === "true";
    }
  }

  #renderStatus(): void {
    this.#root.dataset["connection"] = this.#connection;
    if (this.#connection !== "unreachable") {
      this.#status.hidden = true;
      this.#status.replaceChildren();
      return;
    }
    this.#status.hidden = false;
    this.#status.replaceChildren(
      stateWord("amber", "联系不上后台程序"),
      h("p", null, "下面是上一次的内容，写动作暂时不可用。在终端运行 ", command("glit up"), "。"),
      h(
        "button",
        {
          type: "button",
          class: "gleanit-btn-outline is-compact",
          "data-action": "reconnect",
          onclick: () => {
            void this.#loadOverview().catch(() => undefined);
            void this.#current?.show(this.#route.param);
          },
        },
        "重试",
      ),
    );
  }

  /** 一个入口：名字，和有事等你时的那个短词。 */
  #entry(key: ViewKey, label: string, current: boolean, waiting: readonly NavSignal[]): HTMLElement {
    const children: Child[] = [h("span", null, label)];
    for (const signal of waiting) {
      children.push(
        h(
          "span",
          { class: "gleanit-nav-signal", "data-role": "nav-signal" },
          h("span", { "aria-hidden": "true" }, signal.word),
          h("span", { class: "gleanit-sr-only" }, signal.text),
        ),
      );
    }
    return h(
      "li",
      null,
      h("a", { href: hrefFor(key), "aria-current": current ? "page" : null, "data-nav": key }, ...children),
    );
  }

  #renderNav(): void {
    const signals = navSignals(this.#overview);
    const currentKey = this.#route.info.key;
    const currentTab: TabKey = tabOf(currentKey).key;
    if (currentKey === "overview") this.#brand.setAttribute("aria-current", "page");
    else this.#brand.removeAttribute("aria-current");
    this.#tabs.replaceChildren(
      ...TABS.map((tab) => {
        const active = tab.key === currentTab;
        const waiting = tab.views.flatMap((view) => signals[view.key] ?? []).slice(0, 1);
        const entry = this.#entry(tab.views[0]?.key ?? "overview", tab.label, active, waiting);
        entry.dataset["tab"] = tab.key;
        return entry;
      }),
    );
    const views = tabOf(currentKey).views;
    this.#current?.subnav.replaceChildren(
      ...(views.length < 2
        ? []
        : [
            h(
              "nav",
              { class: "gleanit-subtabs", "aria-label": tabOf(currentKey).label },
              h(
                "ul",
                { class: "gleanit-tabs-list" },
                ...views.map((view) => {
                  const signal = signals[view.key];
                  return this.#entry(view.key, view.label, view.key === currentKey, signal ? [signal] : []);
                }),
              ),
            ),
          ]),
    );
  }

  #view(key: ViewKey): View {
    const existing = this.#views.get(key);
    if (existing) return existing;
    const created = new VIEWS[key](this.#ctx);
    this.#views.set(key, created);
    return created;
  }

  async #navigate(moveFocus: boolean): Promise<void> {
    const route = parseRoute(globalThis.location.hash);
    this.#route = route;
    const view = this.#view(route.info.key);
    this.#current = view;
    this.#root.dataset["view"] = route.info.key;
    document.title = route.info.key === "overview" ? TITLE : `${route.info.label} · ${TITLE}`;
    // 换页的一瞬间便笺先回到这一页的一句话，不留空白，也不留上一页的条目。
    this.#provenance.show({ lead: route.info.sentence });
    this.#provenance.attach(view.noteHome);
    this.#main.replaceChildren(view.element);
    this.#renderNav();
    if (moveFocus) {
      globalThis.scrollTo(0, 0);
      view.subnav.querySelector<HTMLElement>('[aria-current="page"]')?.scrollIntoView({
        block: "nearest",
        inline: "nearest",
      });
    }
    const shown = view.show(route.param);
    if (moveFocus) view.focusHeading();
    await shown;
    if (this.#current !== view) return;
    this.#applyWritable();
    // 标题可能在读取之后才出现（总览的标题是他的名字）。
    if (moveFocus && !view.element.contains(document.activeElement)) view.focusHeading();
  }

}
