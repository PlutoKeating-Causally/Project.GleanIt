// 一个工具（或产品）看得到哪几类：每类一个可以拨的词。编程工具与你的产品两页共用。
import type { AccessCategory, HostView } from "../api/types.js";
import { h, uniqueId } from "../ui/dom.js";
import { describeError } from "../ui/situation.js";
import type { ViewContext } from "./base.js";

const SEEN: readonly { key: AccessCategory; label: string }[] = [
  { key: "myself", label: "他是谁" },
  { key: "about_you", label: "关于你的" },
  { key: "us", label: "你们之间的" },
  { key: "past", label: "往事" },
  { key: "products", label: "SayIt 与 JellIt 来的" },
];
const WRITE: { key: AccessCategory; label: string } = { key: "write", label: "记下新的" };
/** 交回给产品的只有这几类：产品自己的内容不必绕一圈送回去，它也不往这里写。 */
const GIVEN = SEEN.filter(({ key }) => key !== "products");

/** 开关和它们合起来的那句话。开没开写在字里，不只靠颜色。 */
export function accessSwitches(
  ctx: ViewContext,
  host: HostView,
  set: (key: AccessCategory, allowed: boolean, label: string) => Promise<void>,
  failure: string | null,
): HTMLElement {
  const { access, giving } = host;
  const kinds = giving === null ? SEEN : GIVEN;
  const names = (on: boolean): string => kinds.filter(({ key }) => access[key] === on).map(({ label }) => label).join("、");
  const [yes, no, none] = giving === null ? ["看得到", "看不到", "什么都看不到。"] : ["交回去", "不交", "什么都不交回去。"];
  const seen = names(true);
  const unseen = names(false);
  const labelId = uniqueId("access");
  return h(
    "div",
    { class: "gleanit-access", "data-role": "host-access", "data-origin": access.origin },
    h(
      "p",
      { id: labelId, "data-role": "access-summary" },
      [
        seen === "" ? none : `${yes}：${seen}。`,
        unseen === "" ? "" : `${no}：${unseen}。`,
        giving === null ? (access.write ? "能记下新的。" : "不能记下新的。") : "",
      ].join(""),
    ),
    h(
      "div",
      { class: "gleanit-actions", role: "group", "aria-labelledby": labelId },
      ...(giving === null ? [...SEEN, WRITE] : GIVEN).map(({ key, label }) =>
        ctx.guard(
          h(
            "button",
            {
              type: "button",
              class: "gleanit-switch",
              "aria-pressed": access[key],
              "data-access": key,
              "data-focus-key": `access:${host.host}:${key}`,
              onclick: () => void set(key, !access[key], label),
            },
            label,
          ),
        ),
      ),
    ),
    failure === null ? null : h("p", { class: "gleanit-field-hint is-amber", "data-role": "access-error" }, failure),
  );
}

/** 拨一个开关：回答改过之后的全部，或没有改成的原因（已经念出来了，还要写在开关下面）。 */
export async function setAccess(
  ctx: ViewContext,
  host: HostView,
  category: AccessCategory | null,
  allowed: boolean,
  label: string,
): Promise<{ hosts: HostView[] } | { failure: string }> {
  try {
    const { hosts } = await ctx.api.hostAccessSet(host.host, category, allowed);
    ctx.say(
      category === null ? `${host.name} 的范围就这样。` : `${host.name}：${label}，${allowed ? "打开了" : "关上了"}。`,
    );
    return { hosts };
  } catch (error) {
    const failure = `没有改成：${describeError(error)}`;
    ctx.alert(failure);
    return { failure };
  }
}
