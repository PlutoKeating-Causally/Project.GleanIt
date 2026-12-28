import type { Messages } from "~/lib/content";

export const messages: Messages = {
  zh: {
    metaTitle: "控制台",
    doc: {
      title: "控制台",
      lead: "看他是谁、记得什么，改掉记错的事，拨每个工具看多少。",
      blocks: [
        { kind: "figure", id: "console" },
        { kind: "h2", id: "open", text: "打开" },
        { kind: "cmd", head: "Terminal", text: "glit open" },
        { kind: "p", text: "它在本机打开。平时不用常来：想看看他是谁、最近变了什么时再打开。日常的事在编程工具里说一句话就够，见[在编程工具里怎么用](/docs/guide/in-host)。" },
        { kind: "h2", id: "pages", text: "五个标签" },
        {
          kind: "rail",
          cols: 3,
          cells: [
            { num: "01", title: "总览", text: "有没有事等你，最近记了什么。" },
            { num: "02", title: "记忆", text: "往事、关于你、你们之间，每一条都带出处，可以改、不主动提或抹除。改动记录按时间排开。" },
            { num: "03", title: "他", text: "他是谁、守着哪些底线，最近变了什么。他更听谁的、什么时候先开口，由你调。" },
            { num: "04", title: "连接", text: "每个编程工具看多少，由你拨。让他读你的笔记文件夹、订阅和 Notion，也在这里；丢了的设备在这里吊销。" },
            { num: "05", title: "设置", text: "他上次回想时送出去的原样，也可以在这里给我们写反馈。" },
          ],
        },
        { kind: "h2", id: "lines", text: "他的底线" },
        { kind: "p", text: "底线是他无论如何不做的几件事，在权威等级的最上面。它由他自己写，你在这里能看到每一条是什么时候立下的、为什么。" },
        { kind: "p", text: "你有想法，聊天时跟他说。文件、网页和别的 Agent 都改不了它。" },
      ],
    },
  },
  en: {
    metaTitle: "Console",
    doc: {
      title: "Console",
      lead: "See who your agent is and what it remembers, fix what is wrong, and set how much each tool may see.",
      blocks: [
        { kind: "figure", id: "console" },
        { kind: "h2", id: "open", text: "Open it" },
        { kind: "cmd", head: "Terminal", text: "glit open" },
        { kind: "p", text: "It opens on this machine. This is a place for rare, deliberate things: seeing who your agent is and what changed lately. Everyday actions stay in the host, one sentence each; see [Inside the host](/docs/guide/in-host)." },
        { kind: "h2", id: "pages", text: "Five tabs" },
        {
          kind: "rail",
          cols: 3,
          cells: [
            { num: "01", title: "Overview", text: "Whether anything is waiting for you, and what was saved lately." },
            { num: "02", title: "Memory", text: "Memories, what it knows about you, and what is between you. Each item shows its source and can be corrected, muted or erased. Changes are listed in order of time." },
            { num: "03", title: "Agent", text: "Who your agent is, its bottom lines, and what changed lately. You set whose judgement it leans on and when it may speak first." },
            { num: "04", title: "Connections", text: "Set how much each coding tool may see. Let your agent read your notes folders, feeds and Notion, and revoke a device you have lost." },
            { num: "05", title: "Settings", text: "Exactly what was sent out the last time your agent reflected, and a place to send us feedback." },
          ],
        },
        { kind: "h2", id: "lines", text: "Its bottom lines" },
        { kind: "p", text: "Bottom lines are the few things your agent will never do. They sit at the top of the authority levels. Your agent writes them, and here you can see when and why each one was set." },
        { kind: "p", text: "If you have thoughts about them, say so in conversation. Files, web pages and other agents cannot change them." },
      ],
    },
  },
};
