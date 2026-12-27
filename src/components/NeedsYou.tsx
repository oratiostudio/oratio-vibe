import { useState } from "react";
import { allRead, narrowed, NEED_KINDS, needCount, needText, unaskedPulls, unreadPulls, waitingPulls, type HomeNeeds, type NeedRow } from "../lib/needs";
import { isRemote, privacyLabel, changedText } from "../lib/org";
import type { Project } from "../lib/types";
import type { RemoteState } from "../lib/useRemote";
import { unknownSessions, type Work } from "../lib/work";
import { isDesktop } from "../lib/api";
import { Bars, type BarRow, type Tone as BarTone } from "./Bars";
import { Modal } from "./Modal";

/** Projects with a bar of their own. */
const SHOWN = 8;

interface Props {
  /** What waits, already narrowed to `only`. */ needs: HomeNeeds;
  projects: Project[];
  /** Folders still being read, and folders that could not be read. */
  reading: number; failed: number;
  /** Projects shown from an earlier read, because the last one failed. */
  stale?: number;
  /** Folders that are not going to be read before a pause ends. */
  held?: number;
  /** A scan is running, also while it is still looking for folders and none is counted yet. */
  scanning?: boolean;
  /** Repositories not checked out that could not be read, or were left over the limit. */
  remoteMissed?: number;
  /** Set while repositories that are not checked out are being asked for, or when asking failed. */
  remoteState?: RemoteState;
  /** Sessions and runner jobs. Leave it out where they cannot be read. */
  work?: Work | null;
  useGh: boolean; hidePrivate: boolean;
  /** Nothing is read by itself, so what is shown can be old. */
  paused?: boolean;
  onOpen: (path: string, itemId?: string) => void;
  /**
   * Set while Home is filtered to a group or a repository: only its rows are listed and the words speak about it.
   * `missing` counts its members that are not in what was scanned or read.
   */
  only?: { name: string; paths: Set<string>; missing: number };
}

type Tone = "attention" | "accent" | "danger";
interface Kind { label: string; tone: Tone; action: string; one: string; many: string; glyph: string }

const KINDS: Record<keyof HomeNeeds, Kind> = {
  sessions: { label: "Session", tone: "attention", action: "Open", one: "session waiting for you", many: "sessions waiting for you", glyph: "✋" },
  jobs: { label: "Job", tone: "attention", action: "Open", one: "runner job that needs a decision", many: "runner jobs that need a decision", glyph: "!" },
  decisions: { label: "Decide", tone: "attention", action: "Open", one: "decision", many: "decisions", glyph: "?" },
  approvals: { label: "Approve", tone: "attention", action: "Open", one: "approval or owner action", many: "approvals and owner actions", glyph: "✋" },
  dates: { label: "Due", tone: "attention", action: "Open", one: "item overdue or due soon", many: "items overdue or due soon", glyph: "◷" },
  reviews: { label: "Review", tone: "accent", action: "Open", one: "pull request to review", many: "pull requests to review", glyph: "⑂" },
  blocked: { label: "Blocked", tone: "danger", action: "Details", one: "blocked", many: "blocked", glyph: "⛔" },
};
const countText = (k: keyof HomeNeeds, n: number) => `${n} ${n === 1 ? KINDS[k].one : KINDS[k].many}`;

/** Three colours for seven kinds: it waits for an answer, it waits for a review, or something else holds it up. */
const PARTS: { tone: BarTone; kinds: (keyof HomeNeeds)[]; word: string }[] = [
  { tone: "wait", kinds: ["sessions", "jobs", "decisions", "approvals", "dates"], word: "waiting for you" },
  { tone: "review", kinds: ["reviews"], word: "to review" },
  { tone: "stop", kinds: ["blocked"], word: "blocked" },
];
const toneOf = (k: keyof HomeNeeds) => PARTS.find((p) => p.kinds.includes(k))!.tone;
/** Rows of repositories that are no project here have a bar for each name, or one for all while names are hidden. */
const placeOf = (r: NeedRow, hide: boolean) => r.path || (r.private ? `private:${hide ? "" : r.project}` : "outside:");
const placeName = (r: NeedRow, hide: boolean) => (r.path ? r.project : r.private ? (hide ? "Private repository" : r.project || "Other repositories") : "Outside these projects");

/** One bar for each project, the longest first. */
export function needBars(n: HomeNeeds, hide: boolean): BarRow[] {
  const at = new Map<string, { label: string; rows: Record<BarTone, number> }>();
  for (const k of NEED_KINDS) for (const r of n[k]) {
    const key = placeOf(r, hide);
    const one = at.get(key) ?? { label: placeName(r, hide), rows: { wait: 0, review: 0, stop: 0, go: 0, rest: 0 } };
    one.rows[toneOf(k)]++;
    at.set(key, one);
  }
  const sum = (x: { rows: Record<BarTone, number> }) => x.rows.wait + x.rows.review + x.rows.stop;
  return [...at].sort(([, a], [, b]) => sum(b) - sum(a) || a.label.localeCompare(b.label))
    .map(([key, x]) => ({ key, label: x.label, opens: "Show the list", parts: PARTS.map((p) => ({ tone: p.tone, count: x.rows[p.tone], words: `${x.rows[p.tone]} ${p.word}` })) }));
}

function Row({ r, kind, review, hide, onOpen }: { r: NeedRow; kind: Kind; review: boolean; hide: boolean; onOpen: Props["onOpen"] }) {
  const masked = hide && r.private;
  const remote = isRemote(r);
  const text = needText(r, review, hide);
  return (
    <li className="hrow">
      <span className={`kind ${kind.tone}`}><span aria-hidden="true">{kind.glyph}</span> {kind.label}</span>
      <div className="hbody">
        <span className="htitle">{text}</span>
        <span className="hsub">{masked && !r.path ? "Private repository" : r.project}{remote && <> · remote, not checked out</>}{r.private && <> · 🔒 {privacyLabel(r.visibility)}</>}{r.priority && <> · {r.priority}</>}{!masked && r.note && <> · {r.note}</>}{r.changed !== undefined && <> · {changedText(r.changed, Date.now())}</>}</span>
        {!masked && r.file && <span className="hsub">{r.file}{r.line ? `:${r.line}` : ""}</span>}
        {r.blocks.length > 0 && <span className="hsub">Blocks {r.blocks.length}: {r.blocks.slice(0, 3).map((b) => b.project).join(", ")}{r.blocks.length > 3 ? "…" : ""}</span>}
      </div>
      {r.path && <button className="act" disabled={remote} title={remote ? "Not checked out: there is no folder to open" : undefined} aria-label={`${kind.action}: ${text} (${r.project})`} onClick={() => onOpen(r.path, r.id?.startsWith("i") ? r.id : undefined)}>{kind.action}</button>}
    </li>
  );
}

/** Every row of `needs`, under a heading for each kind when there is more than one. */
export function NeedList({ needs, hidePrivate, onOpen }: { needs: HomeNeeds; hidePrivate: boolean; onOpen: Props["onOpen"] }) {
  const kinds = NEED_KINDS.filter((k) => needs[k].length > 0);
  return (
    <>
      {kinds.map((k) => (
        <section key={k} aria-label={countText(k, needs[k].length)}>
          {kinds.length > 1 && <h3 className="hkind">{countText(k, needs[k].length)}</h3>}
          <ul className="hrows">{needs[k].map((r, i) => <Row key={i} r={r} kind={KINDS[k]} review={k === "reviews"} hide={hidePrivate} onOpen={onOpen} />)}</ul>
        </section>
      ))}
    </>
  );
}

/** The large heading. Zero is only claimed when everything was read. */
function headline(total: number, settled: boolean, complete: boolean, name?: string): string {
  const within = name ? ` in ${name}` : "";
  if (total > 0) return `${total} ${total === 1 ? "thing needs" : "things need"} you${within}${settled ? "" : " so far"}`;
  if (complete) return `Nothing needs you${within}`;
  return settled ? `Not everything${within} has been read` : `Checking what needs you${within}`;
}

type Pick = { kind: keyof HomeNeeds } | { place: string; label: string } | "all";

/** What waits for the owner, across every project: the heading, a bar for each project, and the list behind each on a click. */
export function NeedsYou({ needs: n, projects, work = null, reading, failed, stale = 0, held = 0, scanning = false, remoteMissed = 0, remoteState, useGh, paused = false, hidePrivate, onOpen, only }: Props) {
  const [pick, setPick] = useState<Pick | null>(null);
  const scoped = only ? projects.filter((p) => only.paths.has(p.path)) : projects;
  const total = needCount(n);
  const { settled, complete, unread, coming, unasked, remote, missing, unknown } = readState({ projects, work, reading, failed, stale, held, scanning, remoteMissed, remoteState, useGh, paused, only });
  const bars = needBars(n, hidePrivate);
  const notes = [
    only && scanning && !reading && <>Still scanning.</>,
    only && !scanning && missing > 0 && <>⚠ {missing} {missing === 1 ? "repository" : "repositories"} in {only.name} {missing === 1 ? "is" : "are"} not in what was read.</>,
    reading > 0 && <>Still reading {reading} {reading === 1 ? "project" : "projects"}.</>,
    failed > 0 && <>⚠ {failed} {failed === 1 ? "folder" : "folders"} could not be read.</>,
    held > 0 && <>{held} {held === 1 ? "project was" : "projects were"} not read before the pause.</>,
    stale > 0 && <>⚠ {stale} {stale === 1 ? "project" : "projects"} could not be read again, so what is shown of {stale === 1 ? "it" : "them"} is from before.</>,
    remoteState === "reading" && <>Still reading repositories that are not checked out.</>,
    remoteState === "failed" && <>⚠ Repositories that are not checked out could not be read.</>,
    unknown > 0 && <>{unknown} {unknown === 1 ? "session is in a state" : "sessions are in a state"} the app does not know, and may wait for you.</>,
    paused && <>Reading is paused, so this can be old.</>,
    !useGh && <>Pull requests are not read: GitHub PRs is off.</>,
    unread > 0 && <>⚠ Pull requests could not be read for {unread} {unread === 1 ? "project" : "projects"}.</>,
    coming > 0 && <>GitHub was not asked yet about {coming} {coming === 1 ? "project" : "projects"}.</>,
    unasked > 0 && <>Pull requests are not read yet for {unasked} {unasked === 1 ? "project" : "projects"}: scan again.</>,
    remote > 0 && <>Pull requests are not read for {remote} {remote === 1 ? "repository that is" : "repositories that are"} not checked out.</>,
    remoteMissed > 0 && <>⚠ {remoteMissed} {remoteMissed === 1 ? "repository that is" : "repositories that are"} not checked out could not be read or {remoteMissed === 1 ? "was" : "were"} left unread.</>,
  ].filter(Boolean);
  const rows = pick === null ? null : narrowed(n, (r, k) => pick === "all" || ("kind" in pick ? k === pick.kind : placeOf(r, hidePrivate) === pick.place));
  const title = !pick || !rows ? "" : pick === "all" ? `${total} ${total === 1 ? "thing needs" : "things need"} you` : "kind" in pick ? countText(pick.kind, rows[pick.kind].length) : `${pick.label}: ${needCount(rows)} ${needCount(rows) === 1 ? "thing needs" : "things need"} you`;
  return (
    <section className="panel wide" aria-label="Needs you">
      <div className="ph"><h2>Needs you, by project</h2>{total > 0 && <button type="button" className="act" onClick={() => setPick("all")}>See all {total}</button>}</div>
      {total === 0 && (
        <p className="pnote">
          {(scanning || reading) && !scoped.length ? (only ? `Reading ${only.name}…` : "Reading projects…")
            : complete ? `Nothing needs you${only ? ` in ${only.name}` : ""}: no ${isDesktop ? "waiting sessions, " : ""}open decisions, approvals, pull requests to review or blocked work.`
            : `Nothing needs you in what has been read${only ? ` of ${only.name}` : ""} so far.`}
        </p>
      )}
      {total > 0 && (
        <>
          <ul className="barkey" aria-label="What it is">
            {NEED_KINDS.filter((k) => n[k].length > 0).map((k) => <li key={k}><button type="button" className="keybtn" onClick={() => setPick({ kind: k })}><i className={`t-${toneOf(k)}`} aria-hidden="true" />{countText(k, n[k].length)}</button></li>)}
          </ul>
          <Bars label="By project" rows={bars.slice(0, SHOWN)} onPick={(place) => setPick({ place, label: bars.find((b) => b.key === place)!.label })} />
          {bars.length > SHOWN && <p className="pnote small">{bars.length - SHOWN} more {bars.length - SHOWN === 1 ? "project has" : "projects have"} something for you: see all.</p>}
        </>
      )}
      {notes.length > 0 && (
        <details className="hmore" open={!complete && total === 0 && settled}>
          <summary>{notes.length === 1 ? "1 thing" : `${notes.length} things`} to know about these numbers</summary>
          <ul className="gaps">{notes.map((t, i) => <li key={i}>{t}</li>)}</ul>
        </details>
      )}
      {rows && (
        <Modal label={title} contentKey={JSON.stringify(pick)} onClose={() => setPick(null)} lead={<b>{title}</b>}>
          {needCount(rows) > 0 ? <NeedList needs={rows} hidePrivate={hidePrivate} onOpen={onOpen} /> : <p className="pnote">Nothing is left in this list.</p>}
        </Modal>
      )}
    </section>
  );
}

type ReadProps = Omit<Props, "needs" | "hidePrivate" | "onOpen">;

/** How much was read of what could hold something for the owner. */
function readState({ projects, work = null, reading, failed, stale = 0, held = 0, scanning = false, remoteMissed = 0, remoteState, useGh, paused = false, only }: ReadProps) {
  const scoped = only ? projects.filter((p) => only.paths.has(p.path)) : projects;
  const missing = only?.missing ?? 0;
  // A selection has its own count of unread members, so other repositories that are not checked out do not hold it back.
  const waiting = only ? undefined : remoteState;
  return {
    settled: !scanning && !reading && waiting !== "reading",
    complete: allRead({ projects: scoped, scanning, missing: reading + failed + stale + held + missing + (only ? 0 : remoteMissed), useGh, paused, remote: !!waiting, work, desktop: isDesktop, paths: only?.paths }),
    unread: useGh ? unreadPulls(scoped) : 0, coming: useGh ? waitingPulls(scoped) : 0, unasked: useGh ? unaskedPulls(scoped) : 0,
    // only items and links are read for these, never pull requests
    remote: scoped.filter((p) => p.remoteOnly).length,
    missing, unknown: unknownSessions(work, only?.paths),
  };
}

export function NeedsHeading({ needs, ...props }: ReadProps & { needs: HomeNeeds }) {
  const { settled, complete } = readState(props);
  return <h1 className="lead">{headline(needCount(needs), settled, complete, props.only?.name)}</h1>;
}
