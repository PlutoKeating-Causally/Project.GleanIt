import type { Feat } from "~/components/Family";
import type { Lang } from "~/i18n/core";

export type DownloadMessages = {
  metaTitle: string;
  metaDescription: string;
  title: string;
  lead: string;
  install: { title: string; text: string; channel: string };
  packages: { title: string; text: string };
  steps: { title: string; cells: Feat[] };
  release: {
    stable: string;
    preview: string;
    fallback: string;
    loading: string;
    failed: string;
    retry: string;
    archive: string;
    version: string;
    size: string;
    missing: string;
  };
};

const zh: DownloadMessages = {
  metaTitle: "下载",
  metaDescription: "在 macOS、Windows 或 Linux 上安装 GleanIt，再接入你常用的 AI 工具。免费，源码公开。",
  title: "下载",
  lead: "选你电脑的系统，装好以后它会接上你已经在用的 AI 工具。免费，源码公开。",
  install: {
    title: "Linux 用一条命令安装",
    text: "安装器会识别 x64 或 arm64，先核对签名，再写入文件。想先试较新的改动，切换到预览版。",
    channel: "版本频道",
  },
  packages: {
    title: "下载安装包",
    text: "macOS 打开 dmg，把 GleanIt 拖进「应用程序」，第一次打开到「系统设置 → 隐私与安全性」里允许；Windows 直接运行，提示「未知发布者」时点「仍要运行」。每份都附签名与校验值。",
  },
  steps: {
    title: "装好以后",
    cells: [
      { title: "确认工具接入", text: "本机上找得到的编程工具已经接好。后来又装了新工具，运行 `glit connect`。", link: { text: "接上你的工具", href: "/docs/start/connect" } },
      { title: "说一句「记住」", text: "照常打开编程工具，说「记住：回答先给结论」。", link: { text: "在工具里怎么用", href: "/docs/guide/in-host" } },
      { title: "新开会话问一问", text: "换个会话再问一次，看看这条偏好用上了没有。", link: { text: "完整的安装说明", href: "/docs/start/install" } },
    ],
  },
  release: {
    stable: "稳定版（推荐）",
    preview: "预览版",
    fallback: "稳定版暂无这个系统的安装包，本次提供预览版",
    loading: "正在读取版本信息",
    failed: "暂时无法验证发行信息，请稍后重试。",
    retry: "重试",
    archive: "下载",
    version: "版本",
    size: "大小",
    missing: "所选频道暂时没有这个系统的安装包。",
  },
};

const en: DownloadMessages = {
  metaTitle: "Download",
  metaDescription: "Install GleanIt on macOS, Windows or Linux, then connect your usual AI tool. Free, with public source code.",
  title: "Download",
  lead: "Pick your system. Once installed, it connects to the AI tools you already use. Free, with public source code.",
  install: {
    title: "One command on Linux",
    text: "The installer detects x64 or arm64 and checks the signature before it writes anything. To try newer changes first, switch to preview.",
    channel: "Release channel",
  },
  packages: {
    title: "Download a package",
    text: "On macOS, open the dmg, drag GleanIt into Applications, and allow it under System Settings → Privacy & Security the first time. On Windows, run the installer and choose Run anyway if it mentions an unknown publisher. Each one comes with a signature and checksums.",
  },
  steps: {
    title: "Once it is installed",
    cells: [
      { title: "Check your tool connection", text: "Coding tools found on your computer are already connected. If you install another later, run `glit connect`.", link: { text: "Connect your tool", href: "/docs/start/connect" } },
      { title: "Say “remember”", text: "Open your coding tool as usual and say “Remember: lead with the conclusion.”", link: { text: "Using it in your tool", href: "/docs/guide/in-host" } },
      { title: "Ask in a new session", text: "Start another session, ask again, and see whether the preference is used.", link: { text: "Full installation guide", href: "/docs/start/install" } },
    ],
  },
  release: {
    stable: "Stable (recommended)",
    preview: "Preview",
    fallback: "No stable package for this system. Offering preview",
    loading: "Reading release information",
    failed: "Release information could not be verified. Please retry later.",
    retry: "Retry",
    archive: "Download",
    version: "Version",
    size: "Size",
    missing: "The selected channel has no package for this system yet.",
  },
};

export const messages: Record<Lang, DownloadMessages> = { zh, en };
