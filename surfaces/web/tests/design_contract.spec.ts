import { readdirSync, readFileSync, statSync } from "node:fs";
import { join, relative, resolve } from "node:path";
import { describe, expect, it } from "vitest";

// 视觉语言只有一份：packages/design-system。这里守住三件事——
// 页面骨架按系统规范；控制台自己不带任何样式与数值；控制台的组件（components/console.css）不破它的硬规则。

const WEB = process.cwd();
const DESIGN = resolve(WEB, "../../packages/design-system");

function read(path: string): string {
  return readFileSync(path, "utf8");
}

function walk(dir: string): string[] {
  return readdirSync(dir).flatMap((name) => {
    const path = join(dir, name);
    return statSync(path).isDirectory() ? walk(path) : [path];
  });
}

/** 去掉注释：下面的约束说的是代码，不是说明代码的话。 */
function withoutComments(source: string): string {
  return source.replace(/\/\*[\s\S]*?\*\//gu, "").replace(/^\s*\/\/.*$/gmu, "");
}

/** 控制台自己的源码：`src/cache` 与 `src/worker` 是另一条产品线的地基，不在其中。 */
function surfaceSources(): Array<{ path: string; text: string }> {
  return walk(join(WEB, "src"))
    .map((path) => relative(WEB, path))
    .filter((path) => !path.startsWith("src/cache/") && !path.startsWith("src/worker/"))
    .map((path) => ({ path, text: withoutComments(read(join(WEB, path))) }));
}

describe("页面骨架按设计系统的规范", () => {
  const page = new DOMParser().parseFromString(read(join(WEB, "index.html")), "text/html");

  it("body 里只有 .gleanit-page，内容在 #app 里", () => {
    expect(Array.from(page.body.children).map((child) => child.className)).toEqual(["gleanit-page"]);
    expect(page.querySelector(".gleanit-page #app")?.classList.contains("gleanit-app")).toBe(true);
  });

  it("首屏默认浅色，与官网一致；深色只由显式选择开启", () => {
    expect(page.documentElement.dataset.theme).toBe("light");
    expect(page.querySelector('meta[name="color-scheme"]')?.getAttribute("content")).toBe("light dark");
    const build = read(join(WEB, "build.mjs"));
    expect(build).toContain('html[data-theme="light"]');
    for (const source of ["morning", "product", "site", "console"]) expect(build).toContain(`tokens/${source}.css`);
    expect(build).not.toContain("prefers-color-scheme");
  });

  it("共享首屏脚本把旧 light 偏好一次迁移为 morning", () => {
    document.documentElement.dataset.theme = "dark";
    document.body.innerHTML = '<input data-gleanit-morning />';
    localStorage.setItem("gleanit.theme", "light");

    window.eval(read(join(DESIGN, "scripts/theme.js")));

    expect(document.documentElement.dataset.theme).toBe("morning");
    expect(localStorage.getItem("gleanit.theme")).toBe("morning");
    expect(document.querySelector<HTMLInputElement>("[data-gleanit-morning]")?.checked).toBe(true);
    localStorage.removeItem("gleanit.theme");
    document.body.replaceChildren();
  });

  it("没有内联脚本、内联样式和远程依赖", () => {
    for (const script of page.querySelectorAll("script")) {
      expect(script.textContent?.trim()).toBe("");
      expect(script.getAttribute("src")).toMatch(/^\/assets\/[a-z]+\.js$/u);
    }
    expect(page.querySelectorAll("style")).toHaveLength(0);
    expect(page.querySelectorAll("[style]")).toHaveLength(0);
    const links = Array.from(page.querySelectorAll("link")).map((link) => link.getAttribute("href"));
    expect(links).toEqual(["/assets/favicon.svg", "/assets/styles.css"]);
    expect(read(join(WEB, "index.html"))).not.toMatch(/https?:\/\/(?!id\.causally\.xyz;)|\/\/cdn|@import/u);
  });

  it("首屏先恢复主题，只加载同源的主题与应用脚本", () => {
    const scripts = Array.from(page.querySelectorAll("script")).map((script) => ({
      src: script.getAttribute("src"),
      type: script.getAttribute("type"),
      defer: script.hasAttribute("defer"),
    }));
    expect(scripts).toEqual([
      { src: "/assets/theme.js", type: null, defer: false },
      { src: "/assets/app.js", type: "module", defer: false },
    ]);
  });

  it("CSP：同源、无内联、无 eval，外部地址只有匿名反馈那一个", () => {
    const csp = page.querySelector('meta[http-equiv="Content-Security-Policy"]')?.getAttribute("content") ?? "";
    expect(csp).toContain("default-src 'self'");
    expect(csp).toContain("style-src 'self'");
    expect(csp).toContain("connect-src 'self'");
    expect(csp).toContain("object-src 'none'");
    expect(csp).toContain("base-uri 'none'");
    expect(csp).not.toContain("unsafe-inline");
    expect(csp).not.toMatch(/'unsafe-eval'/u);
    expect(csp.match(/https?:[^\s;]+|\*/gu)).toEqual(["https://id.causally.xyz"]);
  });
});

describe("控制台自己不带样式，也不重述数值", () => {
  it("源码里没有样式表", () => {
    const styles = walk(join(WEB, "src")).filter((path) => /\.(css|scss|less)$/u.test(path));
    expect(styles).toEqual([]);
  });

  it("构建从 packages/design-system 取样式与字体；墙纸与画是官网那两张的小尺寸", () => {
    const build = read(join(WEB, "build.mjs"));
    expect(build).toContain("../../packages/design-system");
    expect(build).toContain('@import "./styles.css"; @import "./components/console.css";');
    expect(build).toContain('join(here, "theme.js")');
    expect(build).toContain('".woff2": "file"');
    // 设计系统的入口确实在那里。
    expect(read(join(DESIGN, "styles.css"))).toContain("components/components.css");
    for (const name of ["wall-deep.webp", "field.webp"]) {
      const site = statSync(resolve(WEB, "../../website/public/art", name)).size;
      expect(statSync(join(WEB, "art", name)).size).toBeLessThan(site / 2);
    }
  });

  it("源码里没有颜色、尺寸和断点的字面量", () => {
    for (const { path, text } of surfaceSources()) {
      // 颜色：十六进制、rgb()、hsl()。
      expect(text, path).not.toMatch(/["'`]#[0-9a-fA-F]{3,8}["'`]/u);
      expect(text, path).not.toMatch(/\b(?:rgba?|hsla?|oklch)\(/u);
      // 尺寸与断点：px、rem、媒体查询。
      expect(text, path).not.toMatch(/\d(?:px|rem|em|vh|vw)\b/u);
      expect(text, path).not.toMatch(/max-width|min-width|matchMedia/u);
    }
  });

  it("不写内联样式：只经 CSSOM 把数据写进设计系统声明的自定义属性", () => {
    const writes: string[] = [];
    for (const { path, text } of surfaceSources()) {
      expect(text, path).not.toMatch(/setAttribute\(\s*["']style["']/u);
      expect(text, path).not.toMatch(/\.style\.(?!setProperty\()/u);
      expect(text, path).not.toMatch(/innerHTML|outerHTML|insertAdjacentHTML|document\.write/u);
      for (const match of text.matchAll(/\.style\.setProperty\(\s*["']([^"']+)["']/gu)) {
        writes.push(match[1] ?? "");
      }
    }
    expect(writes).toEqual(["--gleanit-scale-value", "--gleanit-scale-limit", "--gleanit-scale-value"]);
  });

  it("用到的每一个 gleanit- 类都在设计系统里有定义；元素 id 用 sea- 前缀，不占用它", () => {
    const defined = new Set<string>();
    for (const file of walk(join(DESIGN, "tokens")).concat(
      join(DESIGN, "components/components.css"),
      join(DESIGN, "components/console.css"),
    )) {
      for (const match of read(file).matchAll(/\.(gleanit-[a-z0-9-]+)/gu)) defined.add(match[1] ?? "");
    }
    const used = new Set<string>();
    const sources = [...surfaceSources(), { path: "index.html", text: read(join(WEB, "index.html")) }];
    for (const { text } of sources) {
      // 前面是连字符的不算：那是 data-gleanit-lit 这样的属性和 --gleanit-* 自定义属性。
      for (const match of text.matchAll(/(?<![\w-])(gleanit-[a-z]+(?:-[a-z0-9]+)*)(?![\w-])/gu)) {
        used.add(match[1] ?? "");
      }
    }
    expect(used.size).toBeGreaterThan(60);
    expect([...used].filter((name) => !defined.has(name)).sort()).toEqual([]);
  });

  it("旧的对话控制台没有留下任何痕迹", () => {
    const sources = [
      ...surfaceSources(),
      { path: "index.html", text: read(join(WEB, "index.html")) },
      { path: "build.mjs", text: read(join(WEB, "build.mjs")) },
      { path: "e2e/mock-daemon.mjs", text: read(join(WEB, "e2e/mock-daemon.mjs")) },
    ];
    const gone = [
      /web_commit_artifact/u,
      /WebSocket|websocket/u,
      /sendChat|"chat"|composer/iu,
      /companion|workbench|inspector|density/iu,
      /ViewPatch|ViewSnapshot|rpc\/snapshot/u,
      /a11y_streaming|messageId|onToken/u,
      /web-composer-draft|draft_cache/u,
      /@deprecated|已废弃|兼容旧/u,
    ];
    for (const { path, text } of sources) {
      for (const pattern of gone) {
        expect(text, `${path} 不应再出现 ${pattern}`).not.toMatch(pattern);
      }
    }
  });
});

describe("控制台的组件不破设计系统的硬规则", () => {
  const added = withoutComments(read(join(DESIGN, "components/console.css")));

  it("只由控制台加载：设计系统的入口不带它，官网不受影响", () => {
    expect(added.length).toBeGreaterThan(2000);
    expect(read(join(DESIGN, "styles.css"))).not.toContain("console.css");
  });

  it("只用 token：没有颜色字面量", () => {
    expect(added).not.toMatch(/#[0-9a-fA-F]{3,8}\b/u);
    expect(added).not.toMatch(/\b(?:rgba?|hsla?|oklch|color-mix)\(/u);
    expect(added).not.toMatch(/--gleanit-spectrum/u);
    expect(added).not.toMatch(/\b(?:red|green|blue|purple|orange|yellow|white(?!-space))\b/u);
  });

  it("用到的每一个 token 都有定义", () => {
    const defined = new Set<string>();
    for (const file of walk(join(DESIGN, "tokens"))) {
      for (const match of read(file).matchAll(/(--gleanit-[a-z0-9-]+)\s*:/gu)) defined.add(match[1] ?? "");
    }
    for (const match of added.matchAll(/(--gleanit-[a-z0-9-]+)\s*:/gu)) defined.add(match[1] ?? "");
    const used = Array.from(added.matchAll(/var\((--gleanit-[a-z0-9-]+)/gu), (match) => match[1] ?? "");
    expect([...new Set(used)].filter((name) => !defined.has(name)).sort()).toEqual([]);
  });

  it("没有加粗：字重只有 400 与 500", () => {
    const weights = Array.from(added.matchAll(/font-weight:\s*([^;]+);/gu), (match) => match[1]?.trim());
    expect(weights.length).toBeGreaterThan(0);
    expect(new Set(weights)).toEqual(new Set(["400", "500"]));
  });

  it("只有浮层有阴影，没有新的模糊", () => {
    const shadows = Array.from(added.matchAll(/box-shadow:\s*([^;]+);/gu), (match) => match[1]?.trim());
    expect(shadows).toEqual(["var(--gleanit-shadow-popover)"]);
    expect(added.slice(added.indexOf(".gleanit-dialog {"), added.indexOf(".gleanit-dialog::backdrop"))).toContain(
      "box-shadow: var(--gleanit-shadow-popover)",
    );
    expect(added).not.toMatch(/backdrop-filter|filter:\s*blur/u);
    expect(added).not.toMatch(/text-shadow|drop-shadow/u);
  });

  it("只有透明度与颜色在动：没有位移、缩放、关键帧", () => {
    expect(added).not.toMatch(/@keyframes|animation\s*:/u);
    expect(added).not.toMatch(/transform\s*:|translate\s*:|scale\s*:|rotate\s*:/u);
    const allowed = /^(?:opacity|background|border-color|color|text-decoration-color)$/u;
    for (const match of added.matchAll(/transition:\s*([^;]+);/gu)) {
      for (const part of (match[1] ?? "").split(",")) {
        const property = part.trim().split(/\s+/u)[0] ?? "";
        expect(property, `transition 只能作用于颜色与透明度：${part.trim()}`).toMatch(allowed);
      }
    }
  });

  it("按钮不用胶囊圆角，不用琥珀色", () => {
    const blocks = Array.from(added.matchAll(/(\.gleanit-btn[^{]*)\{([^}]*)\}/gu));
    expect(blocks.length).toBeGreaterThan(0);
    for (const [, selector, body] of blocks) {
      expect(body, selector).not.toMatch(/--gleanit-radius-dot|999px|--gleanit-amber/u);
    }
  });
});

describe("明暗两套的对比度", () => {
  /** 构建时的先后：后面的盖过前面的。浅色取自 morning、product、site，再加控制台自己的。 */
  function palette(theme: "light" | "dark"): Map<string, string> {
    const values = new Map<string, string>();
    const take = (css: string): void => {
      for (const match of withoutComments(css).matchAll(/(--gleanit-[a-z0-9-]+)\s*:\s*([^;]+);/gu)) {
        values.set(match[1] ?? "", (match[2] ?? "").trim());
      }
    };
    const token = (name: string): string => read(join(DESIGN, "tokens", name));
    if (theme === "light") for (const name of ["morning.css", "product.css", "site.css"]) take(token(name));
    for (const block of token("console.css").matchAll(/html(?:\[data-theme="(\w+)"\])?\s*\{([^}]*)\}/gu)) {
      if (block[1] === undefined || block[1] === theme) take(block[2] ?? "");
    }
    return values;
  }

  function luminance(hex: string): number {
    const digits = hex.length === 4 ? hex.replace(/[^#]/gu, "$&$&") : hex;
    const [r = 0, g = 0, b = 0] = [1, 3, 5].map((at) => {
      const channel = Number.parseInt(digits.slice(at, at + 2), 16) / 255;
      return channel <= 0.04045 ? channel / 12.92 : ((channel + 0.055) / 1.055) ** 2.4;
    });
    return 0.2126 * r + 0.7152 * g + 0.0722 * b;
  }

  const TEXT = ["ink", "ink-soft", "ink-support", "ink-subtle", "ink-secondary", "ice", "amber"];
  const PAPER = ["void", "surface", "well", "app-note", "app-field", "app-tint", "fill-selected"];
  const PAIRS: ReadonlyArray<[string, string]> = [
    ...TEXT.flatMap((ink) => PAPER.map((paper): [string, string] => [ink, paper])),
    ["site-warm", "surface"],
    ["site-on-btn", "site-btn"],
    ["site-on-btn", "site-btn-hover"],
    ["site-deep-ink", "site-deep"],
    ["site-deep-sub", "site-deep"],
    ["site-deep-accent", "site-deep"],
    ["site-mark", "site-deep"],
  ];

  it.each(["light", "dark"] as const)("%s：正文、次要字、信号字在每一种纸上都到 4.5:1", (theme) => {
    const values = palette(theme);
    const color = (name: string): string => {
      let value = values.get(`--gleanit-${name}`) ?? "";
      for (let depth = 0; depth < 5 && value.startsWith("var("); depth += 1) {
        value = values.get(value.slice(4, -1).trim()) ?? "";
      }
      expect(value, name).toMatch(/^#[0-9a-f]{3,6}$/iu);
      return value;
    };
    const low = PAIRS.map(([ink, paper]) => {
      const [light = 0, dark = 0] = [luminance(color(ink)), luminance(color(paper))].sort((x, y) => y - x);
      return { pair: `${ink} / ${paper}`, ratio: Math.round(((light + 0.05) / (dark + 0.05)) * 100) / 100 };
    }).filter(({ ratio }) => ratio < 4.5);
    expect(low).toEqual([]);
  });
});
