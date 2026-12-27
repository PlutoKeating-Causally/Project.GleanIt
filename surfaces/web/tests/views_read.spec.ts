import { describe, expect, it, vi } from "vitest";
import { FakeApi, freshFixture, fullFixture, NOW } from "./fake_api.js";
import { mount, press, settle, type } from "./harness.js";

const DAY = 86_400_000;

function text(element: Element | null): string {
  return element?.textContent ?? "";
}

const rows = (root: ParentNode | null): HTMLElement[] => Array.from(root?.querySelectorAll<HTMLElement>(".gleanit-row") ?? []);

describe("总览：他在 · 等你的事 · 最近改动 · 工具与同步", () => {
  it("页首是他的名字、相处第几天，和三个点得开的数", async () => {
    const ui = await mount();
    expect(text(ui.q('main h1[data-role="agent-name"]'))).toBe("Ehecatl");
    expect(text(ui.q('[data-role="days-together"]'))).toBe("相处第 214 天");
    const numbers = ui.all<HTMLAnchorElement>('[data-role="counts"] a');
    expect(numbers.map(text)).toEqual(["5件往事", "4条关于你", "2条核心"]);
    expect(numbers.map((link) => link.getAttribute("href"))).toEqual(["#/memories", "#/user", "#/self"]);
    expect(ui.all("main h2").map(text)).toEqual(["等你的事", "最近改动", "编程工具", "设备与同步"]);
  });

  it("编程工具：通与不通都写成文字，不通的用琥珀字，没有圆点", async () => {
    const ui = await mount();
    const hosts = rows(ui.q('[data-section="hosts"]'));
    expect(hosts.map((row) => text(row.querySelector(".gleanit-row-date")))).toEqual(["通", "未接上 · 3 天前见过"]);
    expect(hosts.map((row) => row.querySelector(".is-amber") !== null)).toEqual([false, true]);
    expect(ui.all(".gleanit-dot, .gleanit-ring, .gleanit-state i")).toHaveLength(0);
    expect(text(ui.q('[data-section="hosts"] .gleanit-state'))).toBe("1 个通着");
  });

  it("等你的事：逐件列出并指向那一页；他想先问的也在这里", async () => {
    const ui = await mount();
    const card = ui.q('[data-section="pending"]');
    expect(text(card.querySelector(".gleanit-state.is-amber"))).toBe("1 件");
    expect(text(rows(card)[0] ?? null)).toContain("1 处变化等你看");
    expect(card.querySelector("a")?.getAttribute("href")).toBe("#/changes");
    expect(text(card.querySelector('[data-role="bring-up"]'))).toBe("下次见面他想先问：溢出那部分做完了吗");
  });

  it("等你的事为零时卡片还在，说明什么时候会有", async () => {
    const data = fullFixture();
    data.overview.pending = { disclosures: 0, approvals: 0 };
    data.self.lately.bring_up = null;
    const ui = await mount({ api: new FakeApi(data) });
    const card = ui.q('[data-section="pending"]');
    expect(text(card)).toContain("他变了、有事要你拍板时，会出现在这里。");
    expect(rows(card)).toHaveLength(0);
    expect(card.querySelector(".is-amber")).toBeNull();
  });

  it("最近改动列出最新的几条，去处是改动记录", async () => {
    const ui = await mount();
    const card = ui.q('[data-section="recent"]');
    expect(rows(card)).toHaveLength(5);
    expect(text(rows(card)[1] ?? null)).toContain("你 · 改");
    expect(card.querySelector("a")?.getAttribute("href")).toBe("#/audit");
    expect(ui.api.callsTo("sea_audit")[0]?.params).toEqual({ limit: 6 });
  });

  it("刚装好：第 1 天，没有编程工具时写明怎么接，也没有事在等你", async () => {
    const ui = await mount({ api: new FakeApi(freshFixture()) });
    expect(text(ui.q('[data-role="days-together"]'))).toBe("相处第 1 天");
    const hosts = ui.q('[data-section="hosts"]');
    expect(text(hosts)).toContain("还没有接上任何编程工具");
    expect(text(hosts.querySelector(".gleanit-code-chip"))).toBe("glit connect");
    expect(text(ui.q('[data-section="pending"] .gleanit-state'))).toBe("没有");
    expect(text(ui.q('[data-section="recent"]'))).toContain("还没有任何写入");
    expect(text(ui.q('[data-section="sync"] .gleanit-state'))).toBe("仅本机");
  });
});

describe("他是谁：名字与自述、核心价值、性情、底线", () => {
  it("名字、自述在最前；核心价值每行一条，右边是自何时起", async () => {
    const ui = await mount({ hash: "#/self" });
    expect(text(ui.q('[data-entry="name"]'))).toBe("Ehecatl");
    expect(text(ui.q('[data-entry="soul"]'))).toBe("我说话直接，先说结论。");
    const values = rows(ui.q('[data-role="core-values"]'));
    expect(values.map((row) => text(row.querySelector(".gleanit-row-text")))).toEqual(["先把问题想清楚，再动手", "不附和"]);
    expect(text(values[0]?.querySelector("time") ?? null)).toMatch(/^\d{4}-\d{2}-\d{2}$/u);
    expect(rows(ui.q('[data-role="temperament"]'))).toHaveLength(1);
  });

  it("性情和自带的约束各低一级，跟在所属的那张纸里", async () => {
    const ui = await mount({ hash: "#/self" });
    expect(ui.all("main h2").map(text)).toEqual(["核心价值", "底线"]);
    expect(ui.all("main h3").map(text)).toEqual(["性情", "自带的约束"]);
  });

  it("一条核心价值：便笺写明它的理由与证据", async () => {
    const ui = await mount({ hash: "#/self" });
    press(ui.q('[data-entry="cv-2"] .gleanit-pick'));
    expect(text(ui.q('[data-role="provenance-lead"]'))).toBe("他没有写下为什么。");
    expect(text(ui.q('[data-role="provenance-events"]'))).toContain("把「不附和」升为核心");
    press(ui.q('[data-entry="cv-1"] .gleanit-pick'));
    expect(ui.q('[data-entry="cv-1"]').classList.contains("is-current")).toBe(true);
    expect(ui.q('[data-entry="cv-1"] .gleanit-pick').getAttribute("aria-current")).toBe("true");
    expect(text(ui.q('[data-role="provenance-lead"]'))).toBe("仓促动手的那几次都返了工。");
    expect(text(ui.q('[data-role="provenance-facts"]'))).toContain("9 次相处");
    expect(document.activeElement).toBe(ui.q('[data-entry="cv-1"] .gleanit-pick'));
  });

  it("什么都还没有：整页说明他为什么是空的，下一步做什么", async () => {
    const ui = await mount({ api: new FakeApi(freshFixture()), hash: "#/self" });
    const situation = ui.q('[data-situation="self-empty"]');
    expect(text(situation.querySelector("h2"))).toBe("他还没有长出自己的样子");
    expect(situation.querySelectorAll('[data-role="situation-steps"] li')).toHaveLength(3);
    expect(situation.querySelector("a")?.getAttribute("href")).toBe("#/hosts");
  });

  it("底线带编号，由他自己写：选一条写明何时立下、为什么；没有可改的控件", async () => {
    const ui = await mount({ hash: "#/self" });
    const directives = rows(ui.q('[data-role="directives"]'));
    expect(directives).toHaveLength(2);
    expect(text(directives[0]?.querySelector(".gleanit-row-no") ?? null)).toBe("01");
    expect(ui.all('[data-section="directives"] :is(input, textarea, form, [data-write])')).toHaveLength(0);
    press(ui.q('[data-entry="dir-1"] .gleanit-pick'));
    expect(text(ui.q('[data-role="provenance-title"]'))).toBe("不替我做不可逆的决定");
    expect(text(ui.q('[data-role="provenance-lead"]'))).toBe("他说：做错了没法重来。");
  });

  it("自带的约束列在底线之下，只读", async () => {
    const ui = await mount({ hash: "#/self" });
    const deployment = ui.q('[data-role="deployment"]');
    expect(deployment.querySelectorAll("dt")).toHaveLength(1);
    expect(deployment.querySelectorAll("button, input, textarea")).toHaveLength(0);
  });

  it("他还没立底线：说清由他自己写，不催任何人", async () => {
    const ui = await mount({ api: new FakeApi(freshFixture()), hash: "#/self" });
    const situation = ui.q('[data-situation="baseline-empty"]');
    expect(text(situation.querySelector("h3"))).toBe("他还没有立下底线");
    expect(situation.querySelector(".is-amber")).toBeNull();
  });
});

describe("最近的变化：每一条连着长出它的相处", () => {
  it("每行写明证据与落点；还没告诉过你的那一条带琥珀色的「等你看」", async () => {
    const ui = await mount({ hash: "#/changes" });
    const changes = rows(ui.q('[data-role="changes"]'));
    expect(changes).toHaveLength(2);
    expect(text(changes[0]?.querySelector(".gleanit-row-meta") ?? null)).toBe("3 次相处，跨 12 天落在「不附和」等你看");
    expect(text(changes[0]?.querySelector(".gleanit-state.is-amber") ?? null)).toBe("等你看");
    expect(changes[1]?.querySelector(".is-amber")).toBeNull();
    expect(text(changes[1] ?? null)).toContain("没有附带证据");
    expect(text(ui.q('[data-role="view-state"]'))).toBe("1 处变化等你看");
  });

  it("便笺上是证据链：哪几次相处，和它落在哪一条上", async () => {
    const ui = await mount({ hash: "#/changes" });
    expect(text(ui.q('[data-role="provenance-title"]'))).toBe("把「不附和」升为核心");
    expect(text(ui.q('[data-role="provenance-lead"]'))).toBe("这次变化落在「不附和」上。");
    expect(ui.all('[data-role="provenance-events"] .gleanit-timeline-item')).toHaveLength(3);
    press(ui.q('[data-entry="chg-1"] .gleanit-pick'));
    expect(ui.all('[data-role="provenance-events"]')).toHaveLength(0);
  });

  it("没有变化时是一段说明", async () => {
    const data = fullFixture();
    data.self.changes = [];
    const ui = await mount({ api: new FakeApi(data), hash: "#/changes" });
    expect(text(ui.q('[data-situation="changes-empty"]'))).toContain("他最近没有变");
  });
});

describe("关于你：偏好与事实", () => {
  it("偏好在前，事实在后，各带说明与条数", async () => {
    const ui = await mount({ hash: "#/user" });
    const [preferences, facts] = [ui.q('[data-section="preferences"]'), ui.q('[data-section="facts"]')];
    expect(ui.all("main h2").map(text)).toEqual(["偏好", "事实"]);
    expect(text(preferences.querySelector(".gleanit-panel-note"))).toBe("他照着做");
    expect(text(facts.querySelector(".gleanit-panel-note"))).toBe("他据此理解你");
    expect(text(facts.querySelector(".gleanit-panel-head"))).toContain("2 条");
    expect(rows(preferences)).toHaveLength(2);
    expect(rows(facts)).toHaveLength(2);
  });

  it("你亲手改过的条目带琥珀色的「你说的」", async () => {
    const ui = await mount({ hash: "#/user" });
    expect(text(ui.q('[data-entry="pref-2"] [data-mark="owner"]'))).toBe("你说的");
    expect(ui.q('[data-entry="pref-2"] [data-mark="owner"]').classList.contains("is-amber")).toBe(true);
    expect(ui.all('[data-entry="pref-1"] [data-mark="owner"]')).toHaveLength(0);
  });

  it("选中一条：便笺上有三个固定动作，写明来处与有没有被纠正过", async () => {
    const ui = await mount({ hash: "#/user" });
    press(ui.q('[data-entry="fact-2"] .gleanit-pick'));
    await settle();
    const actions = Array.from(ui.aside.querySelectorAll('[data-role="entry-actions"] button'));
    expect(actions.map(text)).toEqual(["改", "不主动提", "抹除"]);
    expect(ui.api.callsTo("sea_memory").at(-1)?.params).toEqual({ id: "fact-2" });
    const facts = text(ui.q('[data-role="provenance-facts"]'));
    expect(facts).toContain("Claude Code");
    expect(facts).toContain("被纠正过 1 次");
    expect(ui.all('[data-role="provenance-events"] .gleanit-timeline-item')).toHaveLength(2);
    expect(ui.all('[data-role="provenance-events"] .gleanit-timeline-item.is-amber')).toHaveLength(1);
  });

  it("来历读不出来时，便笺照常显示已经知道的部分", async () => {
    const api = new FakeApi();
    api.failNext("sea_memory", "NOT_FOUND", "这一条已经不在了。");
    const ui = await mount({ api, hash: "#/user" });
    expect(text(ui.q('[data-role="provenance-title"]'))).toBe("回答先给结论，再给理由。");
    expect(text(ui.q('[data-role="provenance-lead"]'))).toContain("读不出来");
    expect(ui.all('[data-role="entry-actions"] button')).toHaveLength(3);
  });

  it("两组都空：整页说明；只空一组：那一组里说明", async () => {
    const empty = await mount({ api: new FakeApi(freshFixture()), hash: "#/user" });
    expect(text(empty.q('[data-situation="user-empty"] h2'))).toBe("他还没有记下关于你的事");

    const data = fullFixture();
    data.preferences = [];
    const half = await mount({ api: new FakeApi(data), hash: "#/user" });
    expect(text(half.q('[data-section="preferences"] [data-situation="preferences-empty"]'))).toContain(
      "他还没有记下你的偏好",
    );
    expect(rows(half.q('[data-section="facts"]'))).toHaveLength(2);
  });
});

describe("你们之间：一起走过的，和共同的承诺", () => {
  it("一起走过的在前，带来历；承诺一行一条", async () => {
    const ui = await mount({ hash: "#/us" });
    expect(text(ui.q('[data-section="moments"] .gleanit-row'))).toContain("他回想你们的相处时写下的");
    expect(rows(ui.q('[data-role="commitments"]')).map(text)).toEqual(["大决策要判断，不要附和", "记错了就改，不争辩"]);
  });

  it("选中一条承诺，便笺写明它属于哪一段关系和他眼里的对方；承诺没有动作", async () => {
    const ui = await mount({ hash: "#/us" });
    press(ui.q('[data-entry="rel-owner:1"] .gleanit-pick'));
    expect(text(ui.q('[data-role="provenance-title"]'))).toBe("记错了就改，不争辩");
    expect(text(ui.aside)).toContain("他眼里的你");
    expect(text(ui.aside)).toContain("做决定之前喜欢先听反对意见");
    expect(ui.all('[data-role="entry-actions"]')).toHaveLength(0);
  });

  it("都还没有时各写一段说明，亲手写的框仍然在", async () => {
    const ui = await mount({ api: new FakeApi(freshFixture()), hash: "#/us" });
    expect(text(ui.q('[data-situation="commitments-empty"]'))).toContain("你们还没有共同的承诺");
    expect(text(ui.q('[data-role="moments-empty"]'))).toContain("你也可以先写一条");
    expect(ui.all('[data-role="us-writer"]')).toHaveLength(1);
  });
});

describe("相处方式：一根刻度", () => {
  it("全站唯一的滑杆：左端他自己，右端你们，下限之外去不了", async () => {
    const ui = await mount({ hash: "#/ways" });
    const scales = ui.all<HTMLInputElement>('input[type="range"]');
    expect(scales).toHaveLength(1);
    const scale = scales[0];
    expect(scale?.value).toBe("38");
    expect(scale?.min).toBe("0");
    // 下限 20：他至少留 20 给自己，所以刻度最多到 80。
    expect(scale?.max).toBe("80");
    expect(scale?.getAttribute("aria-valuetext")).toBe("他自己 62，你们 38");
    expect(text(ui.q('[data-role="focus-readout"]'))).toBe("他自己 6238 你们");
    const style = ui.q<HTMLElement>('[data-role="scale"]').style;
    expect(style.getPropertyValue("--gleanit-scale-limit")).toBe("80");
    expect(style.getPropertyValue("--gleanit-scale-value")).toBe("38");
    expect(ui.all('[data-role="scale-limit"]')).toHaveLength(1);
    expect(text(ui.q('[data-role="focus-floor"]'))).toBe("斜线那一段他不会去：至少留 20 给自己。");
  });
});

describe("往事：搜索、筛选、列表与便笺", () => {
  it("一个搜索框、三个筛选、一份列表；第一条的全文与动作已经在便笺上", async () => {
    const ui = await mount({ hash: "#/memories" });
    expect(ui.all('input[type="search"]')).toHaveLength(1);
    const filters = ui.all('[data-role="memory-filter"] [role="radio"]');
    expect(filters.map(text)).toEqual(["全部", "不主动提", "已过期"]);
    expect(filters.map((option) => option.getAttribute("aria-checked"))).toEqual(["true", "false", "false"]);
    // 「全部」连不主动提和已过期的也算，行上各有标记。
    expect(ui.api.callsTo("sea_memories")[0]?.params).toEqual({ state: "all", limit: 50 });
    expect(ui.all('[data-role="memory-list"] .gleanit-row')).toHaveLength(5);
    expect(text(ui.q('[data-role="memory-total"]'))).toBe("共 5 件");
    expect(ui.q('[data-entry="mem-1"]').classList.contains("is-current")).toBe(true);
    expect(text(ui.q('[data-role="provenance-title"]'))).toBe("倾向于先写接口契约，再写实现。");
    const facts = text(ui.q('[data-role="provenance-facts"]'));
    expect(facts).toContain("来历");
    expect(facts).toContain("生效");
    expect(Array.from(ui.aside.querySelectorAll('[data-role="entry-actions"] button')).map(text)).toEqual([
      "改",
      "不主动提",
      "抹除",
    ]);
  });

  it("选另一条：便笺换成它的全文与经过，焦点留在那一条", async () => {
    const ui = await mount({ hash: "#/memories" });
    press(ui.q('[data-entry="mem-5"] .gleanit-pick'));
    await settle();
    expect(text(ui.q('[data-role="provenance-title"]'))).toBe("发布前一天不合并大改动。");
    expect(ui.all('[data-role="memory-list"] .is-current')).toHaveLength(1);
    expect(text(ui.q('[data-role="provenance-facts"]'))).toContain("来自你在 SayIt 里说的话");
    expect(text(ui.q('[data-role="provenance-facts"]'))).toContain("没有经过核实");
    expect(document.activeElement).toBe(ui.q('[data-entry="mem-5"] .gleanit-pick'));
  });

  it("事情发生的时间与记下的时间分开写", async () => {
    const data = fullFixture();
    Object.assign(data.memories[0] ?? {}, { happens_from_ms: new Date(2026, 9, 1).getTime(), happens_until_ms: new Date(2026, 9, 7).getTime() });
    const ui = await mount({ api: new FakeApi(data), hash: "#/memories" });
    expect(text(ui.q('[data-entry="mem-1"]'))).toContain("发生在 2026-10-01 到 2026-10-07");
    expect(text(ui.q('[data-role="provenance-facts"]'))).toContain("2026-10-01 到 2026-10-07");
  });

  it("筛选按状态重新读取，方向键在三个之间移动", async () => {
    const ui = await mount({ hash: "#/memories" });
    press(ui.q('[data-role="memory-filter"] [data-choice="muted"]'));
    await settle();
    expect(ui.api.callsTo("sea_memories").at(-1)?.params).toEqual({ state: "muted", limit: 50 });
    expect(ui.all('[data-role="memory-list"] .gleanit-row')).toHaveLength(1);
    expect(text(ui.q('[data-entry="mem-3"] [data-mark="muted"]'))).toBe("不主动提");
    expect(ui.q('[data-choice="muted"]').getAttribute("aria-checked")).toBe("true");

    ui.q('[data-choice="muted"]').dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowRight", bubbles: true }));
    await settle();
    expect(ui.api.callsTo("sea_memories").at(-1)?.params).toEqual({ state: "expired", limit: 50 });
    expect(document.activeElement).toBe(ui.q('[data-choice="expired"]'));
    expect(text(ui.q('[data-entry="mem-4"]'))).toContain("已过期");
  });

  it("搜索：停手之后才读取，结果为空时说明并可以清空", async () => {
    const ui = await mount({ hash: "#/memories" });
    const search = ui.q<HTMLInputElement>('[data-role="memory-search"]');
    type(search, "咖");
    type(search, "咖啡因");
    await vi.waitFor(() =>
      expect(ui.api.callsTo("sea_memories").at(-1)?.params).toEqual({ query: "咖啡因", state: "all", limit: 50 }),
    );
    // 两次击键只读取一次。
    expect(ui.api.callsTo("sea_memories")).toHaveLength(2);
    await settle();
    const empty = ui.q('[data-situation="memories-no-match"]');
    expect(text(empty)).toContain("没有找到「咖啡因」");

    empty.querySelector<HTMLButtonElement>('[data-role="situation-action"]')?.click();
    await settle();
    expect(search.value).toBe("");
    expect(ui.all('[data-role="memory-list"] .gleanit-row')).toHaveLength(5);
    expect(document.activeElement).toBe(search);
  });

  it("结果按页读取：有下一页时给一个「再看」按钮，而不是无限的单列", async () => {
    const data = fullFixture();
    const base = data.memories[0];
    if (!base) throw new Error("fixture 缺少往事");
    data.memories = Array.from({ length: 60 }, (_, index) => ({
      ...base,
      id: `bulk-${index}`,
      text: `第 ${index + 1} 件合成的往事。`,
      since_ms: NOW - index * DAY,
    }));
    const ui = await mount({ api: new FakeApi(data), hash: "#/memories" });
    expect(ui.all('[data-role="memory-list"] .gleanit-row')).toHaveLength(50);
    expect(text(ui.q('[data-role="memory-shown"]'))).toBe("已显示 50 / 60");
    const more = ui.q<HTMLButtonElement>('[data-action="load-more"]');
    expect(text(more)).toBe("再看 10 件");
    more.click();
    await settle();
    expect(ui.api.callsTo("sea_memories").at(-1)?.params).toEqual({ state: "all", cursor: "50", limit: 50 });
    expect(ui.all('[data-role="memory-list"] .gleanit-row')).toHaveLength(60);
    expect(ui.all('[data-action="load-more"]')).toHaveLength(0);
    expect(ui.said()).toContain("又读出 10 件");
  });

  it("还没有任何往事：整页说明它们从哪里来", async () => {
    const ui = await mount({ api: new FakeApi(freshFixture()), hash: "#/memories" });
    const situation = ui.q('[data-situation="memories-empty"]');
    expect(text(situation.querySelector("h2"))).toBe("他还没有任何往事");
    expect(situation.querySelectorAll('[data-role="situation-steps"] li')).toHaveLength(3);
    expect(ui.all('[data-role="memory-list"]')).toHaveLength(0);
  });

  it("某一组为空时说明那一组是什么", async () => {
    const data = fullFixture();
    data.memories = data.memories.filter((entry) => !entry.muted);
    const ui = await mount({ api: new FakeApi(data), hash: "#/memories" });
    ui.q<HTMLButtonElement>('[data-choice="muted"]').click();
    await settle();
    expect(text(ui.q('[data-situation="memories-none-muted"]'))).toContain("没有不主动提的往事");
  });

  it("带着一条往事的 id 进来：直接打开它", async () => {
    const ui = await mount({ hash: "#/memories/mem-5" });
    expect(text(ui.q('[data-role="provenance-title"]'))).toBe("发布前一天不合并大改动。");
    expect(ui.q('[data-entry="mem-5"]').classList.contains("is-current")).toBe(true);
  });
});

describe("编程工具：接上的每个一张纸，四项检查排成一排", () => {
  it("四项的顺序固定：送核心、送往事、收新事、压缩后不丢", async () => {
    const ui = await mount({ hash: "#/hosts" });
    const host = ui.q('[data-host="claude-code"]');
    expect(text(host.querySelector("h2"))).toBe("Claude Code");
    expect(text(host.querySelector(".gleanit-panel-aside"))).toBe("2.1.4已接上");
    const checks = Array.from(host.querySelectorAll<HTMLElement>('[data-role="host-checks"] > [data-check]'));
    expect(checks.map((check) => check.dataset["check"])).toEqual(["core", "recall", "signal", "compaction"]);
    expect(checks.map((check) => text(check.querySelector("h3")))).toEqual(["送核心", "送往事", "收新事", "压缩后不丢"]);
  });

  it("通的只写「通」，不通的是琥珀字加下一步", async () => {
    const ui = await mount({ hash: "#/hosts" });
    const ok = ui.q('[data-host="claude-code"] [data-check="core"]');
    expect(text(ok.querySelector(".gleanit-state.is-ice"))).toBe("通");
    expect(ok.querySelector("p")).toBeNull();
    const broken = ui.q('[data-host="claude-code"] [data-check="signal"]');
    expect(text(broken.querySelector(".gleanit-state.is-amber"))).toBe("不通");
    expect(text(broken.querySelector("p"))).toContain("glit connect");
    expect(text(ui.q('[data-role="view-state"]'))).toBe("1 步不通");
  });

  it("没接上的收在一张纸里，一行一个，怎么接只说一遍", async () => {
    const ui = await mount({ hash: "#/hosts" });
    const others = ui.q('[data-section="others"]');
    expect(rows(others).map((row) => text(row.querySelector(".gleanit-state")))).toEqual(["装了，没接上", "这台设备上没有"]);
    expect(others.querySelectorAll('[data-role="host-checks"], [data-role="host-access"]')).toHaveLength(0);
    expect(text(others.querySelector(".gleanit-cmd-text"))).toBe("glit connect");
    expect(text(ui.q('[data-section="doctor"] .gleanit-cmd-text'))).toBe("glit doctor");
  });

  it("选中一项检查，便笺写明它查的是什么和后台程序报告了什么", async () => {
    const ui = await mount({ hash: "#/hosts" });
    press(ui.q('[data-entry="claude-code:core"] .gleanit-pick'));
    expect(text(ui.aside)).toContain("核心与底线在每次调用之前送达。");
    press(ui.q('[data-entry="claude-code:signal"] .gleanit-pick'));
    expect(text(ui.q('[data-role="provenance-title"]'))).toBe("Claude Code · 收新事");
    expect(text(ui.q('[data-role="provenance-lead"]'))).toBe("聊完一轮，把新的事收回来。");
    expect(text(ui.aside)).toContain("下一步");
  });

  it("一个编程工具都没有：整页说明怎么接", async () => {
    const ui = await mount({ api: new FakeApi(freshFixture()), hash: "#/hosts" });
    const situation = ui.q('[data-situation="hosts-empty"]');
    expect(text(situation.querySelector("h2"))).toBe("还没有接上任何编程工具");
    expect(text(situation.querySelector(".gleanit-cmd-text"))).toBe("glit connect");
    expect(text(ui.q('[data-role="view-state"]'))).toBe("还没有接上");
  });
});

describe("设备：这台在最上，其余按最近在线排序", () => {
  it("这台设备与同步并排在最上；其余设备最近在线的在前", async () => {
    const ui = await mount({ hash: "#/devices" });
    const top = ui.q('[data-role="this-device"]');
    expect(text(top.querySelector("h2"))).toBe("书房的台式机");
    expect(text(top)).toContain("这一台");
    expect(text(top.querySelector('[data-section="hub"] .gleanit-state.is-ice'))).toBe("连着");
    const rows = ui.all('[data-role="other-devices"] .gleanit-row');
    // fixture 里旧笔记本排在前面；界面按最近在线重排。
    expect(rows.map((row) => text(row.querySelector(".gleanit-row-text")))).toEqual(["随身的笔记本", "旧笔记本"]);
    // 这台设备不在「其余」里，也没有吊销自己的按钮。
    expect(ui.all('[data-action="revoke"]')).toHaveLength(2);
    expect(top.querySelectorAll('[data-action="revoke"]')).toHaveLength(0);
  });

  it("便笺写明这台设备何时加入、何时在线、标识是什么", async () => {
    const ui = await mount({ hash: "#/devices" });
    const facts = text(ui.q('[data-role="provenance-facts"]'));
    expect(facts).toContain("加入");
    expect(facts).toContain("2026-11-28 07:30");
    expect(facts).toContain("dev-laptop");
  });

  it("只有这一台：说明怎么再加一台", async () => {
    const ui = await mount({ api: new FakeApi(freshFixture()), hash: "#/devices" });
    expect(text(ui.q('[data-situation="devices-only-this"]'))).toContain("他只在这台设备上");
    expect(text(ui.q('[data-section="others"] .gleanit-cmd-text'))).toBe("glit pair start");
    expect(text(ui.q('[data-section="hub"] .gleanit-state'))).toBe("没有接");
  });
});

describe("改动记录：按天分组的时间线", () => {
  it("每条一行：时间、动作、对象、谁；今天的在最上", async () => {
    const ui = await mount({ hash: "#/audit" });
    expect(ui.all(".gleanit-day").map(text)).toEqual(["11 月 28 日 · 今天", "11 月 27 日 · 昨天", "11 月 2 日", "10 月 29 日"]);
    const entries = rows(ui.q('[data-role="audit-timeline"]'));
    expect(entries).toHaveLength(5);
    const first = entries[0];
    expect(text(first?.querySelector("time") ?? null)).toMatch(/^\d{2}:\d{2}$/u);
    expect(text(first?.querySelector(".gleanit-ledger-kind") ?? null)).toBe("记下");
    expect(text(first?.querySelector(".gleanit-pick") ?? null)).toBe("倾向于先写接口契约");
    expect(rows(ui.q("[data-day]"))).toHaveLength(2);
  });

  it("谁写的都写成字：你、他自己、自动判断", async () => {
    const ui = await mount({ hash: "#/audit" });
    const actor = (name: string): string => text(ui.q(`[data-actor="${name}"] .gleanit-ledger-actor`));
    expect([actor("owner"), actor("self"), actor("arbiter")]).toEqual(["你", "他自己", "自动判断"]);
  });

  it("选中一条，便笺显示它写入的完整内容", async () => {
    const ui = await mount({ hash: "#/audit" });
    press(ui.q('[data-entry="4"] .gleanit-pick'));
    await settle();
    expect(ui.api.callsTo("sea_memory").at(-1)?.params).toEqual({ id: "pref-2" });
    expect(text(ui.aside)).toContain("评审代码时直说问题，不铺垫。");
    expect(ui.aside.querySelector("a")?.getAttribute("href")).toBe("#/memories/pref-2");
    expect(text(ui.q('[data-role="provenance-facts"]'))).toContain("改");
  });

  it("它写的那一条已经不在了：便笺照实说", async () => {
    const ui = await mount({ hash: "#/audit" });
    ui.q<HTMLButtonElement>('[data-entry="1"] .gleanit-pick').click();
    await settle();
    expect(text(ui.q('[data-role="provenance-lead"]'))).toContain("已经不在了");
  });

  it("还没有任何写入：整页说明这里会记下什么", async () => {
    const ui = await mount({ api: new FakeApi(freshFixture()), hash: "#/audit" });
    expect(text(ui.q('[data-situation="audit-empty"] h2'))).toBe("还没有任何写入");
  });
});
