import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { describe, expect, it, vi } from "vitest";
import { navSignals } from "../src/app.js";
import { ALL_VIEWS, hrefFor, parseRoute, TABS } from "../src/shell/routes.js";
import { FakeApi, freshFixture, fullFixture } from "./fake_api.js";
import { mount, press, settle } from "./harness.js";

const read = (rel: string): string => readFileSync(fileURLToPath(new URL(rel, import.meta.url)), "utf8");

const EVERY_HASH = ALL_VIEWS.map((view) => hrefFor(view.key));

/** 有便笺的那几页。 */
const NOTED = ALL_VIEWS.filter((view) => view.sentence !== "");

describe("骨架：页头的五个标签，标签下的小页，选中条目的便笺", () => {
  it("页头、正文各一个地标；便笺在正文里，和列表并排", async () => {
    const ui = await mount({ hash: "#/memories" });
    expect(ui.root.classList.contains("gleanit-app")).toBe(true);
    expect(ui.all("header.gleanit-app-top")).toHaveLength(1);
    expect(ui.all("nav").map((nav) => nav.getAttribute("aria-label"))).toEqual(["标签", "记忆"]);
    expect(ui.all("main")).toHaveLength(1);
    expect(ui.all("aside")).toHaveLength(1);
    expect(ui.main.contains(ui.aside)).toBe(true);
    expect(ui.aside.getAttribute("aria-label")).toBe("选中的这一条");
    expect(ui.root.dataset["boot"]).toBe("ready");
    expect(ui.root.dataset["connection"]).toBe("online");
  });

  it("五个标签，顺序固定；品牌名包着字标并回到总览", async () => {
    const ui = await mount();
    const tabs = ui.all<HTMLAnchorElement>("nav.gleanit-tabs a");
    expect(tabs.map((tab) => tab.querySelector("span")?.textContent)).toEqual(["总览", "记忆", "他", "连接", "设置"]);
    expect(tabs.map((tab) => tab.getAttribute("href"))).toEqual(["#/", "#/memories", "#/self", "#/hosts", "#/settings"]);
    const brand = ui.q<HTMLAnchorElement>(".gleanit-brand");
    expect(brand.getAttribute("href")).toBe("#/");
    expect(brand.querySelector(".gleanit-wordmark")?.textContent).toBe("GleanIt");
    expect(brand.getAttribute("aria-current")).toBe("page");
    expect(ui.all(".gleanit-wordmark")).toHaveLength(1);
  });

  it("每个标签下列出它的小页，当前那张带 aria-current；只有一页的标签不列", async () => {
    const ui = await mount();
    for (const tab of TABS) {
      for (const view of tab.views) {
        await ui.go(hrefFor(view.key));
        expect(ui.q("nav.gleanit-tabs a[aria-current]").textContent, view.key).toContain(tab.label);
        const pages = ui.all<HTMLAnchorElement>("nav.gleanit-subtabs a");
        expect(pages.map((page) => page.dataset["nav"]), view.key).toEqual(
          tab.views.length < 2 ? [] : tab.views.map((item) => item.key),
        );
        if (pages.length > 0) {
          expect(pages.filter((page) => page.getAttribute("aria-current") === "page").map((page) => page.dataset["nav"])).toEqual([view.key]);
        }
      }
    }
  });

  it("换页：当前入口带 aria-current，标题成为焦点，页面标题跟着变", async () => {
    const ui = await mount();
    await ui.go("#/memories");
    expect(ui.q('.gleanit-subtabs a[data-nav="memories"]').getAttribute("aria-current")).toBe("page");
    expect(ui.all('.gleanit-tabs a[aria-current="page"]')).toHaveLength(1);
    expect(ui.q(".gleanit-brand").hasAttribute("aria-current")).toBe(false);
    expect(document.title).toBe("往事 · GleanIt");
    expect(document.activeElement).toBe(ui.q("main h1"));
    expect(ui.q("main h1").textContent).toBe("往事");

    await ui.go("#/");
    expect(document.title).toBe("GleanIt");
    expect(ui.q("main h1").textContent).toBe("Ehecatl");
    expect(document.activeElement).toBe(ui.q("main h1"));
  });

  it("每一页恰好一个一级标题", async () => {
    const ui = await mount();
    for (const hash of EVERY_HASH) {
      await ui.go(hash);
      expect(ui.all("h1"), hash).toHaveLength(1);
    }
  });

  it("不认识的地址回到总览", () => {
    expect(parseRoute("#/nowhere").info.key).toBe("overview");
    expect(parseRoute("#/baseline").info.key).toBe("overview");
    expect(parseRoute("").info.key).toBe("overview");
    expect(parseRoute("#/memories/mem%2F1")).toMatchObject({ info: { key: "memories" }, param: "mem/1" });
    expect(hrefFor("memories", "mem/1")).toBe("#/memories/mem%2F1");
  });

  it("「跳到正文」把焦点交给这一页的标题，不改地址", async () => {
    const ui = await mount({ hash: "#/hosts" });
    const skip = ui.q<HTMLAnchorElement>('[data-role="skip-link"]');
    skip.click();
    expect(document.activeElement).toBe(ui.q("main h1"));
    expect(window.location.hash).toBe("#/hosts");
  });
});

describe("便笺永不留空", () => {
  it("宽屏一进来就摊开第一条；没有便笺的页不放一张空的", async () => {
    const ui = await mount();
    for (const view of ALL_VIEWS) {
      await ui.go(hrefFor(view.key));
      if (view.sentence === "") {
        expect(ui.all("aside"), view.key).toHaveLength(0);
        continue;
      }
      expect(ui.aside.dataset["selected"], view.key).toBe("true");
      expect(ui.q('[data-role="provenance-title"]').textContent?.length, view.key).toBeGreaterThan(1);
      expect(ui.q('[data-role="provenance-lead"]').textContent?.length, view.key).toBeGreaterThan(4);
      expect(ui.all('main .is-current [aria-current="true"]'), view.key).toHaveLength(1);
    }
  });

  it("编程工具有一步不通时，先摊开不通的那一步", async () => {
    const ui = await mount({ hash: "#/hosts" });
    expect(ui.q('[data-role="provenance-title"]').textContent).toBe("Claude Code · 收新事");
  });

  it("自己收起来之后写这一页的一句话，再回来不替你摊开", async () => {
    const ui = await mount({ hash: "#/changes" });
    ui.q<HTMLButtonElement>(".is-current .gleanit-pick").click();
    expect(ui.q('[data-role="provenance-lead"]').textContent).toBe("选一次变化，这里写着长出它的那几次相处。");
    expect(ui.aside.dataset["selected"]).toBe("false");
    await ui.go("#/ways");
    await ui.go("#/changes");
    expect(ui.aside.dataset["selected"]).toBe("false");
  });

  it("刚装好、什么都没有的时候写这一页的一句话", async () => {
    const ui = await mount({ api: new FakeApi(freshFixture()) });
    for (const view of NOTED.filter((item) => item.key !== "devices")) {
      await ui.go(hrefFor(view.key));
      expect(ui.q('[data-role="provenance-lead"]').textContent, view.key).toBe(view.sentence);
    }
  });

  it("窄屏先看列表；选中之后便笺跟到那一条里面，取消选中就离开", async () => {
    const ui = await mount({ hash: "#/user", narrow: true });
    for (const view of NOTED) {
      await ui.go(hrefFor(view.key));
      expect(ui.aside.dataset["selected"], view.key).toBe("false");
      expect(ui.all("main .is-current"), view.key).toHaveLength(0);
    }
    await ui.go("#/user");
    press(ui.q('[data-entry="pref-1"] .gleanit-pick'));
    await settle();
    const row = ui.q('[data-entry="pref-1"]');
    expect(row.contains(ui.aside)).toBe(true);
    expect(ui.aside.classList.contains("is-following")).toBe(true);
    expect(ui.q('[data-role="provenance-title"]').textContent).toBe("回答先给结论，再给理由。");
    expect(document.activeElement).toBe(ui.q('[data-entry="pref-1"] .gleanit-pick'));

    ui.q<HTMLButtonElement>('[data-entry="pref-1"] .gleanit-pick').click();
    await settle();
    expect(ui.q('[data-entry="pref-1"]').contains(ui.aside)).toBe(false);
    expect(ui.aside.classList.contains("is-following")).toBe(false);
  });

  it("宽屏下便笺始终留在右边那一列", async () => {
    const ui = await mount({ hash: "#/user" });
    ui.q<HTMLButtonElement>('[data-entry="pref-2"] .gleanit-pick').click();
    await settle();
    expect(ui.aside.parentElement?.classList.contains("gleanit-view-columns")).toBe(true);
    expect(ui.aside.dataset["selected"]).toBe("true");
  });
});

describe("导航上的信号词：只表示有事在等你", () => {
  it("他变了、没有编程工具、同步落后，各在自己的入口旁", () => {
    const overview = fullFixture().overview;
    expect(Object.keys(navSignals(overview))).toEqual(["changes"]);
    expect(navSignals(overview).changes).toEqual({ word: "1 处", text: "1 处变化等你看" });

    const fresh = freshFixture().overview;
    expect(Object.keys(navSignals(fresh)).sort()).toEqual(["hosts"]);

    const behind = { ...overview, sync: { ...overview.sync, state: "behind" as const } };
    expect(navSignals(behind).devices).toEqual({ word: "落后", text: "同步落后" });
    expect(navSignals(fresh).hosts).toEqual({ word: "未接上", text: "没有接上任何编程工具" });
    expect(navSignals(null)).toEqual({});
  });

  it("信号是看得见的琥珀短词加读屏文字，没有圆点", async () => {
    const ui = await mount();
    const signal = ui.q('.gleanit-tabs [data-tab="self"] [data-role="nav-signal"]');
    expect(signal.querySelector(".gleanit-sr-only")?.textContent).toBe("1 处变化等你看");
    expect(signal.querySelector('[aria-hidden="true"]')?.textContent).toBe("1 处");
    expect(ui.all("nav .gleanit-dot, nav .gleanit-ring, nav .gleanit-state i")).toHaveLength(0);
    expect(ui.all('[data-role="nav-signal"]')).toHaveLength(1);
    await ui.go("#/self");
    expect(ui.q('.gleanit-subtabs a[data-nav="changes"] [aria-hidden="true"]').textContent).toBe("1 处");
  });
});

describe("后台程序联系不上", () => {
  it("第一次就联系不上：每一页都是「联系不上」的版面，说明下一步", async () => {
    const api = new FakeApi();
    api.down = true;
    const ui = await mount({ api, hash: "#/memories" });
    expect(ui.root.dataset["connection"]).toBe("unreachable");
    const situation = ui.q('[data-situation="unreachable"]');
    expect(situation.textContent).toContain("联系不上本机的后台程序");
    expect(situation.querySelector(".gleanit-cmd-text")?.textContent).toBe("glit up");
    expect(situation.querySelector('[data-role="situation-action"]')?.textContent).toBe("重试");
    // 页面的名字还在，出处栏也没有留空。
    expect(ui.q("main h1").textContent).toBe("往事");
    expect(ui.q('[data-role="provenance-lead"]').textContent?.length).toBeGreaterThan(8);
    expect(ui.alerted()).toContain("联系不上本机的后台程序");
  });

  it("页头上方出现一行琥珀色状态词与下一步", async () => {
    const api = new FakeApi();
    api.down = true;
    const ui = await mount({ api });
    const status = ui.q('[data-role="daemon-status"]');
    expect(status.hidden).toBe(false);
    expect(status.querySelector(".gleanit-state.is-amber")?.textContent).toBe("联系不上后台程序");
    expect(status.querySelector(".gleanit-code-chip")?.textContent).toBe("glit up");
    // 它在导航栏里、导航入口之前。
    const nav = ui.q("nav");
    expect(status.compareDocumentPosition(nav) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    expect(ui.q("header.gleanit-app-top").contains(status)).toBe(true);
  });

  it("中途断开：整页保留上一次的内容，所有写动作不可用；连上之后恢复", async () => {
    const api = new FakeApi();
    const ui = await mount({ api, hash: "#/user", retryMs: 20 });
    const writes = (): HTMLButtonElement[] => ui.all<HTMLButtonElement>("[data-write]");
    expect(writes().length).toBeGreaterThanOrEqual(3);
    expect(writes().every((control) => !control.disabled)).toBe(true);
    expect(ui.q('[data-role="daemon-status"]').hidden).toBe(true);

    api.down = true;
    // 去一页从没读过的：它读不出来，骨架由此得知守护进程断了。再回到读过的这一页。
    await ui.go("#/us");
    expect(ui.all('[data-situation="unreachable"]')).toHaveLength(1);
    await ui.go("#/user");
    await vi.waitFor(() => expect(ui.root.dataset["connection"]).toBe("unreachable"));
    // 上一次的内容还在。
    expect(ui.all('[data-section="preferences"] .gleanit-row')).toHaveLength(2);
    expect(ui.all('[data-situation="unreachable"]')).toHaveLength(0);
    expect(writes().length).toBeGreaterThanOrEqual(3);
    expect(writes().every((control) => control.disabled)).toBe(true);
    expect(ui.q('[data-role="daemon-status"]').hidden).toBe(false);

    api.down = false;
    await vi.waitFor(() => expect(ui.root.dataset["connection"]).toBe("online"), { timeout: 2000 });
    await settle();
    expect(ui.q('[data-role="daemon-status"]').hidden).toBe(true);
    expect(writes().every((control) => !control.disabled)).toBe(true);
    expect(ui.said()).toContain("重新连上了后台程序");
  });

  it("「重试」立刻再读一遍", async () => {
    const api = new FakeApi();
    api.down = true;
    const ui = await mount({ api, hash: "#/hosts" });
    api.down = false;
    ui.q<HTMLButtonElement>('[data-role="situation-action"]').click();
    await vi.waitFor(() => expect(ui.all('[data-role="host-checks"]').length).toBeGreaterThan(0));
    expect(ui.root.dataset["connection"]).toBe("online");
  });
});

describe("接口返回错误", () => {
  it("接口未就绪：握手成功但方法不被认识，每一页都进入专门的版面", async () => {
    const api = new FakeApi();
    const ui = await mount({ api });
    for (const page of ALL_VIEWS.filter((view) => view.key !== "overview")) {
      const method = (
        {
          self: "sea_self",
          user: "sea_user",
          us: "sea_us",
          memories: "sea_memories",
          hosts: "sea_hosts",
          devices: "sea_devices",
          audit: "sea_audit",
          changes: "sea_self",
          ways: "sea_self",
          products: "sea_products",
          sources: "sea_sources",
          settings: "sea_private_terms",
        } as const
      )[page.key as Exclude<typeof page.key, "overview">];
      api.failNext(method, "PERMISSION_DENIED", "该方法不允许经 Web 控制台调用", 403);
      await ui.go(hrefFor(page.key));
      const situation = ui.q('[data-situation="not-ready"]');
      expect(situation.querySelector(".gleanit-state")?.textContent, page.key).toBe("接口未就绪");
      expect(situation.textContent).toContain(method);
      expect(situation.querySelectorAll('[data-role="situation-steps"] li')).toHaveLength(3);
      expect(ui.q("main h1").textContent).toBe(page.label);
      // 守护进程是联系得上的：不出现「联系不上」那一行。
      expect(ui.root.dataset["connection"]).toBe("online");
      expect(ui.q('[data-role="daemon-status"]').hidden).toBe(true);
    }
  });

  it("总览在接口未就绪时用页名当标题，重试成功后换回他的名字", async () => {
    const api = new FakeApi();
    api.failNext("sea_overview", "PERMISSION_DENIED", "该方法不允许经 Web 控制台调用", 403);
    const ui = await mount({ api });
    expect(ui.q("main h1").textContent).toBe("总览");
    expect(ui.all('[data-situation="not-ready"]')).toHaveLength(1);
    ui.q<HTMLButtonElement>('[data-role="situation-action"]').click();
    await vi.waitFor(() => expect(ui.q("main h1").textContent).toBe("Ehecatl"));
    expect(ui.all('[data-situation="not-ready"]')).toHaveLength(0);
  });

  it("普通的读取失败：写明代码与原因，可以重试", async () => {
    const api = new FakeApi();
    api.failNext("sea_devices", "STORAGE_ERROR", "记录暂时读不出来。");
    const ui = await mount({ api, hash: "#/devices" });
    const situation = ui.q('[data-situation="failed"]');
    expect(situation.textContent).toContain("这一页没有读出来");
    expect(situation.textContent).toContain("记录暂时读不出来。");
    expect(situation.textContent).toContain("STORAGE_ERROR");
    ui.q<HTMLButtonElement>('[data-role="situation-action"]').click();
    await vi.waitFor(() => expect(ui.all('[data-role="this-device"]')).toHaveLength(1));
  });
});

describe("品牌名与兼容标识", () => {
  it("品牌与页面标题只写 GleanIt", () => {
    expect(read("../index.html")).toContain("<title>GleanIt</title>");
    expect(read("../src/app.ts")).toContain('const TITLE = "GleanIt"');
  });

  it("控制台所有页面都不显示内部代号", async () => {
    const ui = await mount();
    for (const hash of EVERY_HASH) {
      await ui.go(hash);
      expect(ui.root.textContent ?? "", hash).not.toMatch(/Quetzalcoatl/u);
    }
  });

  it("glit 命令写在联系不上与接口未就绪的版面里", () => {
    expect(read("../src/ui/situation.ts")).toContain("glit up");
    expect(read("../src/ui/situation.ts")).toContain("glit down");
  });
});

describe("产品不变量", () => {
  /** 全站仅有的文本输入：搜索、口令，和写给记忆或反馈的几处。没有一处是对他说话。 */
  const ALLOWED_INPUTS = new Set([
    "memory-search",
    "entry-edit-text",
    "dialog-passphrase",
    "focus-scale",
    "us-writer-text",
    "private-writer-text",
    "source-location",
    "source-token",
  ]);

  it("没有任何地方可以输入一句话发给他", async () => {
    const ui = await mount();
    for (const hash of EVERY_HASH) {
      await ui.go(hash);
      for (const control of ui.all<HTMLElement>("input, textarea, [contenteditable]")) {
        expect(ALLOWED_INPUTS.has(control.dataset["role"] ?? ""), `${hash}: ${control.outerHTML}`).toBe(true);
      }
      const theme = ui.q<HTMLButtonElement>('[data-role="theme-toggle"]');
      expect(theme.matches('button[type="button"][aria-label="浅色"]')).toBe(true);
      expect(theme.getAttribute("aria-pressed")).toMatch(/^(?:true|false)$/u);
      expect(theme.querySelectorAll('svg [data-role="theme-glyph"]')).toHaveLength(1);
      // 没有发送按钮，没有对话记录。
      const labels = ui.all("button").map((button) => button.textContent ?? "");
      expect(labels.some((label) => /发送|发给|说一句|聊/u.test(label)), hash).toBe(false);
      expect(ui.all('[role="log"], [data-role="messages"], [data-role="composer-input"]')).toHaveLength(0);
    }
  });

  it("哪一屏都没有白色主按钮", async () => {
    const ui = await mount();
    for (const view of ALL_VIEWS) {
      await ui.go(hrefFor(view.key));
      expect(ui.all(".gleanit-btn-white"), view.key).toHaveLength(0);
    }
  });

  it("什么都没有的时候同样没有白色按钮以外的主操作", async () => {
    const ui = await mount({ api: new FakeApi(freshFixture()) });
    for (const view of ALL_VIEWS) {
      await ui.go(hrefFor(view.key));
      expect(ui.all(".gleanit-btn-white").length, view.key).toBeLessThanOrEqual(1);
    }
  });

  it("界面的文字里没有感叹号", async () => {
    const ui = await mount();
    for (const hash of EVERY_HASH) {
      await ui.go(hash);
      expect(ui.root.textContent ?? "", hash).not.toMatch(/[!！]/u);
    }
  });
});
