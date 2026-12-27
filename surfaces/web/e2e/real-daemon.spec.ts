import { expect, test } from "@playwright/test";

// 真守护进程冒烟：页面壳由 gleanitd 同源托管并加载，本机握手成功；
// 守护进程一侧的 `sea_*` 还没有就绪时，界面进入「接口未就绪」的版面，而不是白屏或崩溃。

test.describe("真实 gleanitd 同源托管", () => {
  test("页面壳、样式、脚本与字体都由后台程序同源提供", async ({ page }) => {
    const baseUrl = process.env.GLIT_REAL_DAEMON_URL;
    // 验收路径：环境原因不许 skip，必须大声失败。
    expect(baseUrl, "globalSetup 必须启动真实 gleanitd").toBeTruthy();
    if (!baseUrl) throw new Error("缺少 GLIT_REAL_DAEMON_URL");

    const health = await page.request.get(`${baseUrl}/health`);
    expect(health.status()).toBe(200);
    expect(await health.json()).toMatchObject({ status: "ok", web: true });

    const shell = await page.request.get(`${baseUrl}/`);
    expect(shell.status()).toBe(200);
    expect(shell.headers()["content-type"] ?? "").toContain("text/html");
    const csp = shell.headers()["content-security-policy"] ?? "";
    expect(csp).toContain("default-src 'self'");
    expect(csp).toContain("style-src 'self'");
    expect(csp).toContain("frame-ancestors 'none'");
    expect(await shell.text()).toContain('data-theme="light"');

    for (const asset of [
      "/assets/app.js",
      "/assets/styles.css",
      "/assets/theme.js",
      "/assets/favicon.svg",
      "/assets/fonts/sora-latin-500-normal.woff2",
      "/assets/art/wall-deep.webp",
      "/assets/art/grain.webp",
      "/assets/art/field.webp",
    ]) {
      const response = await page.request.get(`${baseUrl}${asset}`);
      expect(response.status(), asset).toBe(200);
      expect((await response.body()).byteLength, asset).toBeGreaterThan(500);
      // 带着 nosniff：类型不对，浏览器就不画。
      if (asset.endsWith(".webp")) expect(response.headers()["content-type"], asset).toBe("image/webp");
    }
  });

  test("本机握手成功，每一页都由真后台程序的接口读出", async ({ page }) => {
    const baseUrl = process.env.GLIT_REAL_DAEMON_URL;
    if (!baseUrl) throw new Error("缺少 GLIT_REAL_DAEMON_URL");

    const problems: string[] = [];
    page.on("pageerror", (error) => problems.push(`pageerror: ${error.message}`));
    page.on("console", (message) => {
      // 守护进程拒绝一次调用时，浏览器会把那个 4xx 记进控制台；那正是这里要验的情形，不算脚本错误。
      if (message.type() === "error" && !/Failed to load resource/u.test(message.text())) {
        problems.push(`console: ${message.text()}`);
      }
    });

    const handshake = page.waitForResponse((response) => response.url().endsWith("/auth/local"));
    const firstCall = page.waitForResponse((response) =>
      response.url().endsWith("/rpc") && (response.request().postDataJSON() as { method?: string }).method === "sea_overview");
    await page.goto(`${baseUrl}/`);

    const auth = await handshake;
    expect(auth.status()).toBe(200);
    expect(auth.headers()["content-type"] ?? "").toContain("application/json");
    const session = (await auth.json()) as { token?: string };
    expect(session.token ?? "").toMatch(/^[0-9a-f]{64}$/u);

    const reply = await firstCall;
    expect(reply.request().headers()["authorization"]).toBe(`Bearer ${session.token}`);
    const body = (await reply.json()) as { kind?: string; data?: { code?: string } };

    // 骨架完整：品牌名与五个标签都渲染出来了。
    await expect(page.locator('#app[data-boot="ready"]')).toBeVisible();
    await expect(page.locator("#app")).toHaveAttribute("data-connection", "online");
    await expect(page.locator(".gleanit-brand .gleanit-wordmark")).toHaveText("GleanIt");
    await expect(page.locator(".gleanit-tabs a")).toHaveCount(5);
    await expect(page.getByRole("heading", { level: 1 })).toHaveCount(1);
    // 握手是通的，所以不是「联系不上」。
    await expect(page.locator('[data-role="daemon-status"]')).toBeHidden();
    await expect(page.locator('[data-situation="unreachable"]')).toHaveCount(0);

    // 守护进程实现了 sea_*：每一页都读得出来，不会落到「接口未就绪」。
    expect(body.kind).toBe("sea_overview");
    await expect(page.locator('#app [data-view="overview"][data-state="ready"]')).toBeVisible();
    for (const [key, label] of [
      ["memories", "往事"],
      ["user", "关于你"],
      ["us", "你们之间"],
      ["audit", "改动记录"],
      ["self", "他是谁"],
      ["changes", "最近的变化"],
      ["ways", "相处方式"],
      ["hosts", "编程工具"],
      ["products", "你的产品"],
      ["sources", "外部来源"],
      ["devices", "设备"],
      ["settings", "设置"],
    ] as const) {
      await page.evaluate((path) => {
        location.hash = `#/${path}`;
      }, key);
      await expect(page.locator(`#app[data-view="${key}"]`)).toBeVisible();
      await expect(page.getByRole("heading", { level: 1 })).toHaveText(label);
      await expect(page.locator('[data-situation="not-ready"]')).toHaveCount(0);
      await expect(page.locator('[data-situation="failed"]')).toHaveCount(0);
      await expect(page.locator(`#app [data-view="${key}"][data-state="ready"]`)).toBeVisible();
    }

    // 不变量在真守护进程上同样成立。
    await expect(page.getByRole("textbox", { name: /聊天|消息|发给|对话/u })).toHaveCount(0);
    expect(await page.locator(".gleanit-btn-white").count()).toBeLessThanOrEqual(1);
    await page.evaluate(() => document.fonts.ready);
    expect(await page.evaluate(() => document.fonts.check('500 16px "Sora"'))).toBe(true);
    expect(problems).toEqual([]);

    await page.screenshot({ path: "test-results/real-daemon.png", fullPage: true });
  });
});
