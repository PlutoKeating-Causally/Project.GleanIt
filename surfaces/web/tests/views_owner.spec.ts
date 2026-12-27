// 归你的几处：每个工具的开关、亲手写的一条、他的自述、外部来源、不离开这台机器的词。
import { describe, expect, it, vi } from "vitest";
import { FakeApi } from "./fake_api.js";
import { mount, press, settle, submit, type } from "./harness.js";

describe("看多少，你来拨", () => {
  it("状态写成一句话；拨一个就改一个，沿用的标记随之去掉", async () => {
    const ui = await mount({ hash: "#/hosts" });
    const card = (): HTMLElement => ui.q('[data-host="claude-code"]');
    const panel = (): HTMLElement => ui.q('[data-host="claude-code"] [data-role="host-access"]');
    expect(panel().dataset["origin"]).toBe("carried_over");
    expect(card().textContent).toContain("沿用以前的范围");
    press(ui.q('[data-host="claude-code"] [data-access="products"]'));
    await settle();
    expect(ui.api.callsTo("sea_host_access_set")).toEqual([
      { method: "sea_host_access_set", params: { host: "claude-code", category: "products", allowed: false } },
    ]);
    expect(panel().querySelector('[data-role="access-summary"]')?.textContent).toBe(
      "看得到：他是谁、关于你的、你们之间的、往事。看不到：SayIt 与 JellIt 来的。能记下新的。",
    );
    expect(card().textContent).not.toContain("沿用以前的范围");
    expect(ui.said()).toContain("关上了");
  });

  it("「就这样」只确认，不改范围；没接上的工具不摆开关", async () => {
    const ui = await mount({ hash: "#/hosts" });
    press(ui.q('[data-action="access-keep"]'));
    await settle();
    expect(ui.api.callsTo("sea_host_access_set")[0]?.params).toEqual({ host: "claude-code", allowed: true });
    expect(ui.all('[data-role="access-carried"]')).toHaveLength(0);
    expect(ui.all('[data-host="opencode"] [data-role="host-access"]')).toHaveLength(0);
  });

  it("没有改成就写明原因，开关停在原处", async () => {
    const api = new FakeApi();
    const ui = await mount({ api, hash: "#/hosts" });
    api.failNext("sea_host_access_set", "STORAGE_ERROR", "写不进去。");
    press(ui.q('[data-host="claude-code"] [data-access="past"]'));
    await settle();
    expect(ui.q('[data-role="access-error"]').textContent).toBe("没有改成：写不进去。");
    expect(ui.q('[data-host="claude-code"] [data-access="past"]').getAttribute("aria-pressed")).toBe("true");
  });
});

describe("你的产品：交回去的", () => {
  it("逐条列出原文；没点同意时给出去 SayIt 的那一步；没有「它往这里写」的开关", async () => {
    const api = new FakeApi();
    api.data.hosts.hosts.push({
      host: "sayit",
      name: "SayIt",
      installed: true,
      version: null,
      connected: true,
      checks: [],
      access: { myself: true, about_you: true, us: false, past: false, products: false, write: false, origin: "default" },
      giving: {
        product: "sayit",
        allowed: true,
        paired: false,
        stopped: false,
        paused: false,
        last_given_ms: null,
        items: [
          { kind: "alias", text: "「薛哥」指的是陈雪", refused: false },
          { kind: "preference", text: "住在江边", refused: true },
        ],
        refused: 1,
      },
    });
    const ui = await mount({ api, hash: "#/products" });
    const sayit = ui.q('[data-product="sayit"] [data-host="sayit"]');
    expect(sayit.querySelector('[data-role="access-summary"]')?.textContent).toBe(
      "交回去：他是谁、关于你的。不交：你们之间的、往事。",
    );
    expect(sayit.querySelector('[data-access="write"]')).toBeNull();
    expect(sayit.querySelector('[data-role="giving-items"]')?.textContent).toBe("「薛哥」指的是陈雪");
    expect(sayit.querySelector('[data-role="giving-pair"]')?.textContent).toContain("核对过六位数");
    // 编程工具那一页只有编程工具。
    await ui.go("#/hosts");
    expect(ui.all('[data-host="sayit"]')).toHaveLength(0);
  });
});

describe("接你的产品", () => {
  it("点一下就去浏览器同意；等着的时候自己看，六位数出来了能说一样", async () => {
    const api = new FakeApi();
    const tab = { opener: {}, location: { href: "" }, close: vi.fn() };
    const open = vi.spyOn(window, "open").mockReturnValue(tab as unknown as Window);
    const [jellit] = api.productRows.products;
    if (!jellit) throw new Error("没有 JellIt 这一行");
    api.onProduct = (act) => {
      if (act === "connect") {
        Object.assign(jellit, { state: "等你同意", buttons: [{ act: "cancel", label: "不接了", url: null }], waiting: true });
        api.productRows.open = "http://127.0.0.1:40000/start/x";
      } else {
        Object.assign(jellit, { state: "已接上", connected: true, code: null, buttons: [], waiting: false });
        api.productRows.open = null;
      }
    };
    const ui = await mount({ api, hash: "#/products" });
    const act = (name: string) => ui.q<HTMLButtonElement>(`[data-product="jellit"] [data-act="${name}"]`);
    act("connect").click();
    await vi.waitFor(() => expect(tab.location.href).toBe("http://127.0.0.1:40000/start/x"));
    expect(open).toHaveBeenCalledWith("", "_blank");

    Object.assign(jellit, { state: "要核对", code: "052039", buttons: [{ act: "same", label: "一样", url: null }] });
    await vi.waitFor(
      () => expect(ui.q('[data-product="jellit"] [data-role="product-code"]').textContent).toBe("052 039"),
      { timeout: 4_000 },
    );
    act("same").click();
    await vi.waitFor(() => expect(ui.q('[data-product="jellit"]').dataset["connected"]).toBe("true"));
    expect(api.calls.filter((call) => call.method === "sea_product_act").map((call) => call.params)).toEqual([
      { product: "jellit", act: "connect" },
      { product: "jellit", act: "same", code: "052039" },
    ]);
    open.mockRestore();
  });

  it("没有接成：先开的那一页关掉，原因写在这张卡片上", async () => {
    const api = new FakeApi();
    const tab = { opener: {}, location: { href: "" }, close: vi.fn() };
    const open = vi.spyOn(window, "open").mockReturnValue(tab as unknown as Window);
    const ui = await mount({ api, hash: "#/products" });
    api.failNext("sea_product_act", "UNAVAILABLE", "JellIt 没有回应。");
    press(ui.q('[data-product="jellit"] [data-act="connect"]'));
    await settle();
    expect(tab.close).toHaveBeenCalled();
    expect(ui.q('[data-product="jellit"] [data-role="product-problem"]').textContent).toBe("JellIt 没有回应。");
    expect(ui.all('[data-product="sayit"] [data-role="product-problem"]')).toHaveLength(0);
    open.mockRestore();
  });
});

describe("你们之间：亲手写一条", () => {
  it("写下以后就在列表里，选中着，来历写着是你写的", async () => {
    const ui = await mount({ hash: "#/us" });
    type(ui.q<HTMLTextAreaElement>('[data-role="us-writer-text"]'), "约好周五一起散步");
    submit(ui.q<HTMLFormElement>('[data-role="us-writer"]'));
    await settle();
    expect(ui.api.callsTo("sea_entry_add")[0]?.params).toEqual({ about: "us", text: "约好周五一起散步" });
    const row = ui.q('[data-section="moments"] .gleanit-row.is-current');
    expect(row.textContent).toContain("约好周五一起散步");
    expect(row.textContent).toContain("你在控制台写下的");
    expect(ui.q<HTMLTextAreaElement>('[data-role="us-writer-text"]').value).toBe("");
  });

  it("空着不写；没写成时字还在框里", async () => {
    const api = new FakeApi();
    const ui = await mount({ api, hash: "#/us" });
    submit(ui.q<HTMLFormElement>('[data-role="us-writer"]'));
    await settle();
    expect(api.callsTo("sea_entry_add")).toHaveLength(0);
    api.failNext("sea_entry_add", "STORAGE_ERROR", "写不进去。");
    type(ui.q<HTMLTextAreaElement>('[data-role="us-writer-text"]'), "一句话");
    submit(ui.q<HTMLFormElement>('[data-role="us-writer"]'));
    await settle();
    expect(ui.q('[data-role="us-writer-error"]').textContent).toBe("没有写成：写不进去。");
    expect(ui.q<HTMLTextAreaElement>('[data-role="us-writer-text"]').value).toBe("一句话");
  });
});

describe("他是谁：自述能改，每条问得到来历", () => {
  it("改自述，旧文先放进框里；改完选中它，来历换成你", async () => {
    const ui = await mount({ hash: "#/self" });
    press(ui.q('[data-action="about-edit"]'));
    const box = ui.q<HTMLTextAreaElement>('[data-role="about-writer-text"]');
    expect(box.value).toBe("我说话直接，先说结论。");
    type(box, "我说话直接，也肯听人说。");
    submit(ui.q<HTMLFormElement>('[data-role="about-writer"]'));
    await settle();
    expect(ui.api.callsTo("sea_self_write")[0]?.params).toEqual({ about: "我说话直接，也肯听人说。" });
    expect(ui.q('[data-entry="soul"]').textContent).toBe("我说话直接，也肯听人说。");
    expect(ui.aside.textContent).toContain("你在控制台写下的");
  });

  it("核心价值的便笺写着它从哪来", async () => {
    const ui = await mount({ hash: "#/self" });
    expect(ui.aside.textContent).toContain("他回想你们的相处时写下的");
  });

  it("长自述先收着，看全文再展开；标题、加粗、列表按原意排", async () => {
    const api = new FakeApi();
    const soul = api.data.self.identity.find((entry) => entry.id === "soul");
    if (!soul) throw new Error("fixture 缺少自述");
    soul.text = `# 我是谁\n\n**我说话直接。**\n\n- 先查再开口\n- 做完再说\n\n${"一句很长的话。".repeat(40)}`;
    const ui = await mount({ api, hash: "#/self" });
    expect(ui.q('[data-entry="soul"]').classList.contains("is-folded")).toBe(true);
    expect(ui.q(".gleanit-prose-heading").textContent).toBe("我是谁");
    expect(ui.q('[data-entry="soul"] strong').textContent).toBe("我说话直接。");
    expect(ui.all('[data-entry="soul"] li')).toHaveLength(2);
    press(ui.q('[data-action="about-unfold"]'));
    expect(ui.q('[data-entry="soul"]').classList.contains("is-folded")).toBe(false);
    expect(ui.q('[data-action="about-unfold"]').getAttribute("aria-expanded")).toBe("true");
    expect(document.activeElement).toBe(ui.q('[data-action="about-unfold"]'));
  });
});

describe("外部来源：加、读、不再读", () => {
  it("每处写明种类、读了多少、什么时候读的、哪里不通", async () => {
    const ui = await mount({ hash: "#/sources" });
    const [notes, handbook] = ui.all("[data-source]");
    expect(notes?.textContent).toContain("文件夹 · 12 篇");
    expect(notes?.textContent).toContain("2 小时前读过");
    expect(notes?.textContent).toContain("/home/you/notes");
    expect(handbook?.textContent).toContain("还没有读到");
    expect(handbook?.querySelector('[data-role="source-problem"]')?.textContent).toBe("这个密钥看不到这一页。");
  });

  it("加一个文件夹：空着不提交；没加上时字还在；加上之后框清空", async () => {
    const api = new FakeApi();
    const ui = await mount({ api, hash: "#/sources" });
    const field = (): HTMLInputElement => ui.q<HTMLInputElement>('[data-role="source-location"]');
    const send = async (): Promise<void> => {
      submit(ui.q<HTMLFormElement>('[data-role="source-form"]'));
      await settle();
    };
    await send();
    expect(api.callsTo("sea_source_add")).toHaveLength(0);
    expect(ui.q('[data-role="source-error"]').textContent).toBe("先填文件夹的位置。");

    api.failNext("sea_source_add", "INVALID_PARAMS", "这个文件夹不在这台机器上。");
    type(field(), "/home/you/papers");
    await send();
    expect(ui.q('[data-role="source-error"]').textContent).toBe("没有加上：这个文件夹不在这台机器上。");
    expect(field().value).toBe("/home/you/papers");

    await send();
    expect(api.callsTo("sea_source_add").at(-1)?.params).toEqual({ kind: "folder", location: "/home/you/papers" });
    expect(ui.all("[data-source]")).toHaveLength(3);
    expect(field().value).toBe("");
    expect(ui.said()).toBe("加上了。");
  });

  it("Notion 另要一个密钥：遮着写，只随这一次提交送出", async () => {
    const ui = await mount({ hash: "#/sources" });
    expect(ui.all('[data-role="source-token"]')).toHaveLength(0);
    press(ui.q('[data-role="source-kind"] [data-choice="notion"]'));
    const token = ui.q<HTMLInputElement>('[data-role="source-token"]');
    expect(token.type).toBe("password");
    type(ui.q<HTMLInputElement>('[data-role="source-location"]'), "https://www.notion.so/page");
    submit(ui.q<HTMLFormElement>('[data-role="source-form"]'));
    await settle();
    expect(ui.api.callsTo("sea_source_add")).toHaveLength(0);
    expect(ui.q('[data-role="source-error"]').textContent).toBe("先填集成的密钥。");
    type(ui.q<HTMLInputElement>('[data-role="source-token"]'), "synthetic-token");
    submit(ui.q<HTMLFormElement>('[data-role="source-form"]'));
    await settle();
    expect(ui.api.callsTo("sea_source_add")[0]?.params).toEqual({
      kind: "notion",
      location: "https://www.notion.so/page",
      token: "synthetic-token",
    });
    expect(ui.q<HTMLInputElement>('[data-role="source-token"]').value).toBe("");
  });

  it("现在读一遍", async () => {
    const ui = await mount({ hash: "#/sources" });
    press(ui.q('[data-source="src-2"] [data-action="source-read"]'));
    await settle();
    expect(ui.api.callsTo("sea_source_read")[0]?.params).toEqual({ id: "src-2" });
    expect(ui.all('[data-role="source-problem"]')).toHaveLength(0);
    expect(document.activeElement).toBe(ui.q('[data-source="src-2"] [data-action="source-read"]'));
    expect(ui.said()).toBe("「项目手册」重读了。");
  });

  it("不再读：要再确认一次，取消就什么都不变", async () => {
    const ui = await mount({ hash: "#/sources" });
    const ask = (): void => press(ui.q('[data-source="src-1"] [data-action="source-remove"]'));
    const inDialog = (role: string): HTMLElement => {
      const found = document.querySelector<HTMLElement>(`dialog [data-role="${role}"]`);
      if (!found) throw new Error(`对话框里没有 ${role}`);
      return found;
    };
    ask();
    expect(document.querySelector("dialog")?.textContent).toContain("内容和密钥一起从这台机器删掉");
    press(inDialog("dialog-cancel"));
    await settle();
    expect(ui.api.callsTo("sea_source_remove")).toHaveLength(0);
    ask();
    submit(document.querySelector<HTMLFormElement>("dialog form") as HTMLFormElement);
    await settle();
    expect(ui.api.callsTo("sea_source_remove")[0]?.params).toEqual({ id: "src-1" });
    expect(ui.all("[data-source]")).toHaveLength(1);
    expect(document.activeElement).toBe(ui.q("main h1"));
  });
});

describe("设置：送出去之前", () => {
  it("看得到上次送出去的样子", async () => {
    const ui = await mount({ hash: "#/settings" });
    expect(ui.all('[data-role="sent-text"]')).toHaveLength(0);
    press(ui.q('[data-role="sent-open"]'));
    expect(ui.q('[data-role="sent-text"]').textContent).toContain("⟦NAME_1⟧下周搬家");
  });
});

describe("设置：不离开这台机器的词", () => {
  it("能加能去", async () => {
    const ui = await mount({ hash: "#/settings" });
    press(ui.q('[data-drop-term="栗子路"]'));
    await settle();
    expect(ui.all("[data-drop-term]")).toHaveLength(0);
    type(ui.q<HTMLTextAreaElement>('[data-role="private-writer-text"]'), "青鸟计划");
    submit(ui.q<HTMLFormElement>('[data-role="private-writer"]'));
    await settle();
    expect(ui.api.callsTo("sea_private_term_set").map((call) => call.params)).toEqual([
      { text: "栗子路", keep: false },
      { text: "青鸟计划", keep: true },
    ]);
    expect(ui.q("[data-drop-term]").dataset["dropTerm"]).toBe("青鸟计划");
  });
});
