import { NEXT } from "~/i18n/core";
import type { Messages } from "~/lib/content";

export const messages: Messages = {
  zh: {
    metaTitle: "安全与信任",
    doc: {
      title: "安全与信任",
      lead: "数据在哪里，抹除意味着什么，出故障时会怎样。",
      blocks: [
        {
          kind: "rail",
          cols: 3,
          cells: [
            { num: "01", title: "数据在你的设备上", text: "云端只保存签名元数据；记忆正文经设备间 DirectIp 直连传输。" },
            { num: "02", title: "抹除就是删除", text: "抹除会删除正文与读取钥匙，这条内容从海里消失。" },
            { num: "03", title: "送出去的是原话", text: "带进对话的往事和回想时用到的对话，都照原样交给你接上的编程工具和它用的模型。上次回想送了什么，在控制台「设置」里能看。" },
            { num: "04", title: `每个工具看多少，由你拨（${NEXT} 起）`, text: "在控制台「连接」的「编程工具」里逐类开关；没写明自己是谁的工具，只看得到他是谁。" },
            { num: "05", title: "默认不上报", text: "没有统计，没有自动反馈。你点了发送，才会发出你看得到的那几行。", href: "/privacy" },
            { num: "06", title: "编程工具照常工作", text: "GleanIt 不可用时，你的编程工具仍可正常使用。" },
          ],
        },
      ],
    },
  },
  en: {
    metaTitle: "Security and trust",
    doc: {
      title: "Security and trust",
      lead: "Where your data is, what erasure means, and what happens when something is unavailable.",
      blocks: [
        {
          kind: "rail",
          cols: 3,
          cells: [
            { num: "01", title: "Data stays on your devices", text: "The cloud keeps only signed metadata; memory content travels directly between devices over DirectIp." },
            { num: "02", title: "Erasure deletes", text: "Erasure removes the content and its key; that item disappears from the sea." },
            { num: "03", title: "Sent as it is", text: "Memories brought into a chat and the conversations used for reflection go, unchanged, to the coding tool you connected and the model it uses. Settings on the console shows what the last reflection sent." },
            { num: "04", title: `You set what each tool sees (from ${NEXT})`, text: "Turn each kind of memory on or off per tool on the console. A tool that does not say who it is only learns who your agent is." },
            { num: "05", title: "Nothing reported by default", text: "No analytics and no automatic feedback. Only the lines you can see are sent, and only when you press Send.", href: "/privacy" },
            { num: "06", title: "Your host keeps working", text: "Your host remains usable when GleanIt is unavailable." },
          ],
        },
      ],
    },
  },
};
