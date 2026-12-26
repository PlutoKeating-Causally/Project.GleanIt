import { Link } from "react-router";
import art from "@brand/gleanit-square.svg?url&no-inline";
import { Arrow, ArrowLink, Faq, Rows, SiteBlock } from "~/components/Family";
import { langFromPath, localized, useLang } from "~/i18n/core";
import { pageMeta } from "~/lib/meta";
import { messages } from "./i18n";

export function meta({ location }: { location: { pathname: string } }) {
  const m = messages[langFromPath(location.pathname)];
  return pageMeta(m.metaTitle, m.metaDescription);
}

export default function Home() {
  const lang = useLang();
  const m = messages[lang];
  const link = (path: string) => localized(lang, path);
  return (
    <>
      <section className="site-gallery site-on-deep" data-skel="hero">
        <div className="site-gallery-text">
          <img className="site-hero-icon" src="/favicon.svg" alt="" width={72} height={72} data-skel="hero-icon" />
          <h1 className="site-h1" data-skel="hero-title">{m.hero.title}</h1>
          <p className="site-lead" data-skel="hero-sub">{m.hero.lead}</p>
          <div className="site-actions">
            <Link to={link("/download")} className="site-btn" data-skel="btn-primary">{m.hero.download}</Link>
            <Link to={link("/docs")} className="site-btn is-ghost" data-skel="btn-secondary">{m.hero.docs} <Arrow /></Link>
          </div>
          <p className="site-meta" data-skel="hero-micro">{m.hero.meta}</p>
        </div>
        <figure className="site-frame-art"><img src="/art/field.webp" alt={m.art.field} width={896} height={704} fetchPriority="high" /></figure>
      </section>

      <SiteBlock id="how" head={m.how}>
        <div className="site-duo" data-skel="demo">
          <div className="site-rows">
            {m.how.more.map(([name, text]) => <div key={name}><h3>{name}</h3><p>{text}</p></div>)}
          </div>
          <div className="site-term" role="group" aria-label={m.how.project}>
            <p className="site-term-bar">Claude Code · {m.how.project}</p>
            <div className="site-term-body">
              <p className="is-you">&gt; {m.how.said}</p>
              <p>{m.how.saved}</p>
              <p className="is-fresh">{m.how.gotLabel}</p>
              <p className="is-you">&gt; {m.how.ask}</p>
              <p>{m.how.draft}</p>
            </div>
          </div>
        </div>
      </SiteBlock>

      <SiteBlock id="features" className="site-on-wall" head={m.features}>
        <div className="site-duo">
          <div className="site-sheet"><Rows cells={m.features.cells} lang={lang} /></div>
          <figure className="site-frame-art"><img src="/art/desk.webp" alt={m.art.desk} width={1216} height={832} loading="lazy" /></figure>
        </div>
      </SiteBlock>

      <SiteBlock id="control" head={m.control}>
        <div className="site-duo is-wide">
          <Rows cells={m.control.cells} lang={lang} />
          {lang === "zh"
            ? <img className="site-shot" src="/art/memories.webp" alt={m.art.memories} width={1400} height={950} loading="lazy" />
            : <img className="site-art is-paint" src="/art/shelf.webp" alt={m.art.shelf} width={1216} height={832} loading="lazy" />}
        </div>
      </SiteBlock>

      <SiteBlock id="faq" head={m.faq}><Faq items={m.faq.items} lang={lang} /></SiteBlock>

      <section id="start" className="site-start" data-skel="band">
        <div className="site-start-text">
          <p className="site-eyebrow">{m.start.eyebrow}</p>
          <h2 className="site-start-title" data-skel="band-title">{m.start.title}</h2>
          <p className="site-start-sub">{m.start.text}</p>
          <div className="site-actions">
            <Link to={link("/download")} className="site-btn">{m.hero.download}</Link>
            <Link to={link("/docs")} className="site-btn is-ghost">{m.hero.docs} <Arrow /></Link>
          </div>
          <ArrowLink to={link("/docs/start/connect")} text={m.start.extra} className="site-accent-link site-start-extra" />
        </div>
        <div className="site-start-art" aria-hidden="true" data-skel="band-art"><img src={art} alt="" width={400} height={400} /></div>
      </section>
    </>
  );
}
