// 一致性检查：node spec/conformance/check.mjs [检查名…]
// 不依赖仓库里的 Rust 代码，也不需要安装任何包。
import { readFileSync } from "node:fs";
import * as sealed from "./envelope.mjs";
import * as exported from "./export.mjs";

const vectors = (name) => JSON.parse(readFileSync(new URL(`../vectors/${name}.json`, import.meta.url), "utf8"));
let failed = 0;
let passed = 0;
function same(id, actual, expected) {
  if (JSON.stringify(actual) === JSON.stringify(expected)) {
    passed += 1;
    return;
  }
  failed += 1;
  console.error(`不一致 ${id}\n  得到 ${JSON.stringify(actual)}\n  应为 ${JSON.stringify(expected)}`);
}

const checks = {
  async envelope() {
    const { open, reject, link } = vectors("product_envelope_v1");
    const bytes = (text) => new TextEncoder().encode(text);
    const string = (raw) => new TextDecoder().decode(raw);
    for (const c of open) {
      const key = await sealed.deriveKey(sealed.unb64(c.seed));
      same(`envelope/${c.id}/public`, sealed.b64(key.public), c.public);
      same(`envelope/${c.id}/kid`, await sealed.keyId(key.public), c.kid);
      same(`envelope/${c.id}`, string(await sealed.open(key, c.place, c.envelope)), c.plaintext);
      const again = await sealed.seal(c.place, bytes(c.plaintext), [key.public]);
      same(`envelope/${c.id}/again`, string(await sealed.open(key, c.place, again)), c.plaintext);
    }
    for (const c of reject) {
      const key = await sealed.deriveKey(sealed.unb64(c.seed));
      const code = await sealed.open(key, c.place, c.envelope).then(() => "opened", (e) => e.code ?? String(e));
      same(`envelope/${c.id}`, code, c.error);
    }
    const pinOf = (c, library) => ({ sub: c.sub, product: c.product, gen: c.gen, library: sealed.unb64(library) });
    for (const [i, c] of link.codes.entries()) {
      const [pk, a, b] = [c.pk, c.a, c.b].map((v) => sealed.unb64(v));
      same(`link/code/${i}/commit`, await sealed.linkCommitment(pk, a), c.commit);
      same(`link/code/${i}`, await sealed.shortCode(pinOf(c, c.L), pk, a, b), c.code);
    }
    for (const [i, c] of link.scans.entries()) {
      const [pk, q] = [c.pk, c.q].map((v) => sealed.unb64(v));
      same(`link/scan/${i}`, await sealed.linkNote(pk, q), c.message);
      same(`link/scan/${i}/tag`, await sealed.scanTag(pinOf(c, c.L), q, pk), c.tag);
    }
    const reader = await sealed.deriveKey(sealed.unb64(link.reader.ikm));
    for (const c of link.follow) {
      const got = await sealed.followLibrary(reader, pinOf(c.pin, c.pin.pub), c.answer).then(
        ({ library, ...pin }) => ({ ...pin, pub: sealed.b64(library) }),
        (e) => e.code ?? String(e),
      );
      same(`link/follow/${c.name}`, got, c.expect ?? c.error);
    }
  },
};

checks.export = () => {
  const text = readFileSync(new URL("../vectors/export_v1.jsonl", import.meta.url), "utf8");
  const all = exported.read(text);
  same("export/name", all.name, all.records.identity.find((block) => block.id === "name").value);
  same("export/memories", exported.memories(all).map((m) => m.content), ["他们约好发版前先看一遍变更说明", "鸢尾花计划的发布日是周四"]);
  const refuses = (id, broken) => {
    let said = "没有报错";
    try {
      exported.read(broken);
    } catch (error) {
      said = error instanceof exported.ExportError ? "refused" : String(error);
    }
    same(`export/${id}`, said, "refused");
  };
  const lines = text.trimEnd().split("\n");
  refuses("one-line-missing", lines.slice(0, -1).join("\n"));
  refuses("one-line-twice", [...lines, lines.at(-1)].join("\n"));
  refuses("no-header", lines.slice(1).join("\n"));
  refuses("unknown-format", text.replace("export.v1", "export.v9"));
};

const wanted = process.argv.slice(2);
for (const [name, check] of Object.entries(checks)) {
  if (wanted.length === 0 || wanted.includes(name)) await check();
}
console.log(`${passed} 项一致，${failed} 项不一致`);
process.exitCode = failed === 0 ? 0 : 1;
