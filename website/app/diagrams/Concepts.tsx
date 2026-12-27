import type { Lang } from "~/i18n/core";
import { Bar, Box, Canvas, Corners, Node, Rule, T, Trace, Wire, ink, line } from "./kit";

/* ── 控制台：线框 ──────────────────────────────── */

type ConsoleLabels = {
  aria: string;
  tabs: string[];
  subs: string[];
  signed: string;
  from: string;
};

const consolePage: Record<Lang, ConsoleLabels> = {
  zh: {
    aria: "线框示意：控制台。顶上五个标签：总览、记忆、他、连接、设置。「记忆」里有往事、关于你、你们之间、改动记录四页。左边是一条条往事，右边的便笺写着选中那一条从哪里来。整个界面没有聊天框。",
    tabs: ["总览", "记忆", "他", "连接", "设置"],
    subs: ["往事", "关于你", "你们之间", "改动记录"],
    signed: "你说的",
    from: "从哪里来",
  },
  en: {
    aria: "Wireframe: the console. Five tabs on top: Overview, Memory, Agent, Connections, Settings. Memory holds four pages: Memories, About you, Between you, Changes. Memories are listed on the left; the note on the right says where the selected one came from. There is no chat box anywhere.",
    tabs: ["Overview", "Memory", "Agent", "Connections", "Settings"],
    subs: ["Memories", "About you", "Between you", "Changes"],
    signed: "you said this",
    from: "Where from",
  },
};

export function ConsoleWide({ lang }: { lang: Lang }) {
  const t = consolePage[lang];
  return (
    <Canvas id="console-wide" w={760} h={360} label={t.aria}>
      {t.tabs.map((tab, i) => (
        <T key={tab} x={380 + (i - 2) * 112} y={28} size={13} anchor="middle" weight={i === 1 ? 500 : undefined} fill={i === 1 ? ink.white : ink.secondary}>
          {tab}
        </T>
      ))}
      <line x1="236" y1="43" x2="300" y2="43" stroke={ink.white} strokeWidth="1.5" />

      {t.subs.map((sub, i) => (
        <T key={sub} x={42 + i * 112} y={84} size={12.5} weight={i === 0 ? 500 : undefined} fill={i === 0 ? ink.white : ink.secondary}>
          {sub}
        </T>
      ))}
      <Rule y={100.5} x1={24} x2={736} />

      <Box x={24} y={124} w={456} h={212} />
      <rect x={24} y={124} width={456} height={53} fill={ink.white} fillOpacity="0.06" />
      {[0, 1, 2, 3].map((row) => (
        <g key={row}>
          <Bar x={42} y={142 + row * 53} w={[236, 188, 264, 204][row] ?? 200} o={0.45} />
          <Bar x={42} y={158 + row * 53} w={96} h={4} o={0.16} />
          <Bar x={402} y={142 + row * 53} w={60} h={4} o={0.16} />
          {row > 0 && <Rule y={124.5 + row * 53} x1={24} x2={480} />}
        </g>
      ))}

      <Corners x={504} y={124} w={232} h={148} />
      <T x={522} y={152} size={13} fill={ink.white}>{t.from}</T>
      <T x={718} y={152} size={12.5} anchor="end" fill={ink.amber}>{t.signed}</T>
      <Bar x={522} y={174} w={184} o={0.45} />
      <Bar x={522} y={196} w={140} o={0.26} />
      <Bar x={522} y={218} w={168} o={0.26} />
      <Bar x={522} y={240} w={96} o={0.26} />
    </Canvas>
  );
}

export function ConsoleCompact({ lang }: { lang: Lang }) {
  const t = consolePage[lang];
  return (
    <Canvas id="console-compact" w={360} h={410} label={t.aria}>
      <text x="16" y="28" fontFamily="var(--gleanit-font-sans)" fontSize={lang === "zh" ? 13 : 11.5}>
        {t.tabs.map((tab, i) => (
          <tspan key={tab} dx={i === 0 ? 0 : lang === "zh" ? 26 : 10} fill={i === 1 ? ink.white : ink.secondary} fontWeight={i === 1 ? 500 : undefined}>
            {tab}
          </tspan>
        ))}
      </text>
      <text x="16" y="66" fontFamily="var(--gleanit-font-sans)" fontSize="11.5">
        {t.subs.map((sub, i) => (
          <tspan key={sub} dx={i === 0 ? 0 : 14} fill={i === 0 ? ink.white : ink.secondary} fontWeight={i === 0 ? 500 : undefined}>
            {sub}
          </tspan>
        ))}
      </text>
      <Rule y={82.5} x1={0} x2={360} />

      <Corners x={16} y={104} w={328} h={132} />
      <T x={34} y={132} size={13} fill={ink.white}>{t.from}</T>
      <T x={326} y={132} size={12.5} anchor="end" fill={ink.amber}>{t.signed}</T>
      <Bar x={34} y={154} w={248} o={0.45} />
      <Bar x={34} y={176} w={184} o={0.26} />
      <Bar x={34} y={198} w={216} o={0.26} />

      <Box x={16} y={258} w={328} h={132} />
      {[0, 1, 2].map((row) => (
        <g key={row}>
          <Bar x={34} y={274 + row * 44} w={[196, 164, 212][row] ?? 180} o={0.45} />
          <Bar x={34} y={287 + row * 44} w={84} h={4} o={0.16} />
          {row > 0 && <Rule y={258.5 + row * 44} x1={16} x2={344} />}
        </g>
      ))}
    </Canvas>
  );
}

/* ── 多设备：两台设备直连同步，中间没有中继，内容不经过云端 ─────────── */

type TopologyLabels = {
  aria: string;
  a: string;
  aNote: string;
  link: string;
  linkNote: string;
  b: string;
  bNote: string;
  cipher: string;
  blind: string;
};

const topology: Record<Lang, TopologyLabels> = {
  zh: {
    aria: "拓扑图：已有的设备与新设备直连同步，中间没有中继。两台设备上读得到内容；连接里只有密文，内容不经过云端。",
    a: "已有的设备",
    aNote: "内容在这里读得到",
    link: "直连",
    linkNote: "中间没有中继",
    b: "新设备",
    bNote: "配对后是同一个他",
    cipher: "密文",
    blind: "不经过云端",
  },
  en: {
    aria: "Topology: the device you already have and a new device sync over a direct connection with no relay in between. Content is readable on the two devices; the connection carries only ciphertext, and content never goes through the cloud.",
    a: "Your current device",
    aNote: "content is readable here",
    link: "Direct connection",
    linkNote: "no relay in between",
    b: "New device",
    bNote: "the same agent after pairing",
    cipher: "ciphertext",
    blind: "never via the cloud",
  },
};

export function TopologyWide({ lang }: { lang: Lang }) {
  const t = topology[lang];
  const id = "topology-wide";
  return (
    <Canvas id={id} w={760} h={212} label={t.aria}>
      <Trace id={id} d="M228 96H278" />
      <Trace id={id} d="M482 96H532" />
      <Box x={24} y={56} w={204} h={80} active />
      <Box x={278} y={56} w={204} h={80} />
      <Box x={532} y={56} w={204} h={80} active />
      <T x={42} y={90} size={15} weight={500} fill={ink.white}>{t.a}</T>
      <T x={42} y={114} size={13}>{t.aNote}</T>
      <T x={296} y={90} size={15} weight={500} fill={ink.white}>{t.link}</T>
      <T x={296} y={114} size={13}>{t.linkNote}</T>
      <T x={550} y={90} size={15} weight={500} fill={ink.white}>{t.b}</T>
      <T x={550} y={114} size={13}>{t.bNote}</T>
      <T x={253} y={170} size={12.5} anchor="middle" fill={ink.bright} mono>{t.cipher}</T>
      <T x={507} y={170} size={12.5} anchor="middle" fill={ink.bright} mono>{t.cipher}</T>
      <Wire d="M253 104V154" dashed />
      <Wire d="M507 104V154" dashed />
      <T x={380} y={170} size={13} anchor="middle" fill={ink.subtle}>{t.blind}</T>
    </Canvas>
  );
}

export function TopologyCompact({ lang }: { lang: Lang }) {
  const t = topology[lang];
  const id = "topology-compact";
  return (
    <Canvas id={id} w={360} h={388} label={t.aria}>
      <Trace id={id} d="M72 104V152" />
      <Trace id={id} d="M72 232V280" />
      <Box x={24} y={28} w={312} h={76} active />
      <Box x={24} y={152} w={312} h={80} />
      <Box x={24} y={280} w={312} h={76} active />
      <T x={42} y={60} size={15} weight={500} fill={ink.white}>{t.a}</T>
      <T x={42} y={84} size={13}>{t.aNote}</T>
      <T x={42} y={184} size={15} weight={500} fill={ink.white}>{t.link}</T>
      <T x={42} y={208} size={13}>{t.linkNote}</T>
      <T x={318} y={208} size={12.5} anchor="end" fill={ink.subtle}>{t.blind}</T>
      <T x={42} y={312} size={15} weight={500} fill={ink.white}>{t.b}</T>
      <T x={42} y={336} size={13}>{t.bNote}</T>
      <T x={90} y={133} size={12.5} fill={ink.bright} mono>{t.cipher}</T>
      <T x={90} y={261} size={12.5} fill={ink.bright} mono>{t.cipher}</T>
    </Canvas>
  );
}

/* ── 安全与信任：权威等级，以及每一级怎么改 ────────────────────────── */

type LevelsLabels = {
  aria: string;
  cols: [string, string, string];
  rows: { name: string; what: string; how: string }[];
};

const levels: Record<Lang, LevelsLabels> = {
  zh: {
    aria: "权威等级，自上而下：底线、核心、关系、往事。底线由他自己写，别人改不了；其余三级由独立审查通过后才写回。",
    cols: ["等级", "是什么", "怎么改"],
    rows: [
      { name: "底线", what: "他无论如何不做的几件事", how: "只有他自己能写" },
      { name: "核心", what: "他是谁，看重什么", how: "独立审查后写回" },
      { name: "关系", what: "你们之间", how: "独立审查后写回" },
      { name: "往事", what: "聊过的事，带出处", how: "独立审查后写回" },
    ],
  },
  en: {
    aria: "Authority levels, top to bottom: bottom lines, core, relationship, memories. Only your agent writes its bottom lines; the other three are written back only after independent review.",
    cols: ["Level", "What it is", "How it changes"],
    rows: [
      { name: "Bottom lines", what: "what it will never do", how: "only by your agent" },
      { name: "Core", what: "who your agent is, what it values", how: "after independent review" },
      { name: "Relationship", what: "what is between you", how: "after independent review" },
      { name: "Memories", what: "what was said, with sources", how: "after independent review" },
    ],
  },
};

export function LevelsWide({ lang }: { lang: Lang }) {
  const t = levels[lang];
  const id = "levels-wide";
  const ys = [80, 128, 176, 224];
  return (
    <Canvas id={id} w={760} h={254} label={t.aria}>
      <T x={56} y={30} size={12.5} fill={ink.subtle} mono>{t.cols[0]}</T>
      <T x={236} y={30} size={12.5} fill={ink.subtle} mono>{t.cols[1]}</T>
      <T x={736} y={30} size={12.5} anchor="end" fill={ink.subtle} mono>{t.cols[2]}</T>
      <Rule y={46.5} x1={0} x2={760} />
      {ys.slice(1).map((y) => (
        <Rule key={y} y={y - 23.5} x1={56} x2={760} />
      ))}
      <Trace id={id} d="M28 80V224" />
      {t.rows.map((row, i) => {
        const y = ys[i] ?? 0;
        return (
          <g key={row.name}>
            <Node x={28} y={y} mark={i === 0 ? "end" : "pass"} />
            <T x={56} y={y + 5} size={15} weight={500} fill={ink.white}>{row.name}</T>
            <T x={236} y={y + 5} size={13.5}>{row.what}</T>
            <T x={736} y={y + 5} size={13.5} anchor="end" fill={i === 0 ? ink.ice : ink.bright}>{row.how}</T>
          </g>
        );
      })}
    </Canvas>
  );
}

export function LevelsCompact({ lang }: { lang: Lang }) {
  const t = levels[lang];
  const id = "levels-compact";
  const ys = [40, 110, 180, 250];
  return (
    <Canvas id={id} w={360} h={310} label={t.aria}>
      {ys.slice(1).map((y) => (
        <Rule key={y} y={y - 25.5} x1={50} x2={360} />
      ))}
      <Trace id={id} d="M28 40V250" />
      {t.rows.map((row, i) => {
        const y = ys[i] ?? 0;
        return (
          <g key={row.name}>
            <Node x={28} y={y} mark={i === 0 ? "end" : "pass"} />
            <T x={50} y={y + 5} size={15} weight={500} fill={ink.white}>{row.name}</T>
            <T x={344} y={y + 5} size={12.5} anchor="end" fill={i === 0 ? ink.ice : ink.bright}>{row.how}</T>
            <T x={50} y={y + 27} size={12.5}>{row.what}</T>
          </g>
        );
      })}
    </Canvas>
  );
}

/* ── 带走：一次导出，两样东西 ──────────────────────────────────────── */

type ExportLabels = {
  aria: string;
  sea: string;
  seaNote: string;
  readable: string;
  readableNote: string;
  sealed: string;
  sealedNote: string;
};

const exportSplit: Record<Lang, ExportLabels> = {
  zh: {
    aria: "拓扑图：从这台设备上的海，一次导出得到两样东西——人能直接读的文档，和可以原样恢复的密文。",
    sea: "海",
    seaNote: "在这台设备上",
    readable: "人能读的文档",
    readableNote: "直接打开就能读",
    sealed: "可恢复的密文",
    sealedNote: "原样恢复成同一个他",
  },
  en: {
    aria: "Topology: one export from the sea on this device yields two things: documents a person can read, and ciphertext that restores everything as it was.",
    sea: "The sea",
    seaNote: "on this device",
    readable: "Readable documents",
    readableNote: "open them and read",
    sealed: "Restorable ciphertext",
    sealedNote: "restores the same agent",
  },
};

function ExportBody({ id, t, cx, left, right, w }: { id: string; t: ExportLabels; cx: number; left: number; right: number; w: number }) {
  return (
    <Canvas id={id} w={w} h={236} label={t.aria}>
      <Trace id={id} d={`M${cx} 88V124H${left}V160`} />
      <Trace id={id} d={`M${cx} 124H${right}V160`} />
      <Box x={cx - 100} y={28} w={200} h={60} active solid />
      <T x={cx} y={54} size={15} weight={500} anchor="middle" fill={ink.white}>{t.sea}</T>
      <T x={cx} y={74} size={12.5} anchor="middle">{t.seaNote}</T>
      <T x={cx + 12} y={112} size={12.5} fill={ink.bright} mono>glit export</T>
      <Node x={left} y={164} mark="pass" />
      <Node x={right} y={164} mark="end" />
      <T x={left} y={196} size={14.5} weight={500} anchor="middle" fill={ink.white}>{t.readable}</T>
      <T x={left} y={216} size={12.5} anchor="middle">{t.readableNote}</T>
      <T x={right} y={196} size={14.5} weight={500} anchor="middle" fill={ink.white}>{t.sealed}</T>
      <T x={right} y={216} size={12.5} anchor="middle">{t.sealedNote}</T>
    </Canvas>
  );
}

export function ExportWide({ lang }: { lang: Lang }) {
  return <ExportBody id="export-wide" t={exportSplit[lang]} cx={380} left={190} right={570} w={760} />;
}

export function ExportCompact({ lang }: { lang: Lang }) {
  return <ExportBody id="export-compact" t={exportSplit[lang]} cx={180} left={90} right={270} w={360} />;
}
