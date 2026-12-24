import { useEffect, useMemo, useRef, useState } from "react";
import { Select } from "@primer/react";
import { api, isDesktop } from "../lib/api";
import { askedFor, loadDays, movedGap, movedText, outsideText, PERIODS, saveDays, stampOf, stuck, stuckGaps, perBin, type Moved, type Stuck, type StuckKind } from "../lib/briefing";
import { ATTENTION, howText } from "../lib/landed";
import { HIDDEN_TEXT, isPrivate } from "../lib/org";
import { localDay } from "../lib/record";
import type { Project } from "../lib/types";
import type { Note } from "../lib/watch";
import type { Work } from "../lib/work";
import { Bars, type BarRow } from "./Bars";
import { Modal } from "./Modal";
import { LandedBars } from "./TimelineCharts";

interface Props {
  projects: Project[]; notes: Record<string, Note>; work: Work | null; useGh: boolean; hidePrivate: boolean;
  /** Folders without data: still being read, or failed. */ unread: number;
  /** Repositories that are not checked out: the briefing does not cover them. */ outside: number;
  scanning: boolean;
  /** The group or repository Home is filtered to. */ within?: string;
  onOpen: (path: string) => void;
}

/** What landed in the chosen period, from the saved records of the projects shown on Home. */
export function useMoved(projects: Project[], notes: Record<string, Note>, now: number) {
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
  return { days, setDays: (d: number) => { setDays(d); saveDays(d); }, moved, asked: asked.length, error, landed };
}

interface MovedProps extends Props { days: number; onDays: (days: number) => void; moved: Moved[]; /** Projects the records were asked for. More than `moved`: some are being read. */ asked: number; error: string | null; now: number }

export function WhatMoved({ projects, useGh, hidePrivate, scanning, unread, outside, within, onOpen, days, onDays, moved, asked, error, now }: MovedProps) {
  const at = useMemo(() => new Map(projects.map((p) => [p.path, p])), [projects]);
  const of = (m: Moved) => at.get(m.path);
  const list = moved.filter(of);
  const some = list.filter((m) => m.total > 0).sort((a, b) => b.changes[0].when - a.changes[0].when);
  const gaps = list.filter((m) => movedGap(m, now, true));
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
  const [open, setOpen] = useState(false);
  const bins = perBin(some.flatMap((m) => m.times ?? []), days, now);
  const charted = bins.some((b) => b.count > 0);
  return (
    <section className="panel wide" aria-label="What moved">
      <div className="ph">
        <h2>What moved</h2>
        <span className="lead-acts"><label className="sort">Period: <Select value={String(days)} onChange={(e) => onDays(Number(e.target.value))}>{PERIODS.map((p) => <Select.Option key={p.days} value={String(p.days)}>{p.label}</Select.Option>)}</Select></label>{total > 0 && <button type="button" className="act" onClick={() => setOpen(true)}>See changes</button>}</span>
      </div>
      <p className="pnote" role="status">{said()}</p>
      {charted && <div className="chartbox"><LandedBars name="Changes that landed" bins={bins} /></div>}
      {open && (
        <Modal label="What moved" contentKey={String(days)} onClose={() => setOpen(false)} lead={<b>{said()}</b>}>
          <MovedList moved={some} projects={projects} hidePrivate={hidePrivate} now={now} onOpen={onOpen} />
        </Modal>
      )}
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

export function MovedList({ moved, projects, hidePrivate, now, onOpen }: { moved: Moved[]; projects: Project[]; hidePrivate: boolean; now: number; onOpen: Props["onOpen"] }) {
  return (
    <ul className="hrows">
      {moved.map((m) => {
        const p = projects.find((x) => x.path === m.path);
        return p && <MovedRow key={m.path} m={m} p={p} masked={hidePrivate && isPrivate(p)} now={now} onOpen={onOpen} />;
      })}
    </ul>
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

export function StuckList({ rows, hidePrivate, onOpen }: { rows: Stuck[]; hidePrivate: boolean; onOpen: Props["onOpen"] }) {
  return (
    <ul className="hrows">
      {rows.map((r, i) => {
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
}

const REASONS: Record<StuckKind, { label: string; tone: "stop" | "wait" }> = {
  checks: { label: "Failed checks", tone: "stop" }, job: { label: "Stopped runner jobs", tone: "stop" },
  pull: { label: "Quiet pull requests", tone: "wait" }, work: { label: "Quiet projects", tone: "wait" },
};

export function WhatIsStuck({ projects, notes, work, useGh, hidePrivate, scanning, unread, outside, within, onOpen, landed, now }: Props & { landed?: Record<string, number | null | undefined>; now: number }) {
  const rows = stuck(projects, notes, work, !within, now, landed);
  const gaps = [...stuckGaps(projects, notes, work, useGh, isDesktop), ...(outside ? [outsideText(outside)] : [])];
  const place = within ? ` in ${within}` : "";
  const [open, setOpen] = useState<StuckKind | null>(null);
  const picked = rows.filter((r) => r.kind === open);
  const bars = (Object.keys(REASONS) as StuckKind[]).flatMap((kind): BarRow[] => {
    const count = rows.filter((r) => r.kind === kind).length;
    return count ? [{ key: kind, label: REASONS[kind].label, opens: "Show the list", parts: [{ tone: REASONS[kind].tone, count, words: String(count) }] }] : [];
  });
  return (
    <section className="panel" aria-label="What is stuck">
      <div className="ph"><h2>What is stuck</h2></div>
      {rows.length === 0 && <p className="pnote">{scanning ? "Reading projects…" : gaps.length || unread ? `Nothing is stuck${place} in what was read.` : `Nothing is stuck${place}.`}</p>}
      {bars.length > 0 && <Bars label="By reason" rows={bars} onPick={(k) => setOpen(k as StuckKind)} />}
      {open && <Modal label={REASONS[open].label} contentKey={open} onClose={() => setOpen(null)} lead={<b>{REASONS[open].label}: {picked.length}</b>}>{picked.length > 0 ? <StuckList rows={picked} hidePrivate={hidePrivate} onOpen={onOpen} /> : <p className="pnote">Nothing is left in this list.</p>}</Modal>}
      {gaps.map((t) => <p key={t} className="pnote small">{t}</p>)}
    </section>
  );
}
