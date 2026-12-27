// 相处方式：他更听谁的（全站唯一的滑杆）、见面时与不打扰的时段、你不在时他做了什么。
import type { Focus, SeaSelf } from "../api/types.js";
import type { Provenance } from "../shell/provenance.js";
import { hrefFor, viewInfo } from "../shell/routes.js";
import { choice } from "../ui/choice.js";
import { cls, h, redraw, uniqueId } from "../ui/dom.js";
import { excerpt, formatAgo, formatDateTime, percent } from "../ui/format.js";
import { panel, panelBody } from "../ui/panel.js";
import { describeError } from "../ui/situation.js";
import { BaseView, type ViewContext } from "./base.js";

interface Data {
  self: SeaSelf;
  focus: Focus;
}

const COMMIT_DELAY_MS = 350;

/** 不打扰时段的几个选择：多数人只需要其中之一，要别的钟点用 glit reflect --quiet-hours。 */
const QUIET_CHOICES: readonly { key: string; label: string; hours: readonly number[] | null }[] = [
  { key: "none", label: "随时", hours: null },
  { key: "night", label: "夜里 23–8 点", hours: [23, 8] },
  { key: "work", label: "上班 9–18 点", hours: [9, 18] },
];

function quietKey(hours: readonly number[] | null): string {
  if (hours === null) return "none";
  return QUIET_CHOICES.find((option) => option.hours?.join("-") === hours.join("-"))?.key ?? "custom";
}

/** 他读到的东西：去掉前面的来路和后面的地址，只留那句话。 */
function readText(text: string): string {
  return text.replace(/^（他自己读到的：[^）]*）/u, "").replace(/\s*出处：\S+\s*$/u, "");
}

export class WaysView extends BaseView<Data> {
  #commitTimer: ReturnType<typeof setTimeout> | null = null;
  #focusFailure: string | null = null;
  #rhythmFailure: string | null = null;
  /** 已经点了、还没写完的节律：紧接着再点一项，不会把它盖回去。 */
  #rhythmWanted: { speakFirst: boolean; quietHours: readonly number[] | null } | null = null;

  constructor(ctx: ViewContext) {
    super(ctx, viewInfo("ways"));
  }

  protected async fetch(): Promise<Data> {
    const [self, us] = await Promise.all([this.ctx.api.self(), this.ctx.api.us()]);
    return { self, focus: us.focus };
  }

  protected render(data: Data): void {
    redraw(this.body, [this.#scale(data.focus), this.#rhythm(data.self), this.#alone(data.self)]);
  }

  #scale(focus: Focus): HTMLElement {
    const limit = percent(1 - focus.floor_self);
    const value = Math.min(percent(focus.us_weight), limit);
    const left = h("span", null);
    const right = h("span", null);
    const describe = (position: number): string => `他自己 ${100 - position}，你们 ${position}`;
    const paint = (position: number): void => {
      left.textContent = String(100 - position);
      right.textContent = String(position);
    };
    paint(value);

    const input = this.ctx.guard(
      h("input", {
        type: "range",
        class: "gleanit-scale-input",
        min: 0,
        max: limit,
        step: 1,
        value,
        "aria-label": "他听谁的：往左是他自己，往右是你们",
        "aria-valuetext": describe(value),
        "aria-describedby": "sea-ways-floor",
        "data-role": "focus-scale",
        "data-focus-key": "focus-scale",
      }),
      limit === 0,
    );
    input.addEventListener("input", () => {
      input.setAttribute("aria-valuetext", describe(input.valueAsNumber));
      paint(input.valueAsNumber);
      scale.style.setProperty("--gleanit-scale-value", String(input.valueAsNumber));
    });
    input.addEventListener("change", () => this.#scheduleCommit(input.valueAsNumber));

    const scale = h(
      "div",
      { class: "gleanit-scale", "data-role": "scale" },
      h(
        "div",
        { class: "gleanit-scale-ends", "aria-hidden": "true", "data-role": "focus-readout" },
        h("span", null, "他自己 ", left),
        h("span", null, right, " 你们"),
      ),
      h(
        "div",
        { class: "gleanit-scale-track" },
        h("div", { class: "gleanit-scale-limit", "aria-hidden": "true", "data-role": "scale-limit" }),
        input,
      ),
      h(
        "p",
        { class: "gleanit-meta", id: "sea-ways-floor", "data-role": "focus-floor" },
        `斜线那一段他不会去：至少留 ${percent(focus.floor_self)} 给自己。`,
      ),
    );
    // 位置是数据，不是样式：经 CSSOM 写进自定义属性，不产生内联样式属性。
    scale.style.setProperty("--gleanit-scale-limit", String(limit));
    scale.style.setProperty("--gleanit-scale-value", String(value));

    return panel(
      { key: "focus", title: "他听谁的", note: "往左，他更坚持自己的判断；往右，他更顺着你们的共识。" },
      panelBody(
        scale,
        this.#focusFailure === null
          ? null
          : h("p", { class: "gleanit-field-hint is-amber", "data-role": "focus-error" }, this.#focusFailure),
      ),
    );
  }

  #scheduleCommit(position: number): void {
    if (this.#commitTimer !== null) clearTimeout(this.#commitTimer);
    this.#commitTimer = setTimeout(() => {
      this.#commitTimer = null;
      void this.#commit(position);
    }, COMMIT_DELAY_MS);
  }

  async #commit(position: number): Promise<void> {
    if (!this.data || position === percent(this.data.focus.us_weight)) return;
    try {
      const { focus } = await this.ctx.api.focusSet((100 - position) / 100);
      this.data = { ...this.data, focus };
      this.#focusFailure = null;
      const settled = percent(focus.us_weight);
      this.ctx.say(`已调到：他自己 ${100 - settled}，你们 ${settled}。`);
    } catch (error) {
      // 没有调成：刻度回到守护进程里实际的位置。
      this.#focusFailure = `没有调成：${describeError(error)}`;
      this.ctx.alert(this.#focusFailure);
    }
    this.draw();
  }

  #rhythm({ lately }: SeaSelf): HTMLElement {
    const speakId = uniqueId("speak");
    const quietId = uniqueId("quiet");
    const current = quietKey(lately.quiet_hours);
    const guard = this.ctx.guard.bind(this.ctx);
    return panel(
      { key: "rhythm", title: "节律" },
      h(
        "div",
        { class: "gleanit-settings", "data-role": "alone-rhythm" },
        h(
          "div",
          { class: "gleanit-setting" },
          h("p", { class: "gleanit-setting-name", id: speakId }, "见面时"),
          choice({
            role: "alone-speak",
            labelledby: speakId,
            options: [
              { key: "yes", label: "可以先提一件事" },
              { key: "no", label: "等我先说" },
            ],
            current: lately.speak_first ? "yes" : "no",
            guard,
            pick: (key) => void this.#setRhythm({ speakFirst: key === "yes" }),
          }),
        ),
        h(
          "div",
          { class: "gleanit-setting" },
          h("p", { class: "gleanit-setting-name", id: quietId }, "不打扰的时候"),
          choice({
            role: "alone-quiet",
            labelledby: quietId,
            options: QUIET_CHOICES,
            current,
            guard,
            pick: (key) => {
              const picked = QUIET_CHOICES.find((option) => option.key === key);
              if (picked) void this.#setRhythm({ quietHours: picked.hours });
            },
          }),
          current === "custom" && lately.quiet_hours !== null
            ? h("p", { class: "gleanit-meta" }, `现在是 ${lately.quiet_hours.join("–")} 点，用 glit reflect --quiet-hours 设的。`)
            : null,
        ),
        this.#rhythmFailure === null
          ? null
          : h("p", { class: "gleanit-field-hint is-amber", "data-role": "rhythm-error" }, this.#rhythmFailure),
      ),
    );
  }

  async #setRhythm(change: { speakFirst: boolean } | { quietHours: readonly number[] | null }): Promise<void> {
    if (!this.data) return;
    const { speak_first, quiet_hours } = this.data.self.lately;
    const wanted = { speakFirst: speak_first, quietHours: quiet_hours, ...this.#rhythmWanted, ...change };
    this.#rhythmWanted = wanted;
    const { speakFirst, quietHours } = wanted;
    try {
      const self = await this.ctx.api.rhythmSet(speakFirst, quietHours);
      // 后面又点了一项：以后面那次的答复为准。
      if (this.#rhythmWanted !== wanted) return;
      if (this.data) this.data = { ...this.data, self };
      this.#rhythmFailure = null;
      this.ctx.say(
        `已改好：他${speakFirst ? "可以先提一件事" : "等你先说"}，${
          quietHours === null ? "随时可以回想和出去读" : `${quietHours.join("–")} 点之间不打扰`
        }。`,
      );
    } catch (error) {
      this.#rhythmFailure = `没有改成：${describeError(error)}`;
      this.ctx.alert(this.#rhythmFailure);
    }
    if (this.#rhythmWanted === wanted) this.#rhythmWanted = null;
    this.draw();
  }

  #alone({ lately }: SeaSelf): HTMLElement {
    const now = this.ctx.now();
    const pair = (term: string, text: string): HTMLElement => h("div", null, h("dt", null, term), h("dd", null, text));
    return panel(
      { key: "alone", title: "你不在的时候", note: "他用你的编程工具回想、出去读，模型也是用它的。" },
      h(
        "dl",
        { class: "gleanit-pairs", "data-role": "alone-did" },
        pair(
          "回想",
          lately.last_reflected_ms === null
            ? "还没有回想过你们的相处。你离开编程工具半小时后，他会自己回想一次。"
            : `${formatAgo(lately.last_reflected_ms, now)}回想过一段相处。`,
        ),
        pair(
          "好奇",
          lately.curious.length === 0 ? "眼下没有。回想时他起了好奇心，会排在这里。" : lately.curious.join("；"),
        ),
        pair(
          "下次想先提",
          lately.bring_up ?? (lately.speak_first ? "没有。真有必要时他才会先开口。" : "你让他等你先说。"),
        ),
        pair(
          "出去读",
          lately.last_explored_ms === null
            ? "还没有出去读过。他只用搜索和读网页，不碰你的文件。"
            : `${formatAgo(lately.last_explored_ms, now)}出去读过，记下了 ${lately.read.length} 条。没有核实过，只当参考。`,
        ),
      ),
      lately.read.length === 0
        ? null
        : h(
            "ul",
            { class: "gleanit-list", "data-role": "alone-read", "data-roving": true, "aria-label": "他读到的" },
            ...lately.read.map((item) =>
              h(
                "li",
                { class: cls("gleanit-row", this.currentClass(item.id)), "data-entry": item.id },
                this.pick(item.id, h("span", { class: "gleanit-row-text" }, excerpt(readText(item.text), 64))),
                h("time", { class: "gleanit-row-date" }, formatAgo(item.at_ms, now)),
              ),
            ),
          ),
    );
  }

  protected override first({ self }: Data): string | null {
    return self.lately.read[0]?.id ?? null;
  }

  protected override describe(id: string): Provenance | null {
    const item = this.data?.self.lately.read.find((entry) => entry.id === id);
    if (!item) return null;
    return {
      title: readText(item.text),
      lead: "这是他独处时自己读到、记下的。没有核实过，只当参考；编程工具里引用时会标明来源。",
      facts: [
        { term: "读到", value: formatDateTime(item.at_ms) },
        { term: "出处", value: /出处：(\S+)\s*$/u.exec(item.text)?.[1] ?? "没有写明" },
      ],
      link: { label: "在往事里看它", href: hrefFor("memories", item.id) },
    };
  }
}
