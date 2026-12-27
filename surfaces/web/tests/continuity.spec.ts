// 离开再回来、断线再连上、一处失败之后：眼前的东西要和后台一致，写到一半的字要还在。
import { describe, expect, it } from "vitest";
import { FakeApi, fullFixture, NOW } from "./fake_api.js";
import { mount, press, settle, submit, type, type Mounted } from "./harness.js";

const text = (element: Element | null): string => element?.textContent ?? "";
const note = (ui: Mounted, selector: string): HTMLElement => {
  const found = ui.aside.querySelector<HTMLElement>(selector);
  if (!found) throw new Error(`便笺里找不到 ${selector}`);
  return found;
};
const pick = async (ui: Mounted, id: string): Promise<void> => {
  press(ui.q(`[data-entry="${id}"] .gleanit-pick`));
  await settle();
};

/** 断线中做一次写动作（它会失败），再连上。 */
async function reconnect(ui: Mounted, write: () => void): Promise<void> {
  ui.api.down = true;
  write();
  await settle();
  ui.api.down = false;
  const retry = ui.root.querySelector<HTMLElement>('[data-action="reconnect"]');
  if (!retry) throw new Error("没有进入断线状态");
  press(retry);
  await settle();
  await settle();
}

describe("断线再连上", () => {
  it("从别的页带着编号过来、又改选了一条：写到一半的字还在", async () => {
    const ui = await mount({ hash: "#/memories/mem-5" });
    await pick(ui, "mem-2");
    press(note(ui, '[data-action="edit"]'));
    type(note(ui, "textarea") as HTMLTextAreaElement, "写到一半");
    await reconnect(ui, () => submit(note(ui, "form") as HTMLFormElement));
    expect(ui.root.dataset["connection"]).toBe("online");
    expect(ui.q('[data-entry="mem-2"]').classList.contains("is-current")).toBe(true);
    expect((note(ui, "textarea") as HTMLTextAreaElement).value).toBe("写到一半");
  });

  it("往下翻过的页还在", async () => {
    const data = fullFixture();
    const [sample] = data.memories;
    if (!sample) throw new Error("夹具里没有往事");
    data.memories = Array.from({ length: 60 }, (_, at) => ({ ...sample, id: `m-${at}`, text: `第 ${at} 件`, since_ms: NOW - at * 1000 }));
    const ui = await mount({ api: new FakeApi(data), hash: "#/memories" });
    press(ui.q('[data-action="load-more"]'));
    await settle();
    await pick(ui, "m-55");
    await reconnect(ui, () => press(note(ui, '[data-action="mute"]')));
    expect(ui.all('[data-role="memory-list"] .gleanit-row')).toHaveLength(60);
    expect(ui.q('[data-entry="m-55"]').classList.contains("is-current")).toBe(true);
  });
});

describe("离开再回来", () => {
  it("关于你：不主动提的偏好仍标着，来历仍在，再点一次是恢复", async () => {
    const ui = await mount({ hash: "#/user" });
    const id = ui.q('[data-section="preferences"] [data-entry]').dataset["entry"] ?? "";
    press(note(ui, '[data-action="mute"]'));
    await settle();
    await ui.go("#/audit");
    await ui.go("#/user");
    await settle();
    expect(text(ui.q(`[data-entry="${id}"] [data-mark="muted"]`))).toBe("不主动提");
    expect(text(note(ui, '[data-role="provenance-facts"]'))).toContain("来历");
    press(note(ui, '[data-action="mute"]'));
    await settle();
    expect(ui.api.callsTo("sea_entry_mute").at(-1)?.params).toMatchObject({ id, muted: false });
  });

  it("改动记录：那条往事被抹除之后，便笺不再写它的原文", async () => {
    const data = fullFixture();
    data.audit.unshift({ seq: 999, at_ms: NOW, kind: "entry_created", summary: "记下一条", actor: "arbiter", entry_id: "mem-1" });
    const ui = await mount({ api: new FakeApi(data), hash: "#/audit" });
    expect(text(ui.aside)).toContain("倾向于先写接口契约，再写实现。");
    data.memories = data.memories.filter((entry) => entry.id !== "mem-1");
    await ui.go("#/memories");
    await ui.go("#/audit");
    await settle();
    expect(text(ui.aside)).toContain("那一条现在已经不在了");
    expect(text(ui.aside)).not.toContain("倾向于先写接口契约");
  });

  it("往事的编号已经不存在：便笺说明读不出来", async () => {
    const ui = await mount({ hash: "#/memories/gone" });
    expect(text(ui.aside)).toContain("这一条读不出来");
  });
});

describe("一处失败，不连累别处", () => {
  it("设置：上次送出去的读不出来，词、反馈与版本照常", async () => {
    const api = new FakeApi();
    api.failNext("sea_sent", "STORAGE_ERROR", "暂时读不了。");
    const ui = await mount({ api, hash: "#/settings" });
    expect(text(ui.q('[data-role="sent-failed"]'))).toContain("没有读出来");
    expect(ui.all('[data-role="private-writer"]')).toHaveLength(1);
    press(ui.q('[data-role="sent-failed"] button'));
    await settle();
    expect(ui.all('[data-role="sent-failed"]')).toHaveLength(0);
  });

  it("设置：词没有去掉时，原因写在页面上", async () => {
    const api = new FakeApi();
    await api.privateTermSet("栗子路", true);
    const ui = await mount({ api, hash: "#/settings" });
    api.failNext("sea_private_term_set", "STORAGE_ERROR", "暂时写不进去。");
    press(ui.q('[data-drop-term="栗子路"]'));
    await settle();
    expect(text(ui.q('[data-role="drop-error"]'))).toContain("没有去掉「栗子路」");
  });

  it("你们之间：写成了但重读失败，不说没有写成", async () => {
    const api = new FakeApi();
    const ui = await mount({ api, hash: "#/us" });
    type(ui.q<HTMLTextAreaElement>('[data-role="us-writer"] textarea'), "周五一起复盘。");
    api.failNext("sea_us", "STORAGE_ERROR", "暂时读不了。");
    submit(ui.q<HTMLFormElement>('[data-role="us-writer"]'));
    await settle();
    expect(api.callsTo("sea_entry_add")).toHaveLength(1);
    expect(text(ui.main)).not.toContain("没有写成");
    expect(text(ui.main)).toContain("这一页没有读出来");
  });
});

describe("设过的都看得到", () => {
  it("断开的编程工具：你定过的范围仍然能改", async () => {
    const data = fullFixture();
    const host = data.hosts.hosts.find((item) => item.giving === null);
    if (!host) throw new Error("夹具里没有编程工具");
    host.connected = false;
    host.access.origin = "chosen";
    const ui = await mount({ api: new FakeApi(data), hash: "#/hosts" });
    expect(ui.all(`[data-host="${host.host}"] [data-access]`).length).toBeGreaterThan(0);
  });

  it("节律：连着点两项，两项都算数", async () => {
    const ui = await mount({ hash: "#/ways" });
    press(ui.q('[data-role="alone-speak"] [data-choice="no"]'));
    press(ui.q('[data-role="alone-quiet"] [role="radio"]:last-child'));
    await settle();
    const last = ui.api.callsTo("sea_rhythm_set").at(-1)?.params as { speak_first: boolean; quiet_hours: number[] | null };
    expect(last.speak_first).toBe(false);
    expect(last.quiet_hours).not.toBeNull();
  });
});
