import { useEffect, useMemo, useState } from "react";
import { Select } from "@primer/react";
import { api, isDesktop } from "../lib/api";
import { askedFor, loadDays, movedGap, movedText, PERIODS, saveDays, stuck, stuckGaps, type Moved, type Stuck } from "../lib/briefing";
import { ATTENTION, howText } from "../lib/landed";
import { HIDDEN_TEXT, isPrivate } from "../lib/org";
import { localDay } from "../lib/record";
import type { Project } from "../lib/types";
import { useNow } from "../lib/useNow";
import type { Note } from "../lib/watch";
import type { Work } from "../lib/work";

const SHOWN = 5;

interface Props {
  projects: Project[]; notes: Record<string, Note>; work: Work | null; useGh: boolean; hidePrivate: boolean;
  /** Folders without data: still being read, or failed. */ unread: number;
  /** The group or repository Home is filtered to. */ within?: string;
  onOpen: (path: string) => void;
}

/** What moved and what is stuck, across the projects shown on Home. */
export function Briefing(props: Props) {
  const { projects, notes } = props;
  const [days, setDays] = useState(loadDays);
  const [moved, setMoved] = useState<{ days: number; list: Moved[] } | null>(null);
  const [error, setError] = useState<string | null>(null);
  // read again when the app saved something, a branch moved, or other projects are shown: never by a timer
  const asked = JSON.stringify([askedFor(projects, notes), projects.map((p) => notes[p.path]?.recordedAt ?? 0)]);
  useEffect(() => {
    let live = true;
    api.briefing(askedFor(projects, notes), Math.floor(Date.now() / 1000) - days * 86_400).then(
      (list) => { if (live) { setMoved({ days, list }); setError(null); } },
      (e) => { if (live) setError(String(e?.message ?? e)); },
    );
    return () => { live = false; };
  }, [asked, days]); // eslint-disable-line react-hooks/exhaustive-deps
  const now = useNow();
  return (
    <>
      <WhatMoved {...props} days={days} onDays={(d) => { setDays(d); saveDays(d); }} moved={moved?.days === days ? moved.list : null} error={error} now={now} />
      <WhatIsStuck {...props} now={now} />
    </>
  );
}

export function WhatMoved({ projects, useGh, hidePrivate, unread, within, onOpen, days, onDays, moved, error, now }: Props & { days: number; onDays: (days: number) => void; /** Null while it is being read. */ moved: Moved[] | null; error: string | null; now: number }) {
  const at = useMemo(() => new Map(projects.map((p) => [p.path, p])), [projects]);
  const of = (m: Moved) => at.get(m.path);
  const list = (moved ?? []).filter(of);
  const some = list.filter((m) => m.total > 0).sort((a, b) => b.changes[0].when - a.changes[0].when);
  const gaps = list.filter((m) => m.total === 0 && movedGap(m, now, true));
  const total = some.reduce((sum, m) => sum + m.total, 0);
  const place = within ? ` in ${within}` : "";
  return (
    <section className="panel" aria-label="What moved">
      <div className="ph">
        <h2>What moved</h2>
        <label className="sort">Period: <Select value={String(days)} onChange={(e) => onDays(Number(e.target.value))}>{PERIODS.map((p) => <Select.Option key={p.days} value={String(p.days)}>{p.label}</Select.Option>)}</Select></label>
      </div>
      <p className="pnote" role="status">
        {error ? `⚠ The saved records could not be read${hidePrivate ? "" : `: ${error}`}.`
          : !moved ? "Reading the saved records…"
            : total ? `${total} ${total === 1 ? "change" : "changes"} landed${place} in ${some.length} ${some.length === 1 ? "project" : "projects"}.`
              : gaps.length || unread ? `Nothing landed${place} in what was read.` : list.length ? `Nothing landed${place} in this period.` : `No project${place} is on GitHub, so there is nothing to list.`}
      </p>
      <ul className="hrows">
        {some.map((m) => <MovedRow key={m.path} m={m} p={of(m)!} masked={hidePrivate && isPrivate(of(m)!)} now={now} onOpen={onOpen} />)}
      </ul>
      {gaps.length > 0 && (
        <details className="hmore">
          <summary>{gaps.length} {gaps.length === 1 ? "project was" : "projects were"} not read in full</summary>
          <ul className="hrows">{gaps.map((m) => <li key={m.path} className="hrow"><div className="hbody"><span className="htitle">{of(m)!.name}</span><span className="hsub">{movedGap(m, now, hidePrivate && isPrivate(of(m)!))}</span></div></li>)}</ul>
        </details>
      )}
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

export function WhatIsStuck({ projects, notes, work, useGh, hidePrivate, unread, within, onOpen, now }: Props & { now: number }) {
  const rows = stuck(projects, notes, work, !within, now);
  const gaps = stuckGaps(projects, notes, work, useGh);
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
      {rows.length === 0 && <p className="pnote">{gaps.length || unread ? `Nothing is stuck${place} in what was read.` : `Nothing is stuck${place}.`}</p>}
      {draw(rows.slice(0, SHOWN))}
      {more > 0 && <details className="hmore"><summary>{more} more</summary>{draw(rows.slice(SHOWN))}</details>}
      {gaps.map((t) => <p key={t} className="pnote small">{t}</p>)}
    </section>
  );
}
