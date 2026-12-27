// 构建：一份脚本、一份样式、字体与几张画。
// 视觉语言只有一份：样式与字体取自 packages/design-system，这里不另存副本。
// 产出纯静态资源，无内联脚本、无内联样式、无远程依赖，由 gleanitd 同源托管。
import { build } from "esbuild";
import { copyFile, mkdir, readFile, readdir, rm, writeFile } from "node:fs/promises";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const design = resolve(here, "../../packages/design-system");
const dist = join(here, "dist");
const assets = join(dist, "assets");
const target = ["chrome120", "firefox121", "safari17"];

await rm(dist, { recursive: true, force: true });
await mkdir(join(assets, "fonts"), { recursive: true });
await mkdir(join(assets, "art"), { recursive: true });

await build({
  absWorkingDir: here,
  entryPoints: { app: "src/main.ts" },
  outdir: assets,
  entryNames: "[name]",
  bundle: true,
  format: "esm",
  splitting: false,
  minify: true,
  sourcemap: false,
  legalComments: "none",
  target,
  logLevel: "info",
});

// 等宽字只带常规一档：控制台里 500 只落在步骤编号上，不值 22 KB 的安装包。
const unused = "jetbrains-mono-latin-500";

// 设计系统的入口、控制台的组件，连同它们引用的字体一起打包；字体保留原文件名。
async function bundleCss(contents) {
  const result = await build({
    stdin: { contents, loader: "css", resolveDir: design },
    outdir: assets,
    entryNames: "styles",
    assetNames: "fonts/[name]",
    loader: { ".woff2": "file" },
    external: ["/assets/*"],
    bundle: true,
    minify: true,
    sourcemap: false,
    legalComments: "none",
    target,
    write: false,
  });
  for (const file of result.outputFiles) {
    if (file.path.endsWith(".woff2") && !file.path.includes(unused)) await writeFile(file.path, file.contents);
  }
  const css = result.outputFiles.find((file) => file.path.endsWith(".css")).text;
  return css.replace(/@font-face\{[^}]*\}/gu, (face) => (face.includes(unused) ? "" : face));
}

const base = await bundleCss('@import "./styles.css"; @import "./components/console.css";');

function themeDeclarations(source) {
  const block = source.match(/html\[data-theme="morning"\]\s*\{([\s\S]*?)\}/u)?.[1];
  if (!block) throw new Error("设计系统缺少 morning 调色板");
  return block
    .split(";")
    .map((declaration) => declaration.trim())
    .filter(Boolean)
    .filter((declaration) => {
      const property = declaration.split(":", 1)[0]?.trim() ?? "";
      return property === "color-scheme" || /^--gleanit-(?:site|void|ink|glass|fill|line|surface|well|hairline|border|ice|amber|focus|link-hover|inline-code|selection)[\w-]*$/u.test(property);
    })
    .map((declaration) =>
      declaration.startsWith("--gleanit-stage-glass:")
        ? "--gleanit-stage-glass:linear-gradient(180deg,var(--gleanit-glass-control) 0%,var(--gleanit-surface) 65%,transparent 100%)"
        : declaration,
    );
}

const morning = await readFile(join(design, "tokens/morning.css"), "utf8");
const product = await readFile(join(design, "tokens/product.css"), "utf8");
const site = await readFile(join(design, "tokens/site.css"), "utf8");
const lightPalette = `html[data-theme="light"]{${[
  ...themeDeclarations(morning),
  ...themeDeclarations(product),
  ...themeDeclarations(site),
].join(";")}}`;
const withoutMorning = base.replace(/[^{}]*\[data-theme=morning\][^{}]*\{[^{}]*\}/gu, "");
const own = await bundleCss('@import "./tokens/console.css";');
await writeFile(join(assets, "styles.css"), withoutMorning + lightPalette + own, "utf8");

await copyFile(join(here, "theme.js"), join(assets, "theme.js"));

// 墙纸和总览上那幅画与官网是同一张，按控制台显示的大小另存；纸纹半透明，明暗两套都能铺。
for (const name of ["wall-deep.webp", "field.webp", "grain.webp"]) await copyFile(join(here, "art", name), join(assets, "art", name));

// 字体以 SIL OFL 1.1 分发：许可文本跟着字体走。
for (const name of await readdir(join(design, "fonts"))) {
  if (name.startsWith("LICENSE")) {
    await copyFile(join(design, "fonts", name), join(assets, "fonts", name));
  }
}

// 品牌标志取自仓库根的 design/brand：圆角应用图标，页头与标签页图标共用。
await copyFile(resolve(here, "../../design/brand/gleanit-rounded.svg"), join(assets, "favicon.svg"));

await copyFile(join(here, "index.html"), join(dist, "index.html"));

console.log("surfaces/web/dist 已生成（index.html + assets/{app.js,theme.js,styles.css,favicon.svg,art/*,fonts/*}）");
