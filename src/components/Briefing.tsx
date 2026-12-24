import { useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { Select } from "@primer/react";
import { api, isDesktop } from "../lib/api";
import { askedFor, loadDays, movedGap, movedText, outsideText, PERIODS, saveDays, stampOf, stuck, stuckGaps, type Moved, type Stuck } from "../lib/briefing";
import { ATTENTION, howText } from "../lib/landed";
import { HIDDEN_TEXT, isPrivate } from "../lib/org";
import { localDay } from "../lib/record";
import type { Project } from "../lib/types";
import { useNow } from "../lib/useNow";
import type { Note } from "../lib/watch";
import type { Work } from "../lib/work";
import { ProgramLead } from "./ProgramLead";

const SHOWN = 5;

interface Props {
  projects: Project[]; /** Every checked-out project, also outside Home's filter. */ all?: Project[]; notes: Record<string, Note>; work: Work | null; useGh: boolean; hidePrivate: boolean;
  /** Folders without data: still being read, or failed. */ unread: number;
  /** Repositories that are not checked out: the briefing does not cover them. */ outside: number;
  scanning: boolean;
  /** The group or repository Home is filtered to. */ within?: string;
  onOpen: (path: string) => void;
}

/** The program lead, then `children`, then what moved and what is stuck, across the projects shown on Home. The lead writes from the same facts, so it is made here. */
export function Briefing({ children, ...props }: Props & { children?: ReactNode }) {
  const { projects, notes } = props;
  const now = useNow();
  const [days, setDays] = useState(loadDays);
  const [got, setGot] = useState<Record<string, { days: number; moved: Moved }>>({});
  const [error, setError] = useState<string | null>(null);
  // the stamp each project was last asked with, so that a change in one project reads only its record again
  const sent = useRef<Record<string, string>>({});
  const asked = askedFor(projects, notes, now);
  const stamps = JSON.stringify(asked.map((a) => [a.path, stampOf(a, notes, days, now)]));
  useEffect(() => {
    const due = asked.filter((a) => sent.current[a.path] !== stampOf(a, notes, days, now));
    if (!due.length) return;
    // projects arrive one after the other at the start: asked for together
    const t = setTimeout(() => {
      const with_ = due.map((a) => [a.path, stampOf(a, notes, days, now)] as const);
      for (const [path, stamp] of with_) sent.current[path] = stamp;
      const still = (path: string) => with_.some(([p, stamp]) => p === path && sent.current[p] === stamp);
      api.briefing(due, Math.floor(Date.now() / 1000) - days * 86_400).then(
        (list) => { setGot((g) => ({ ...g, ...Object.fromEntries(list.filter((m) => still(m.path)).map((m) => [m.path, { days, moved: m }])) })); setError(null); },
        (e) => { for (const [path] of with_) if (still(path)) delete sent.current[path]; setError(String(e?.message ?? e)); },
      );
    }, 300);
    return () => clearTimeout(t);
  }, [stamps]); // eslint-disable-line react-hooks/exhaustive-deps
  const moved = asked.flatMap((a) => (got[a.path]?.days === days ? [got[a.path].moved] : []));
  const landed = Object.fromEntries(Object.entries(got).map(([path, g]) => [path, g.moved.newest]));
  return (
    <>
      <ProgramLead {...props} all={props.all ?? projects} days={days} landed={landed} />
      {children}
      <WhatMoved {...props} days={days} onDays={(d) => { setDays(d); saveDays(d); }} moved={moved} asked={asked.length} error={error} now={now} />
      <WhatIsStuck {...props} landed={landed} now={now} />
    </>
  );
}

interface MovedProps extends Props { days: number; onDays: (days: number) => void; moved: Moved[]; /** Projects the records were asked for. More than `moved`: some are being read. */ asked: number; error: string | null; now: number }

export function WhatMoved({ projects, useGh, hidePrivate, scanning, unread, outside, within, onOpen, days, onDays, moved, asked, error, now }: MovedProps) {
  const at = useMemo(() => new Map(projects.map((p) => [p.path, p])), [projects]);
  const of = (m: Moved) => at.get(m.path);
  const list = moved.filter(of);
  const some = list.filter((m) => m.total > 0).sort((a, b) => b.changes[0].when - a.changes[0].when);
  const gaps = list.filter((m) => m.total === 0 && movedGap(m, now, true));
  const total = some.reduce((sum, m) => sum + m.total, 0);
  const place = within ? ` in ${within}` : "";
  const partly = gaps.length > 0 || unread > 0 || outside > 0;
  const said = () => {
    if (error) return `⚠ The saved records could not be read${hidePrivate ? "" : `: ${error}`}.`;
    if (list.length < asked) return "Reading the saved records…";
    if (scanning && !total) return "Reading projects…";
    if (total) return `${total} ${total === 1 ? "change" : "changes"} landed${place} in ${some.length} ${some.length === 1 ? "project" : "projects"}.`;
    if (partly) return `Nothing landed${place} in what was read.`;
    return list.length ? `Nothing landed${place} in this period.` : `No project${place} is on GitHub, so there is nothing to list.`;
  };
  return (
    <section className="panel" aria-label="What moved">
      <div className="ph">
        <h2>What moved</h2>
        <label className="sort">Period: <Select value={String(days)} onChange={(e) => onDays(Number(e.target.value))}>{PERIODS.map((p) => <Select.Option key={p.days} value={String(p.days)}>{p.label}</Select.Option>)}</Select></label>
      </div>
      <p className="pnote" role="status">{said()}</p>
      <ul className="hrows">
        {some.map((m) => <MovedRow key={m.path} m={m} p={of(m)!} masked={hidePrivate && isPrivate(of(m)!)} now={now} onOpen={onOpen} />)}
      </ul>
      {gaps.length > 0 && (
        <details className="hmore">
          <summary>{gaps.length} {gaps.length === 1 ? "project was" : "projects were"} not read in full</summary>
          <ul className="hrows">{gaps.map((m) => <li key={m.path} className="hrow"><div className="hbody"><span className="htitle">{of(m)!.name}</span><span className="hsub">{movedGap(m, now, hidePrivate && isPrivate(of(m)!))}</span></div></li>)}</ul>
        </details>
      )}
      {outside > 0 && <p className="pnote small">{outsideText(outside)}</p>}
      {!isDesktop ? <p className="pnote small">Landed changes are saved only in the desktop app.</p>
        : !useGh && list.length > 0 && <p className="pnote small">GitHub PRs is off, so what landed is not read by itself.</p>}
    </section>
  );
}

function MovedRow({ m, p, masked, now, onOpen }: { m: Moved; p: Project; masked: boolean; now: number; onOpen: Props["onOpen"] }) {
  const gap = movedGap(m, now, masked);
  return (
    <li className="hrow">
      <details className="hbody brief">
        <summary><span className="htitle">{p.name}</span> <span className="hsub">{movedText(m)}</span></summary>
        <ul className="brief-list">
          {m.changes.map((c) => (
            <li key={c.sha}>
              {masked ? HIDDEN_TEXT : c.title || "(no title)"}
              <span className="hsub">{localDay(new Date(c.when * 1000))} · {howText(c.how, null, masked)}{c.verdict === "pass" ? " · ✓ Spot check passed" : c.verdict === "fail" ? " · ✕ Spot check failed" : c.attention.length > 0 && ` · ⚠ ${c.attention.map((a) => ATTENTION[a]).join(", ")}`}</span>
            </li>
          ))}
          {m.total > m.changes.length && <li className="hsub">{m.total - m.changes.length} more: see Landed on the project's page.</li>}
        </ul>
      </details>
      <button type="button" className="act" aria-label={`Open: ${p.name}`} onClick={() => onOpen(p.path)}>Open</button>
      {gap && <span className="hsub">⚠ {gap}</span>}
    </li>
  );
}

export function WhatIsStuck({ projects, notes, work, useGh, hidePrivate, scanning, unread, outside, within, onOpen, landed, now }: Props & { landed?: Record<string, number | null | undefined>; now: number }) {
  const rows = stuck(projects, notes, work, !within, now, landed);
  const gaps = [...stuckGaps(projects, notes, work, useGh, isDesktop), ...(outside ? [outsideText(outside)] : [])];
  const place = within ? ` in ${within}` : "";
  const draw = (some: Stuck[]) => (
    <ul className="hrows">
      {some.map((r, i) => {
        const masked = hidePrivate && r.private;
        const text = masked ? r.hidden : r.text;
        const name = masked && !r.path ? "Private repository" : r.project;
        return (
          <li key={i} className="hrow">
            <span className={`kind ${r.tone}`}><span aria-hidden="true">{r.glyph}</span> {r.label}</span>
            <div className="hbody"><span className="htitle">{text}</span><span className="hsub">{name}</span></div>
            {r.path && <button type="button" className="act" aria-label={`Open: ${text} (${name})`} onClick={() => onOpen(r.path!)}>Open</button>}
          </li>
        );
      })}
    </ul>
  );
  const more = rows.length - SHOWN;
  return (
    <section className="panel" aria-label="What is stuck">
      <h2 className="ph">What is stuck</h2>
      {rows.length === 0 && <p className="pnote">{scanning ? "Reading projects…" : gaps.length || unread ? `Nothing is stuck${place} in what was read.` : `Nothing is stuck${place}.`}</p>}
      {draw(rows.slice(0, SHOWN))}
      {more > 0 && <details className="hmore"><summary>{more} more</summary>{draw(rows.slice(SHOWN))}</details>}
      {gaps.map((t) => <p key={t} className="pnote small">{t}</p>)}
    </section>
  );
}
