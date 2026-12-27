// 一组单选：几个词排成一条，选中的那个浮在上面。方向键在组内走。
import { cls, h } from "./dom.js";
import type { WriteControl } from "../views/base.js";

export interface ChoiceSpec {
  role: string;
  /** 这组单选叫什么：一句给读屏的话，或者眼前那个标题的 id。 */
  label?: string;
  labelledby?: string;
  options: readonly { key: string; label: string }[];
  current: string;
  pick(key: string): void;
  guard?: <T extends WriteControl>(control: T) => T;
}

export function choice(spec: ChoiceSpec): HTMLElement {
  const { options, current } = spec;
  const stop = options.some((option) => option.key === current) ? current : options[0]?.key;
  const group = h("span", {
    class: "gleanit-segmented",
    role: "radiogroup",
    "aria-label": spec.label,
    "aria-labelledby": spec.labelledby,
    "data-role": spec.role,
  });
  const buttons = options.map((option) => {
    const active = option.key === current;
    const button = h(
      "button",
      {
        type: "button",
        role: "radio",
        class: cls("gleanit-segment", active && "is-active"),
        "aria-checked": active,
        tabindex: option.key === stop ? 0 : -1,
        "data-choice": option.key,
        "data-focus-key": `${spec.role}:${option.key}`,
        onclick: () => {
          if (!active) spec.pick(option.key);
        },
      },
      option.label,
    );
    return spec.guard ? spec.guard(button) : button;
  });
  group.append(...buttons);
  group.addEventListener("keydown", (event) => {
    const step = event.key === "ArrowRight" || event.key === "ArrowDown" ? 1 : event.key === "ArrowLeft" || event.key === "ArrowUp" ? -1 : 0;
    const index = buttons.findIndex((button) => button === event.target);
    if (step === 0 || index < 0) return;
    event.preventDefault();
    const next = buttons[(index + step + buttons.length) % buttons.length];
    next?.focus();
    next?.click();
  });
  return group;
}
