// 关于你：左是偏好（他据此调整做法），右是事实（他据此理解你）。
import type { SeaUser } from "../api/types.js";
import { hrefFor, viewInfo } from "../shell/routes.js";
import { h, redraw } from "../ui/dom.js";
import { count, panel, panelBody } from "../ui/panel.js";
import { situation } from "../ui/situation.js";
import type { ViewContext } from "./base.js";
import { EntryView, rowOf, type EntryRow } from "./entry.js";

export class UserView extends EntryView<SeaUser> {
  constructor(ctx: ViewContext) {
    super(ctx, viewInfo("user"));
  }

  protected fetch(): Promise<SeaUser> {
    return this.ctx.api.user();
  }

  #preferences(): EntryRow[] {
    return (this.data?.preferences ?? []).map((preference) => ({
      id: preference.id,
      text: preference.statement,
      since_ms: preference.since_ms,
      by_owner: preference.by_owner,
      muted: false,
      item: null,
    }));
  }

  #facts(): EntryRow[] {
    return (this.data?.facts ?? []).map(rowOf);
  }

  protected override first({ preferences, facts }: SeaUser): string | null {
    return (preferences[0] ?? facts[0])?.id ?? null;
  }

  protected find(id: string): EntryRow | null {
    return [...this.#preferences(), ...this.#facts()].find((entry) => entry.id === id) ?? null;
  }

  protected neighbour(id: string): string | undefined {
    const column = this.#facts().some((entry) => entry.id === id) ? this.#facts() : this.#preferences();
    const index = column.findIndex((entry) => entry.id === id);
    return (column[index + 1] ?? column[index - 1])?.id;
  }

  protected async reread(): Promise<void> {
    this.data = await this.ctx.api.user();
    this.draw();
  }

  protected render(): void {
    const preferences = this.#preferences();
    const facts = this.#facts();
    if (preferences.length === 0 && facts.length === 0) {
      redraw(this.body, [
        situation({
          kind: "user-empty",
          tone: "neutral",
          word: "还没有",
          title: "他还没有记下关于你的事",
          body: "偏好和事实都从相处里来：你怎么说话、在意什么、提到过什么。不用专门告诉他，也不用在这里填。",
          steps: [
            { title: "接上编程工具", text: "在终端运行 glit connect。" },
            { title: "照常用你的工具", text: "聊过的会收回来，审过一遍才写下。" },
            { title: "回来核对", text: "他记下的每一条都在这里，可以改、不主动提或抹除。" },
          ],
          link: { label: "看编程工具接上没有", href: hrefFor("hosts") },
        }),
      ]);
      return;
    }
    redraw(this.body, [
      this.#section("preferences", "偏好", "他照着做", preferences, {
        title: "他还没有记下你的偏好",
        body: "你在相处里反复表现出的做法会被记到这里：怎么回答、多长、什么语气。",
      }),
      this.#section("facts", "事实", "他据此理解你", facts, {
        title: "他还没有记下关于你的事实",
        body: "你提到过的、关于你自己的事会被记到这里：你做什么、在意什么、正在经历什么。",
      }),
    ]);
  }

  #section(
    key: string,
    title: string,
    note: string,
    entries: readonly EntryRow[],
    empty: { title: string; body: string },
  ): HTMLElement {
    return panel(
      { key, title, note, aside: count(`${entries.length} 条`) },
      entries.length === 0
        ? panelBody(
            situation({ kind: `${key}-empty`, tone: "neutral", word: "还没有", ...empty, compact: true, headingLevel: 3 }),
          )
        : h("div", null, this.entryList(title, entries)),
    );
  }
}
