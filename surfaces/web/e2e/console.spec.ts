import { expect, test, type APIRequestContext, type Page } from "@playwright/test";

// 控制台在真实 Chromium 里的验收：假守护进程按契约应答，写操作真的改它内存里的数据。

const PASSPHRASE = "mock-passphrase";
const TABS = [
  ["总览", [""]],
  ["记忆", ["memories", "user", "us", "audit"]],
  ["他", ["self", "changes", "ways"]],
  ["连接", ["hosts", "products", "sources", "devices"]],
  ["设置", ["settings"]],
] as const;
const VIEWS = TABS.flatMap(([, views]) => [...views]);
/** 有便笺的页。 */
const NOTED = VIEWS.filter((view) => !["", "products", "sources", "settings"].includes(view));
const NARROW = { width: 390, height: 844 };
const BASE_URL = "http://127.0.0.1:43117";

async function reset(request: APIRequestContext, scenario: "full" | "fresh" = "full"): Promise<void> {
  const response = await request.post("/__mock/reset", { data: { scenario } });
  expect(response.ok()).toBe(true);
}

async function open(page: Page, view: string = ""): Promise<void> {
  await page.goto(`/#/${view}`);
  await expect(page.locator('#app[data-boot="ready"]')).toBeVisible();
  await expect(page.locator(`#app[data-view="${view === "" ? "overview" : view}"]`)).toBeVisible();
  await expect(page.locator('main [aria-busy="true"]')).toHaveCount(0);
}

async function go(page: Page, view: string): Promise<void> {
  await page.evaluate((hash) => {
    window.location.hash = hash;
  }, `#/${view}`);
  await expect(page.locator(`#app[data-view="${view === "" ? "overview" : view}"]`)).toBeVisible();
  await expect(page.locator('main [aria-busy="true"]')).toHaveCount(0);
}

function provenance(page: Page) {
  return page.locator('[data-role="provenance"]');
}

/** 设计系统里一个取值此刻的颜色，写成浏览器算出来的样子。 */
async function token(page: Page, name: string, scope = "#app"): Promise<string> {
  return page.evaluate(
    ([variable, selector]) => {
      const probe = document.createElement("i");
      probe.style.color = `var(--gleanit-${variable})`;
      document.querySelector(selector ?? "")?.append(probe);
      const color = getComputedStyle(probe).color;
      probe.remove();
      return color;
    },
    [name, scope],
  );
}

/** 页面上此刻用到、却不在设计系统取值里的颜色。 */
async function strays(page: Page): Promise<string[]> {
  return page.evaluate(() => {
    const known = new Set<string>();
    const rgb = (value: string): string | null => {
      const match = /rgba?\(([\d.]+),\s*([\d.]+),\s*([\d.]+)(?:,\s*([\d.]+))?\)/u.exec(value);
      return !match || (match[4] !== undefined && Number(match[4]) === 0) ? null : `${match[1]},${match[2]},${match[3]}`;
    };
    // 样式表里声明过的每一个取值，在页面与墙上各算一遍。
    const names = new Set<string>();
    for (const sheet of document.styleSheets) {
      for (const rule of sheet.cssRules) {
        if (!(rule instanceof CSSStyleRule)) continue;
        for (const property of rule.style) if (property.startsWith("--gleanit-")) names.add(property);
      }
    }
    for (const scope of ["#app", ".gleanit-app-top"]) {
      const probe = document.createElement("i");
      document.querySelector(scope)?.append(probe);
      for (const name of names) {
        probe.style.color = "";
        probe.style.color = `var(${name})`;
        const value = getComputedStyle(probe).getPropertyValue(name).trim();
        // 有的取值只写了三个通道，用的地方再配透明度。
        if (/^\d+,\s*\d+,\s*\d+$/u.test(value)) known.add(value.replaceAll(/\s/gu, ""));
        if (!CSS.supports("color", value) && !value.startsWith("var(")) continue;
        const color = rgb(getComputedStyle(probe).color);
        if (color !== null) known.add(color);
      }
      probe.remove();
    }
    const found = new Set<string>();
    const properties = [
      "color",
      "backgroundColor",
      "borderTopColor",
      "borderRightColor",
      "borderBottomColor",
      "borderLeftColor",
      "outlineColor",
      "textDecorationColor",
    ] as const;
    for (const element of document.querySelectorAll<HTMLElement>("#app, #app *")) {
      const style = getComputedStyle(element);
      if (style.display === "none" || style.visibility === "hidden") continue;
      // 滑杆本身是透明的，刻度由旁边的元素画；它身上只有浏览器给的、画不出来的字色。
      if (element instanceof HTMLInputElement && element.type === "range") continue;
      for (const property of properties) {
        const color = rgb(style[property]);
        if (color !== null && !known.has(color)) found.add(`${element.localName}.${element.className} ${property} ${color}`);
      }
    }
    return [...found].sort();
  });
}

test.beforeEach(async ({ request }) => {
  await reset(request);
});

test.describe("握手与骨架", () => {
  test("经 /auth/local 本机握手，之后每次读取都是带会话令牌的 POST /rpc", async ({ page }) => {
    const handshake = page.waitForResponse((response) => response.url().endsWith("/auth/local"));
    const firstCall = page.waitForRequest((request) => request.url().endsWith("/rpc"));
    await open(page);
    const auth = await handshake;
    expect(auth.status()).toBe(200);
    expect(auth.request().method()).toBe("POST");
    const call = await firstCall;
    expect(call.method()).toBe("POST");
    expect(call.headers()["authorization"]).toMatch(/^Bearer /u);
    expect(call.postDataJSON()).toEqual({ method: "sea_overview" });
    await expect(page.locator("#app")).toHaveAttribute("data-connection", "online");
  });

  test("页头横贯整屏，正文与便笺并排，外边缘和标志落在同一条线上", async ({ page }) => {
    await open(page, "self");
    const box = async (selector: string) => {
      const found = await page.locator(selector).first().boundingBox();
      if (!found) throw new Error(`${selector} 没有渲染出来`);
      return found;
    };
    const brand = await box(".gleanit-brand");
    const title = await box("main h1");
    const card = await box(".gleanit-panel");
    const note = await box('[data-role="provenance"]');
    const theme = await box('[data-role="theme-toggle"] svg');
    expect(Math.abs(brand.x - card.x)).toBeLessThan(1);
    expect(Math.abs(title.x - card.x)).toBeLessThan(1);
    expect(Math.abs(note.y - card.y)).toBeLessThan(1);
    expect(note.x).toBeGreaterThan(card.x + card.width);
    expect(Math.abs(note.x + note.width - (theme.x + theme.width))).toBeLessThan(2);

    // 眼前这张小页标签与卡片同边，标签里的字与卡片里的字同一条左线。
    const tab = await box('.gleanit-subtabs a[aria-current="page"]');
    expect(Math.abs(tab.x - card.x)).toBeLessThan(1);
    const inks = await page.evaluate(() =>
      ['.gleanit-subtabs a[aria-current="page"] span', '[data-section="core"] h2', '[data-section="core"] .gleanit-row-text'].map(
        (selector) => document.querySelector(selector)?.getBoundingClientRect().x ?? 0,
      ),
    );
    expect(Math.max(...inks) - Math.min(...inks)).toBeLessThanOrEqual(1);
  });

  test("五个标签与各自的小页：点标签到它的第一页，小页上当前那张是纸色的", async ({ page }) => {
    await open(page);
    const tabs = page.getByRole("navigation", { name: "标签" });
    await expect(tabs.locator("a > span:first-child")).toHaveText(TABS.map(([label]) => label));
    for (const [label, views] of TABS) {
      await tabs.getByRole("link", { name: label }).first().click();
      await expect(page.locator(`#app[data-view="${views[0] === "" ? "overview" : views[0]}"]`)).toBeVisible();
      await expect(tabs.locator('a[aria-current="page"]')).toHaveCount(1);
      await expect(tabs.locator('a[aria-current="page"]')).toContainText(label);
      await expect(page.locator(".gleanit-subtabs a")).toHaveCount(views.length < 2 ? 0 : views.length);
    }
    await go(page, "sources");
    const current = page.locator('.gleanit-subtabs a[aria-current="page"]');
    await expect(current).toHaveText("外部来源");
    await expect(current).toHaveCSS("background-color", await token(page, "void"));
    await expect(tabs.locator('a[aria-current="page"]')).toHaveCSS(
      "border-bottom-color",
      await token(page, "site-deep-accent"),
    );
  });

  test("换页时标签不左右跳", async ({ page }) => {
    await open(page);
    const places = new Set<number>();
    for (const view of VIEWS) {
      await go(page, view);
      places.add(Math.round((await page.locator(".gleanit-tabs").boundingBox())?.x ?? -1));
    }
    expect(places.size).toBe(1);
  });

  test("墙纸、纸纹与画随包携带，由同源给出", async ({ page }) => {
    await open(page);
    for (const name of ["wall-deep", "grain", "field"]) {
      const response = await page.request.get(`/assets/art/${name}.webp`);
      expect(response.status(), name).toBe(200);
      expect(response.headers()["content-type"], name).toBe("image/webp");
    }
    const painting = page.locator(".gleanit-frame img");
    await expect(painting).toHaveAttribute("alt", "");
    expect(await painting.evaluate((image: HTMLImageElement) => image.decode().then(() => image.naturalWidth))).toBeGreaterThan(0);
    expect(await page.evaluate(() => getComputedStyle(document.body).backgroundImage)).toContain("/assets/art/grain.webp");
  });

  test("字体随包携带，由同源加载；整个过程没有脚本错误和 CSP 违规", async ({ page }) => {
    const problems: string[] = [];
    page.on("console", (message) => {
      if (message.type() === "error") problems.push(message.text());
    });
    page.on("pageerror", (error) => problems.push(error.message));
    const offOrigin: string[] = [];
    page.on("request", (request) => {
      const url = new URL(request.url());
      if (url.protocol !== "data:" && url.origin !== BASE_URL) offOrigin.push(request.url());
    });
    await open(page);
    for (const view of VIEWS) await go(page, view);
    await page.evaluate(() => document.fonts.ready);
    const fonts = await page.evaluate(() => ({
      sora: document.fonts.check('500 16px "Sora"'),
      mono: document.fonts.check('400 16px "JetBrains Mono"'),
    }));
    expect(fonts).toEqual({ sora: true, mono: true });
    expect(problems).toEqual([]);
    expect(offOrigin).toEqual([]);
  });
});

test.describe("每一页的主路径", () => {
  test("总览：他的名字、相处第几天，等你的事与工具并排", async ({ page }) => {
    await open(page);
    await expect(page.getByRole("heading", { level: 1 })).toHaveText("Ehecatl");
    await expect(page.locator('[data-role="days-together"]')).toHaveText("相处第 214 天");
    const pending = await page.locator('[data-section="pending"]').boundingBox();
    const hosts = await page.locator('[data-section="hosts"]').boundingBox();
    expect(Math.abs((pending?.y ?? 0) - (hosts?.y ?? 99))).toBeLessThan(1);
    expect(hosts?.x ?? 0).toBeGreaterThan((pending?.x ?? 0) + (pending?.width ?? 0));
    await expect(page.locator('[data-section="pending"] .gleanit-state')).toHaveText("3 件");
    await expect(page.locator('[data-section="sync"] .gleanit-state')).toHaveText("已同步");

    // 「等你的事」里的每一件都指向能处理它的那一页。
    await page.locator('[data-section="pending"] .gleanit-row', { hasText: "处变化等你看" }).getByRole("link").click();
    await expect(page.locator('#app[data-view="changes"]')).toBeVisible();
    await expect(page.getByRole("heading", { level: 1 })).toHaveText("最近的变化");
  });

  test("他是谁：核心价值与底线都在，选一条能看到为什么；底线这里只看", async ({ page, request }) => {
    await open(page, "self");
    await expect(page.locator('[data-role="core-values"] .gleanit-row')).toHaveCount(5);
    await page.locator('[data-entry="cv-2"] .gleanit-pick').click();
    await expect(page.locator('[data-entry="cv-2"]')).toHaveClass(/is-current/u);
    await expect(provenance(page)).toContainText("7 次相处");

    await expect(page.locator('[data-role="directives"] .gleanit-row')).toHaveCount(3);
    await expect(page.locator('[data-role="deployment"] dt')).toHaveCount(2);
    await expect(page.locator('[data-section="directives"] :is(input, textarea, form)')).toHaveCount(0);
    await page.locator('[data-entry="root-3"] .gleanit-pick').click();
    await expect(provenance(page)).toContainText("他说：说假话就不算朋友了。");

    await reset(request, "fresh");
    await page.reload();
    await expect(page.locator('[data-situation="baseline-empty"]')).toContainText("他还没有立下底线");
  });

  test("最近的变化：便笺上是长出它的那几次相处", async ({ page }) => {
    await open(page, "changes");
    await expect(page.locator('[data-role="changes"] .gleanit-row')).toHaveCount(4);
    await expect(provenance(page).locator('[data-role="provenance-title"]')).toHaveText("把「守住边界」从性情升为核心");
    await expect(provenance(page).locator(".gleanit-timeline-item")).toHaveCount(3);
  });

  test("关于你：改一条之后就地更新，便笺追加「刚刚由你修改」", async ({ page }) => {
    await open(page, "user");
    const row = page.locator('[data-entry="pref-1"]');
    await expect(row).toHaveClass(/is-current/u);
    await expect(provenance(page)).toContainText("Claude Code");
    await expect(provenance(page)).toContainText("没有被纠正过");

    await provenance(page).locator('[data-action="edit"]').click();
    const editor = provenance(page).locator('[data-role="entry-edit-text"]');
    await expect(editor).toBeFocused();
    await editor.fill("先给结论，再给理由，最后给出处。");
    await provenance(page).locator('[data-action="save"]').click();

    await expect(row.locator(".gleanit-row-text")).toHaveText("先给结论，再给理由，最后给出处。");
    await expect(row.locator('[data-mark="owner"]')).toHaveText("你说的");
    await expect(provenance(page).locator('[data-role="provenance-recent"]')).toHaveText("刚刚由你修改");
    await expect(provenance(page)).toContainText("纠正 · 你");
    await expect(provenance(page).locator('[data-action="edit"]')).toBeFocused();
    await expect(page.locator('[data-live="polite"]')).toHaveText("已改好这一条。");
    // 没有跳转；刷新之后改动还在：它真的写进了守护进程。
    expect(new URL(page.url()).hash).toBe("#/user");
    await page.reload();
    await expect(page.locator('[data-entry="pref-1"] .gleanit-row-text')).toHaveText(
      "先给结论，再给理由，最后给出处。",
    );
  });

  test("你们之间：四条承诺；写一条，它就在列表里", async ({ page }) => {
    await open(page, "us");
    await expect(page.locator('[data-role="commitments"] .gleanit-row')).toHaveCount(4);
    await page.locator('[data-role="us-writer-text"]').fill("约好周五一起散步");
    await page.getByRole("button", { name: "写下" }).click();
    await expect(page.locator('[data-section="moments"] .is-current')).toContainText("约好周五一起散步");
    await expect(provenance(page).locator('[data-role="provenance-recent"]')).toHaveText("刚刚由你写下");
  });

  test("相处方式：一根用键盘也能拨的刻度；下限之外去不了", async ({ page }) => {
    await open(page, "ways");
    const scale = page.locator('[data-role="focus-scale"]');
    await expect(page.locator('input[type="range"]')).toHaveCount(1);
    await expect(scale).toHaveValue("38");

    await scale.focus();
    await page.keyboard.press("ArrowRight");
    await page.keyboard.press("ArrowRight");
    await expect(page.locator('[data-role="focus-readout"]')).toContainText("40 你们");
    await expect(page.locator('[data-live="polite"]')).toHaveText("已调到：他自己 60，你们 40。");
    await expect(scale).toBeFocused();

    // End 键拨到头：停在下限上，过不去。
    await page.keyboard.press("End");
    await expect(page.locator('[data-role="focus-readout"]')).toContainText("他自己 20");
    await expect(scale).toHaveValue("80");
    await expect(page.locator('[data-live="polite"]')).toHaveText("已调到：他自己 20，你们 80。");

    const stored = await (await page.request.get("/__mock/state")).json();
    expect(stored.focus.self_weight).toBe(0.2);

    // 不可越过的线画在刻度上，位置与下限一致。
    const geometry = await page.evaluate(() => {
      const track = document.querySelector(".gleanit-scale-track")?.getBoundingClientRect();
      const limit = document.querySelector('[data-role="scale-limit"]')?.getBoundingClientRect();
      if (!track || !limit) return null;
      return (limit.left - track.left) / track.width;
    });
    expect(geometry).not.toBeNull();
    expect(geometry ?? 0).toBeCloseTo(0.8, 2);
  });

  test("外部来源：加、读一遍、不再读，都真的写进后台", async ({ page }) => {
    await open(page, "sources");
    const sources = page.locator("[data-source]");
    await expect(sources).toHaveCount(3);
    await page.locator('[data-role="source-location"]').fill("/home/you/missing");
    await page.keyboard.press("Enter");
    await expect(page.locator('[data-role="source-error"]')).toContainText("这个文件夹不在这台机器上。");
    await page.locator('[data-role="source-location"]').fill("/home/you/papers");
    await page.getByRole("button", { name: "让他读" }).click();
    await expect(sources).toHaveCount(4);
    await page.getByRole("button", { name: "现在读一遍「papers」" }).click();
    await expect(sources.last()).toContainText("1 篇");
    await page.getByRole("button", { name: "不再读「papers」" }).click();
    await page.getByRole("dialog").locator('[data-role="dialog-confirm"]').click();
    await expect(sources).toHaveCount(3);
    await page.getByRole("radio", { name: "Notion" }).click();
    await expect(page.locator('[data-role="source-token"]')).toHaveAttribute("type", "password");
  });

  test("设置：不离开这台机器的词能加能去；上次送出去的原样点开才看", async ({ page }) => {
    await open(page, "settings");
    await page.locator('[data-role="private-writer-text"]').fill("青鸟计划");
    await page.getByRole("button", { name: "加上" }).click();
    await expect(page.locator('[data-role="private-terms"] li')).toHaveCount(2);
    await page.getByRole("button", { name: "去掉「栗子路」" }).click();
    await expect(page.locator('[data-role="private-terms"] li')).toHaveCount(1);
    await expect(page.locator('[data-role="sent-text"]')).toHaveCount(0);
    await page.locator('[data-role="sent-open"]').click();
    await expect(page.locator('[data-role="sent-text"]')).toContainText("⟦NAME_1⟧");
    await expect(page.locator('[data-section="version"]')).toContainText("0.0.0-mock");
  });

  test("往事：列表与便笺并排；搜索、筛选、翻页", async ({ page }) => {
    await open(page, "memories");
    const list = await page.locator('[data-role="memory-list"]').boundingBox();
    const detail = await provenance(page).boundingBox();
    if (!list || !detail) throw new Error("列表与便笺没有都渲染出来");
    expect(detail.x).toBeGreaterThan(list.x + list.width - 2);

    await expect(page.locator('[data-role="memory-list"] .gleanit-row')).toHaveCount(50);
    await expect(page.locator('[data-role="memory-total"]')).toHaveText("共 64 件");
    await expect(page.locator('[data-role="memory-list"] .gleanit-row').first()).toHaveClass(/is-current/u);
    await expect(provenance(page).locator('[data-role="provenance-title"]')).toHaveText("倾向于先写接口契约，再写实现。");

    await page.locator('[data-action="load-more"]').click();
    await expect(page.locator('[data-role="memory-list"] .gleanit-row')).toHaveCount(64);
    await expect(page.locator('[data-action="load-more"]')).toHaveCount(0);

    await page.getByRole("searchbox", { name: "搜索往事" }).fill("咖啡");
    await expect(page.locator('[data-role="memory-total"]')).toHaveText("共 2 件");
    await expect(provenance(page).locator('[data-role="provenance-title"]')).toHaveText("下午三点以后不喝咖啡。");

    await page.getByRole("searchbox", { name: "搜索往事" }).fill("");
    await page.getByRole("radio", { name: "不主动提" }).click();
    await expect(page.locator('[data-role="memory-total"]')).toHaveText("共 3 件");
    await expect(page.locator('[data-role="memory-list"] [data-mark="muted"]')).toHaveCount(3);
    await page.getByRole("radio", { name: "已过期" }).click();
    await expect(page.locator('[data-role="memory-total"]')).toHaveText("共 4 件");
    await expect(provenance(page)).toContainText("过期");
  });

  test("往事：不主动提是一个开关；抹除要再确认一次", async ({ page }) => {
    await open(page, "memories");
    const detail = provenance(page);
    await detail.locator('[data-action="mute"]').click();
    await expect(detail.locator('[data-action="mute"]')).toHaveAttribute("aria-pressed", "true");
    await expect(page.locator('[data-entry="mem-001"] [data-mark="muted"]')).toHaveText("不主动提");
    await expect(provenance(page).locator('[data-role="provenance-recent"]')).toHaveText("刚刚由你修改");
    await expect(provenance(page)).toContainText("设为不主动提 · 你");

    await detail.locator('[data-action="erase"]').click();
    const dialog = page.getByRole("dialog");
    await expect(dialog).toBeVisible();
    await expect(dialog).toContainText("它会从所有设备上消失，而且不可恢复。");
    await expect(dialog.locator('[data-role="dialog-cancel"]')).toBeFocused();
    // Esc 取消：什么都没有发生，焦点回到「抹除」。
    await page.keyboard.press("Escape");
    await expect(dialog).toHaveCount(0);
    await expect(page.locator('[data-entry="mem-001"]')).toHaveCount(1);
    await expect(detail.locator('[data-action="erase"]')).toBeFocused();

    await detail.locator('[data-action="erase"]').click();
    await page.getByRole("dialog").locator('[data-role="dialog-confirm"]').click();
    await expect(page.getByRole("dialog")).toHaveCount(0);
    await expect(page.locator('[data-entry="mem-001"]')).toHaveCount(0);
    await expect(provenance(page).locator('[data-role="provenance-recent"]')).toHaveText("刚才那一条已经抹除");
    // 选中移到了下一条，焦点也在那里。
    await expect(page.locator('[data-entry="mem-002"]')).toHaveClass(/is-current/u);
    await expect(page.locator('[data-entry="mem-002"] .gleanit-pick')).toBeFocused();

    const stored = await (await page.request.get("/__mock/state")).json();
    expect(stored.entries.some((entry: { id: string }) => entry.id === "mem-001")).toBe(false);
    expect(stored.audit[0]).toMatchObject({ kind: "entry_erase", actor: "owner" });
  });

  test("编程工具：四项检查排成一排；不通的琥珀并写明下一步", async ({ page }) => {
    await open(page, "hosts");
    const checks = page.locator('[data-host="codex"] [data-role="host-checks"] > .gleanit-check');
    await expect(checks).toHaveCount(4);
    const ys = await checks.evaluateAll((cells) => cells.map((cell) => Math.round(cell.getBoundingClientRect().y)));
    expect(new Set(ys).size).toBe(1);
    await expect(checks.locator("h3")).toHaveText(["送核心", "送往事", "收新事", "压缩后不丢"]);

    const failing = page.locator('[data-host="codex"] [data-check="signal"]');
    await expect(failing.locator(".gleanit-state")).toHaveText("不通");
    await expect(failing.locator(".gleanit-state")).toHaveCSS("color", await token(page, "amber"));
    await expect(failing).toContainText("glit connect");
    const passing = page.locator('[data-host="claude-code"] [data-check="core"]');
    await expect(passing.locator(".gleanit-state")).toHaveText("通");
    await expect(passing.locator(".gleanit-state")).toHaveCSS("color", await token(page, "ice"));

    // 不通的那一步一进来就在便笺上。
    await expect(provenance(page).locator('[data-role="provenance-title"]')).toHaveText("Codex · 收新事");
    await expect(provenance(page)).toContainText("下一步");
    // 装了没接上、没装：各只占一行，不铺四格。
    await expect(page.locator('[data-host="opencode"]')).toContainText("装了，没接上");
    await expect(page.locator('[data-host="opencode"] [data-role="host-checks"]')).toHaveCount(0);
    await expect(page.locator('[data-host="dsh"]')).toContainText("这台设备上没有");
  });

  test("接你的产品：点一下打开同意的那一页，回来核对六位数，接上、停用、断开都在这一张卡片", async ({ page, context }) => {
    await open(page, "products");
    const jellit = page.locator('[data-product="jellit"]');
    const [consent] = await Promise.all([
      context.waitForEvent("page"),
      jellit.getByRole("button", { name: "接上" }).click(),
    ]);
    await consent.waitForURL(/\/health$/);
    await consent.close();
    await expect(jellit.locator('[data-role="product-code"]')).toHaveText("052 039");
    await jellit.getByRole("button", { name: "一样", exact: true }).click();
    await expect(jellit).toContainText("已接上");
    await jellit.getByRole("button", { name: "停用" }).click();
    await expect(jellit).toContainText("停用着");
    await jellit.getByRole("button", { name: "恢复" }).click();
    await jellit.getByRole("button", { name: "断开" }).click();
    await expect(jellit).toContainText("没接");
  });

  test("设备：这台在最上；吊销要再次确认并输入口令", async ({ page }) => {
    await open(page, "devices");
    await expect(page.locator('[data-role="this-device"]')).toContainText("书房的台式机");
    const rows = page.locator('[data-role="other-devices"] .gleanit-row');
    await expect(rows.locator(".gleanit-row-text")).toHaveText(["随身的笔记本", "客厅的小主机", "旧笔记本"]);
    const top = await page.locator('[data-role="this-device"]').boundingBox();
    const others = await page.locator('[data-role="other-devices"]').boundingBox();
    expect(top?.y ?? 0).toBeLessThan(others?.y ?? 0);

    await page.locator('[data-entry="dev-c41d9a60"] [data-action="revoke"]').click();
    const dialog = page.getByRole("dialog");
    await expect(dialog).toContainText("吊销「旧笔记本」？");
    await expect(dialog.locator('[data-role="dialog-passphrase"]')).toBeFocused();
    await dialog.locator('[data-role="dialog-passphrase"]').fill("wrong");
    await page.keyboard.press("Enter");
    await expect(dialog.locator('[data-role="dialog-error"]')).toHaveText("没有做成：口令不对。");
    await expect(rows).toHaveCount(3);

    await dialog.locator('[data-role="dialog-passphrase"]').fill(PASSPHRASE);
    await page.keyboard.press("Enter");
    await expect(dialog).toHaveCount(0);
    await expect(rows).toHaveCount(2);
    await expect(provenance(page).locator('[data-role="provenance-recent"]')).toHaveText("「旧笔记本」已经吊销");
    await expect(page.locator('[data-live="polite"]')).toHaveText("已吊销「旧笔记本」。");
  });

  test("改动记录：按天分组的时间线；刚才的写入出现在最上面", async ({ page }) => {
    await open(page, "memories");
    await page.locator('[data-role="provenance"] [data-action="mute"]').click();
    await expect(page.locator('[data-entry="mem-001"] [data-mark="muted"]')).toHaveCount(1);

    await go(page, "audit");
    await expect(page.locator(".gleanit-day").first()).toContainText("今天");
    const first = page.locator('[data-role="audit-timeline"] .gleanit-row').first();
    await expect(first.locator(".gleanit-ledger-kind")).toHaveText("不主动提");
    await expect(first).toHaveAttribute("data-actor", "owner");
    await expect(first.locator("time")).toHaveText(/^\d{2}:\d{2}$/u);
    // 一行：时间、动作、对象在同一条基线附近。
    const line = await first.evaluate((row) => {
      const tops = ["time", ".gleanit-ledger-kind", ".gleanit-pick"].map(
        (selector) => row.querySelector(selector)?.getBoundingClientRect().top ?? 0,
      );
      return Math.max(...tops) - Math.min(...tops);
    });
    expect(line).toBeLessThan(8);

    await expect(provenance(page)).toContainText("倾向于先写接口契约，再写实现。");
    await provenance(page).getByRole("link", { name: "在往事里看它" }).click();
    await expect(page.locator('#app[data-view="memories"]')).toBeVisible();
    await expect(provenance(page).locator('[data-role="provenance-title"]')).toHaveText("倾向于先写接口契约，再写实现。");

    await go(page, "audit");
    await expect(page.locator('[data-role="audit-timeline"] .gleanit-row')).toHaveCount(50);
    await page.locator('[data-action="load-more"]').click();
    await expect(page.locator('[data-role="audit-timeline"] .gleanit-row')).not.toHaveCount(50);
  });
});

test.describe("键盘", () => {
  test("第一下 Tab 是「跳到正文」；导航入口用回车换页，焦点落到新页的标题", async ({ page }) => {
    await open(page);
    await page.keyboard.press("Tab");
    await expect(page.locator('[data-role="skip-link"]')).toBeFocused();
    await expect(page.locator('[data-role="skip-link"]')).toHaveCSS("opacity", "1");
    await page.keyboard.press("Tab");
    await expect(page.locator(".gleanit-brand")).toBeFocused();
    await page.keyboard.press("Tab");
    await expect(page.locator('.gleanit-tabs a[data-nav="overview"]')).toBeFocused();
    // 看得见的焦点：墙上用稻草金的描边。
    const ring = await page.locator('.gleanit-tabs a[data-nav="overview"]').evaluate((element) => {
      const style = getComputedStyle(element);
      return { style: style.outlineStyle, color: style.outlineColor, width: Number.parseFloat(style.outlineWidth) };
    });
    expect(ring.style).toBe("solid");
    expect(ring.width).toBeGreaterThanOrEqual(1);
    expect(ring.color).toBe(await token(page, "site-deep-accent"));

    await page.keyboard.press("Tab");
    await expect(page.locator('.gleanit-tabs a[data-nav="memories"]')).toBeFocused();
    await page.keyboard.press("Enter");
    await expect(page.locator('#app[data-view="memories"]')).toBeVisible();
    await expect(page.getByRole("heading", { level: 1 })).toBeFocused();
    await expect(page).toHaveTitle("往事 · GleanIt");
  });

  test("「跳到正文」把焦点交给标题，地址不变", async ({ page }) => {
    await open(page, "hosts");
    await page.keyboard.press("Tab");
    await page.keyboard.press("Enter");
    await expect(page.getByRole("heading", { level: 1 })).toBeFocused();
    expect(new URL(page.url()).hash).toBe("#/hosts");
  });

  test("往事的列表只占一个 Tab 停靠点：方向键在条目间走，回车选中，Tab 直接到便笺上的动作", async ({
    page,
  }) => {
    await open(page, "memories");
    await page.getByRole("searchbox", { name: "搜索往事" }).focus();
    await page.keyboard.press("Tab");
    await expect(page.getByRole("radio", { name: "全部" })).toBeFocused();
    await page.keyboard.press("Tab");
    await expect(page.locator('[data-entry="mem-001"] .gleanit-pick')).toBeFocused();
    await page.keyboard.press("ArrowDown");
    await page.keyboard.press("ArrowDown");
    await expect(page.locator('[data-entry="mem-003"] .gleanit-pick')).toBeFocused();
    await page.keyboard.press("Enter");
    await expect(page.locator('[data-entry="mem-003"]')).toHaveClass(/is-current/u);
    await expect(page.locator('[data-entry="mem-003"] .gleanit-pick')).toBeFocused();
    await expect(provenance(page).locator('[data-role="provenance-title"]')).toHaveText("技术书先读目录和最后一章。");

    // 50 条往事之后的下一站是「再看」，再下一站就是便笺上的三个动作。
    await page.keyboard.press("Tab");
    await expect(page.locator('[data-action="load-more"]')).toBeFocused();
    await page.keyboard.press("Tab");
    await expect(page.locator('[data-role="provenance"] [data-action="edit"]')).toBeFocused();

    // 选中的条目有看得见的焦点环。
    await page.locator('[data-entry="mem-003"] .gleanit-pick').focus();
    await page.keyboard.press("ArrowUp");
    const ring = await page.locator('[data-entry="mem-002"] .gleanit-pick').evaluate((element) => {
      const style = getComputedStyle(element, "::after");
      return { style: style.outlineStyle, color: style.outlineColor };
    });
    expect(ring).toEqual({ style: "solid", color: await token(page, "focus") });
  });

  test("对话框把焦点圈在里面；关掉以后焦点回到触发它的按钮", async ({ page }) => {
    await open(page, "devices");
    const revoke = page.locator('[data-entry="dev-9e6f1b35"] [data-action="revoke"]');
    await revoke.focus();
    await page.keyboard.press("Enter");
    const dialog = page.getByRole("dialog");
    await expect(dialog.locator('[data-role="dialog-passphrase"]')).toBeFocused();
    for (let step = 0; step < 6; step += 1) {
      await page.keyboard.press("Tab");
      const inside = await page.evaluate(() => document.activeElement?.closest("dialog") !== null);
      // 焦点可以落在浏览器自己的界面上，但绝不会落到对话框后面的页面里。
      const onPage = await page.evaluate(() => document.activeElement?.closest("#app > main, #app > header") !== null);
      expect(inside || !onPage).toBe(true);
      expect(onPage).toBe(false);
    }
    await page.keyboard.press("Escape");
    await expect(dialog).toHaveCount(0);
    await expect(revoke).toBeFocused();
  });

  test("筛选用方向键切换", async ({ page }) => {
    await open(page, "memories");
    await page.getByRole("radio", { name: "全部" }).focus();
    await page.keyboard.press("ArrowRight");
    await expect(page.getByRole("radio", { name: "不主动提" })).toBeFocused();
    await expect(page.getByRole("radio", { name: "不主动提" })).toHaveAttribute("aria-checked", "true");
    await expect(page.locator('[data-role="memory-total"]')).toHaveText("共 3 件");
  });
});

test.describe("窄屏（≤ 900px）", () => {
  test.use({ viewport: NARROW });

  test("每一页都没有横向滚动；五个标签在一行里都看得见；没有选中时便笺不占地方", async ({ page }) => {
    await open(page);
    for (const view of VIEWS) {
      await go(page, view);
      const overflow = await page.evaluate(
        () => document.documentElement.scrollWidth - document.documentElement.clientWidth,
      );
      expect(overflow, `「${view || "总览"}」有横向滚动`).toBeLessThanOrEqual(0);
      const tabs = await page
        .locator(".gleanit-tabs a")
        .evaluateAll((links) => links.map((link) => link.getBoundingClientRect()).map(({ top, left, right }) => ({ top, left, right })));
      expect(new Set(tabs.map(({ top }) => Math.round(top))).size).toBe(1);
      expect(Math.min(...tabs.map(({ left }) => left))).toBeGreaterThanOrEqual(0);
      expect(Math.max(...tabs.map(({ right }) => right))).toBeLessThanOrEqual(NARROW.width);
      if (NOTED.includes(view)) {
        await expect(provenance(page)).toBeHidden();
        await expect(page.locator("main .is-current")).toHaveCount(0);
      }
    }
  });

  test("小页放不下时横着滚，当前那张自己滚进视野", async ({ page }) => {
    await page.setViewportSize({ width: 320, height: 720 });
    await open(page, "hosts");
    await go(page, "devices");
    await expect(page.locator('.gleanit-subtabs a[data-nav="devices"]')).toBeInViewport({ ratio: 0.9 });
    await expect(page.locator('.gleanit-subtabs a[data-nav="devices"]')).toHaveAttribute("aria-current", "page");
  });

  test("选中一条：便笺跟到它正下方，三个动作也在那里", async ({ page }) => {
    await open(page, "user");
    const row = page.locator('[data-entry="pref-2"]');
    await row.locator(".gleanit-pick").click();
    await expect(row.locator('[data-role="provenance"]')).toBeVisible();
    await expect(row.locator('[data-role="provenance-title"]')).toHaveText("评审代码时直说问题，不铺垫。");
    await expect(row.locator('[data-role="entry-actions"] button')).toHaveText(["改", "不主动提", "抹除"]);
    const pick = await row.locator(".gleanit-pick").boundingBox();
    const aside = await provenance(page).boundingBox();
    const next = await page.locator('[data-entry="pref-3"]').boundingBox();
    if (!pick || !aside || !next) throw new Error("没有量到位置");
    expect(aside.y).toBeGreaterThan(pick.y);
    expect(aside.y + aside.height).toBeLessThanOrEqual(next.y + 1);
    // 整条都能点，但便笺上的按钮按得到：它们浮在那层点按范围之上。
    await row.locator('[data-action="edit"]').click();
    await expect(row.locator('[data-role="entry-edit-text"]')).toBeFocused();
    await row.locator('[data-action="cancel-edit"]').click();

    // 取消选中，便笺收起来。
    await row.locator(".gleanit-pick").click();
    await expect(row.locator('[data-role="provenance"]')).toHaveCount(0);
    await expect(provenance(page)).toBeHidden();
  });

  test("每一页上选中的条目都带着便笺，按钮点得到，也不撑出横向滚动", async ({ page }) => {
    await open(page);
    for (const view of NOTED) {
      await go(page, view);
      await page.locator("main .gleanit-pick").first().click();
      await expect(page.locator('main .is-current [data-role="provenance"]'), view).toBeVisible();
      await expect(page.locator('main .is-current [data-role="provenance-title"]'), view).toBeVisible();
      const overflow = await page.evaluate(
        () => document.documentElement.scrollWidth - document.documentElement.clientWidth,
      );
      expect(overflow, `「${view}」有横向滚动`).toBeLessThanOrEqual(0);
    }
  });

  test("并排的卡片上下排开", async ({ page }) => {
    await open(page, "products");
    const cards = await page
      .locator("[data-product]")
      .evaluateAll((elements) => elements.map((element) => element.getBoundingClientRect()).map(({ x, y }) => ({ x, y })));
    expect(new Set(cards.map(({ x }) => Math.round(x))).size).toBe(1);
    expect(new Set(cards.map(({ y }) => Math.round(y))).size).toBe(2);
  });

  test("往事：选中一件，便笺在它下面；再点一次回到列表", async ({ page }) => {
    await open(page, "memories");
    await page.locator('[data-entry="mem-002"] .gleanit-pick').click();
    const row = page.locator('[data-entry="mem-002"]');
    await expect(row.locator('[data-role="provenance-title"]')).toHaveText("早上先处理需要专注的事。");
    await expect(row.locator('[data-role="entry-actions"] button')).toHaveCount(3);
    await expect(provenance(page)).toContainText("Codex");
    await expect(row.locator(".gleanit-pick")).toBeFocused();
    await row.locator(".gleanit-pick").click();
    await expect(provenance(page)).toBeHidden();
    await expect(row.locator(".gleanit-pick")).toBeFocused();
  });

  test("刻度在窄屏上仍然是一根横向的滑杆，手指够得着", async ({ page }) => {
    await open(page, "ways");
    const track = await page.locator(".gleanit-scale-track").boundingBox();
    if (!track) throw new Error("没有刻度");
    expect(track.width).toBeGreaterThan(280);
    expect(track.height).toBeGreaterThanOrEqual(36);
  });
});

test.describe("状态", () => {
  test("刚装好：每一页都是专门的空状态，说明现状和下一步", async ({ page, request }) => {
    await reset(request, "fresh");
    await open(page);
    await expect(page.locator('[data-role="days-together"]')).toHaveText("相处第 1 天");
    await expect(page.locator('[data-section="hosts"]')).toContainText("glit connect");

    const expected: Array<[string, string, string]> = [
      ["self", "self-empty", "他还没有长出自己的样子"],
      ["user", "user-empty", "他还没有记下关于你的事"],
      ["us", "commitments-empty", "你们还没有共同的承诺"],
      ["memories", "memories-empty", "他还没有任何往事"],
      ["changes", "changes-empty", "他最近没有变"],
      ["hosts", "hosts-empty", "还没有接上任何编程工具"],
      ["devices", "devices-only-this", "他只在这台设备上"],
      ["audit", "audit-empty", "还没有任何写入"],
    ];
    for (const [view, kind, title] of expected) {
      await go(page, view);
      const situation = page.locator(`[data-situation="${kind}"]`);
      await expect(situation).toBeVisible();
      await expect(situation.getByRole("heading")).toHaveText(title);
      // 不是一行灰字：有标题、有一段说明。
      const body = (await situation.locator(".gleanit-situation-body").textContent()) ?? "";
      expect(body.length, view).toBeGreaterThan(15);
      await expect(provenance(page).locator('[data-role="provenance-lead"]')).not.toBeEmpty();
    }
  });

  test("后台程序中途联系不上：保留上一次的内容，页头上方一行状态词，写动作不可用；恢复后自己接上", async ({
    page,
  }) => {
    await open(page, "user");
    await expect(provenance(page).locator('[data-action="edit"]')).toBeEnabled();

    await page.route("**/rpc", (route) => route.abort("connectionrefused"));
    await page.route("**/auth/local", (route) => route.abort("connectionrefused"));
    await go(page, "hosts");
    await expect(page.locator('[data-situation="unreachable"]')).toBeVisible();
    await expect(page.locator('[data-situation="unreachable"] .gleanit-cmd-text')).toHaveText("glit up");

    const status = page.locator('[data-role="daemon-status"]');
    await expect(status).toBeVisible();
    await expect(status.locator(".gleanit-state")).toHaveText("联系不上后台程序");
    await expect(status.locator(".gleanit-state")).toHaveCSS("color", await token(page, "site-deep-accent"));
    await expect(status).toContainText("glit up");
    // 它在导航入口的上方。
    const statusBox = await status.boundingBox();
    const navBox = await page.locator("nav.gleanit-tabs").boundingBox();
    expect((statusBox?.y ?? 0) + (statusBox?.height ?? 0)).toBeLessThanOrEqual((navBox?.y ?? 0) + 1);

    // 读过的那一页保留着上一次的内容，写动作全部停用。
    await go(page, "user");
    await expect(page.locator('[data-section="preferences"] .gleanit-row')).toHaveCount(5);
    await expect(page.locator('[data-situation="unreachable"]')).toHaveCount(0);
    for (const action of ["edit", "mute", "erase"]) {
      await expect(provenance(page).locator(`[data-action="${action}"]`)).toBeDisabled();
    }

    await page.unroute("**/rpc");
    await page.unroute("**/auth/local");
    await expect(page.locator("#app")).toHaveAttribute("data-connection", "online", { timeout: 15_000 });
    await expect(status).toBeHidden();
    await expect(provenance(page).locator('[data-action="edit"]')).toBeEnabled();
  });

  test("一开始就联系不上：不是白屏，是「联系不上」的版面；启动之后点重试就读出来", async ({ page }) => {
    await page.route("**/auth/local", (route) => route.abort("connectionrefused"));
    await page.goto("/#/memories");
    await expect(page.locator('#app[data-boot="ready"]')).toBeVisible();
    await expect(page.getByRole("heading", { level: 1 })).toHaveText("往事");
    await expect(page.locator('[data-situation="unreachable"]')).toContainText("联系不上本机的后台程序");
    await expect(page.locator('[data-role="daemon-status"]')).toBeVisible();

    await page.unroute("**/auth/local");
    await page.locator('[data-role="situation-action"]').click();
    await expect(page.locator('[data-role="memory-list"] .gleanit-row')).toHaveCount(50);
    await expect(page.locator('[data-role="daemon-status"]')).toBeHidden();
  });

  test("接口返回错误：写明代码和原因，可以重试", async ({ page, request }) => {
    await request.post("/__mock/fail", {
      data: { method: "sea_devices", code: "STORAGE_ERROR", detail: "记录暂时读不出来。" },
    });
    await open(page, "devices");
    const situation = page.locator('[data-situation="failed"]');
    await expect(situation).toContainText("这一页没有读出来");
    await expect(situation).toContainText("记录暂时读不出来。");
    await expect(situation).toContainText("STORAGE_ERROR");
    await expect(page.locator("#app")).toHaveAttribute("data-connection", "online");
    await situation.locator('[data-role="situation-action"]').click();
    await expect(page.locator('[data-role="this-device"]')).toBeVisible();
  });

  test("接口未就绪：握手成功但方法不被认识，进入专门的版面而不是白屏", async ({ page, request }) => {
    await request.post("/__mock/fail", {
      data: {
        method: "sea_self",
        code: "PERMISSION_DENIED",
        detail: "该方法不允许经 Web 控制台调用",
        status: 403,
      },
    });
    await open(page, "self");
    const situation = page.locator('[data-situation="not-ready"]');
    await expect(situation.locator(".gleanit-state")).toHaveText("接口未就绪");
    await expect(situation).toContainText("sea_self");
    await expect(situation.locator('[data-role="situation-steps"] li')).toHaveCount(3);
    await expect(page.locator('[data-role="daemon-status"]')).toBeHidden();
  });

  test("写操作失败：就地写明原因并播报，原来的内容不动", async ({ page, request }) => {
    await open(page, "memories");
    await request.post("/__mock/fail", {
      data: { method: "sea_entry_mute", code: "STORAGE_ERROR", detail: "记录暂时写不进去。" },
    });
    await page.locator('[data-role="provenance"] [data-action="mute"]').click();
    await expect(page.locator('[data-role="entry-error"]')).toHaveText("没有改成：记录暂时写不进去。");
    await expect(page.locator('[data-live="assertive"]')).toHaveText("没有改成：记录暂时写不进去。");
    await expect(page.locator('[data-entry="mem-001"] [data-mark="muted"]')).toHaveCount(0);
    await expect(page.locator('[data-role="provenance-recent"]')).toHaveCount(0);
  });
});

test.describe("产品不变量与设计系统的硬规则", () => {
  /** 全站仅有的文本输入：搜索、口令，和写给记忆的几处。没有一处是对他说话。 */
  const ALLOWED = [
    "memory-search",
    "entry-edit-text",
    "dialog-passphrase",
    "us-writer-text",
    "private-writer-text",
    "source-location",
    "source-token",
  ];

  for (const scenario of ["full", "fresh"] as const) {
    test(`全站没有可以「发给他一句话」的输入框，也没有白色主按钮（${scenario}）`, async ({
      page,
      request,
    }) => {
      await reset(request, scenario);
      await open(page);
      for (const view of VIEWS) {
        await go(page, view);
        const label = view || "总览";
        const inputs = await page
          .locator('input:not([type="range"]), textarea, [contenteditable="true"], [role="textbox"]')
          .evaluateAll((elements) => elements.map((element) => element.getAttribute("data-role") ?? ""));
        for (const role of inputs) expect(ALLOWED, `「${label}」里有不该有的输入框`).toContain(role);
        await expect(page.locator(".gleanit-btn-white"), `「${label}」`).toHaveCount(0);
        await expect(page.getByRole("button", { name: /发送|发给|说一句|聊/u })).toHaveCount(0);
        await expect(page.locator('[role="log"]')).toHaveCount(0);
      }
    });
  }

  test("把每一种编辑状态都打开，也没有白色按钮，没有别的输入框", async ({ page }) => {
    await open(page, "user");
    await provenance(page).locator('[data-action="edit"]').click();
    await expect(page.locator(".gleanit-btn-white")).toHaveCount(0);
    await expect(page.locator("textarea")).toHaveCount(1);

    await go(page, "memories");
    await page.locator('[data-role="provenance"] [data-action="erase"]').click();
    await expect(page.getByRole("dialog")).toBeVisible();
    await expect(page.locator(".gleanit-btn-white")).toHaveCount(0);
    await page.keyboard.press("Escape");

    await go(page, "devices");
    await page.locator('[data-action="revoke"]').first().click();
    await expect(page.getByRole("dialog")).toBeVisible();
    await expect(page.locator(".gleanit-btn-white")).toHaveCount(0);
    await expect(page.getByRole("dialog").locator("input")).toHaveAttribute("type", "password");
  });

  test("匿名反馈：不点发送不出本机，点了只发一次，请求体只有表单上的东西", async ({ page }) => {
    const outside: Array<{ url: string; body: unknown; headers: Record<string, string> }> = [];
    await page.route("https://id.causally.xyz/**", async (route) => {
      const sent = route.request();
      outside.push({ url: sent.url(), body: sent.postDataJSON(), headers: await sent.allHeaders() });
      await route.fulfill({
        status: 201,
        headers: { "access-control-allow-origin": "*" },
        contentType: "application/json",
        body: '{"ok":true}',
      });
    });
    await open(page, "settings");
    await page.getByRole("button", { name: "写几句" }).click();
    await page.getByRole("radio", { name: "顺手" }).click();
    await page.locator('[data-role="feedback-message"]').fill("挺好");
    expect(outside).toHaveLength(0);
    await page.getByRole("button", { name: "发送" }).click();
    await expect(page.locator('[data-role="feedback-sent"]')).toHaveText("收到了，谢谢。");
    expect(outside).toHaveLength(1);
    expect(outside[0]?.url).toBe("https://id.causally.xyz/v1/experience");
    expect(outside[0]?.body).toMatchObject({ v: 1, product: "gleanit", app: "0.0.0-mock", feeling: "good", message: "挺好" });
    for (const name of ["authorization", "cookie", "dpop", "x-client", "referer"]) {
      expect(outside[0]?.headers).not.toHaveProperty(name);
    }
  });

  for (const theme of ["morning", "dark"] as const) {
    test(`页面上每一处颜色都是设计系统里的取值（${theme === "dark" ? "深色" : "浅色"}）`, async ({ page }) => {
      await page.addInitScript((choice) => localStorage.setItem("gleanit.console.theme", choice), theme);
      await open(page);
      for (const view of VIEWS) {
        await go(page, view);
        expect(await strays(page), `「${view || "总览"}」`).toEqual([]);
      }
      // 把交互状态也带上：编辑、对话框。
      await go(page, "user");
      await provenance(page).locator('[data-action="edit"]').click();
      expect(await strays(page)).toEqual([]);
      await go(page, "devices");
      await page.locator('[data-action="revoke"]').first().click();
      expect(await strays(page)).toEqual([]);
    });
  }

  test("没有浏览器原生的控件外观：没有下拉框和复选框，按钮与输入框都由设计系统画", async ({ page }) => {
    await open(page);
    for (const view of VIEWS) {
      await go(page, view);
      await expect(page.locator('select, input[type="checkbox"], input[type="radio"]')).toHaveCount(0);
      const native = await page.locator("button, input, textarea").evaluateAll((controls) =>
        controls
          .map((control) => ({ style: getComputedStyle(control), worded: control.localName === "button" ? control.textContent !== "" : control.getAttribute("type") !== "range", name: `${control.localName}.${control.className}` }))
          .filter(
            ({ style, worded }) =>
              /outset|inset/u.test(style.borderTopStyle) ||
              style.backgroundColor === "rgb(239, 239, 239)" ||
              (worded && !style.fontFamily.includes("Sora")),
          )
          .map(({ name }) => name),
      );
      expect(native, `「${view || "总览"}」`).toEqual([]);
    }
  });

  test("标题字重 500，没有加粗；除了浮层没有阴影；没有内联样式属性", async ({ page }) => {
    await open(page);
    for (const view of VIEWS) {
      await go(page, view);
      const report = await page.evaluate(() => {
        const heavy: string[] = [];
        const shadows: string[] = [];
        const headings: string[] = [];
        for (const element of document.querySelectorAll<HTMLElement>("#app *")) {
          const style = getComputedStyle(element);
          const weight = Number(style.fontWeight);
          // 字重 600 只属于字标。
          if (weight > 500 && !element.closest(".gleanit-brand")) heavy.push(`${element.tagName}.${element.className}`);
          if (style.boxShadow !== "none") shadows.push(`${element.tagName}.${element.className}`);
          if (/^H[1-6]$/u.test(element.tagName) && weight !== 500 && !element.classList.contains("gleanit-sr-only")) {
            headings.push(`${element.tagName}:${weight}`);
          }
        }
        return {
          heavy,
          shadows,
          headings,
          // 刻度经 CSSOM 写自定义属性；除此之外不该有任何内联声明。
          inline: Array.from(document.querySelectorAll<HTMLElement>("#app [style]")).flatMap((element) =>
            Array.from(element.style).filter((name) => !name.startsWith("--gleanit-")),
          ),
        };
      });
      expect(report, `「${view || "总览"}」`).toEqual({ heavy: [], shadows: [], headings: [], inline: [] });
    }

    // 浮层是唯一有阴影的地方。
    await go(page, "devices");
    await page.locator('[data-action="revoke"]').first().click();
    await expect(page.getByRole("dialog")).not.toHaveCSS("box-shadow", "none");
  });

  test("没有任何东西在滑动或缩放：过渡只作用于颜色与透明度", async ({ page }) => {
    await open(page);
    for (const view of VIEWS) {
      await go(page, view);
      const moving = await page.evaluate(() => {
        const allowed = new Set([
          "all",
          "none",
          "opacity",
          "color",
          "background",
          "background-color",
          "border-color",
          "border-top-color",
          "border-right-color",
          "border-bottom-color",
          "border-left-color",
          "border-inline-start-color",
          "text-decoration-color",
        ]);
        const found: string[] = [];
        for (const element of document.querySelectorAll<HTMLElement>("#app *")) {
          const style = getComputedStyle(element);
          if (style.animationName !== "none") found.push(`animation on ${element.className}`);
          if (style.transform !== "none") found.push(`transform on ${element.className}`);
          const durations = style.transitionDuration.split(",").map((value) => Number.parseFloat(value));
          if (durations.every((value) => value === 0)) continue;
          for (const property of style.transitionProperty.split(",")) {
            if (!allowed.has(property.trim())) found.push(`${property.trim()} on ${element.className}`);
          }
        }
        return found;
      });
      expect(moving, `「${view || "总览"}」`).toEqual([]);
    }
  });

  test("界面的文字里没有感叹号，也没有表情符号", async ({ page, request }) => {
    for (const scenario of ["full", "fresh"] as const) {
      await reset(request, scenario);
      await open(page);
      for (const view of VIEWS) {
        await go(page, view);
        const text = (await page.locator("#app").textContent()) ?? "";
        expect(text, `「${view || "总览"}」`).not.toMatch(/[!！]/u);
        expect(text, `「${view || "总览"}」`).not.toMatch(/\p{Extended_Pictographic}/u);
      }
    }
  });
});
