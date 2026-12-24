import { useMemo } from "react";
import { allRead, homeNeeds, needCount, unaskedPulls, unreadPulls, waitingPulls, type HomeNeeds, type NeedRow } from "../lib/needs";
import { isRemote, privacyLabel, shown } from "../lib/org";
import type { Project } from "../lib/types";
import type { RemoteState } from "../lib/useRemote";
import { unknownSessions, type Work } from "../lib/work";
import { isDesktop } from "../lib/api";

const SHOWN = 5;

interface Props {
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
  reviews: { label: "Review", tone: "accent", action: "Open", one: "pull request to review", many: "pull requests to review", glyph: "⑂" },
  blocked: { label: "Blocked", tone: "danger", action: "Details", one: "blocked", many: "blocked", glyph: "⛔" },
};
const ORDER = Object.keys(KINDS) as (keyof HomeNeeds)[];

function Row({ r, kind, review, hide, onOpen }: { r: NeedRow; kind: Kind; review: boolean; hide: boolean; onOpen: Props["onOpen"] }) {
  const masked = hide && r.private;
  const remote = isRemote(r);
  const text = review && !masked ? `${r.rowId} ${r.text}` : masked && r.hidden ? r.hidden : shown(r, hide);
  return (
    <li className="hrow">
      <span className={`kind ${kind.tone}`}><span aria-hidden="true">{kind.glyph}</span> {kind.label}</span>
      <div className="hbody">
        <span className="htitle">{text}</span>
        <span className="hsub">{masked && !r.path ? "Private repository" : r.project}{remote && <> · remote, not checked out</>}{r.private && <> · 🔒 {privacyLabel(r.visibility)}</>}{r.priority && <> · {r.priority}</>}{!masked && r.note && <> · {r.note}</>}</span>
        {!masked && r.file && <span className="hsub">{r.file}{r.line ? `:${r.line}` : ""}</span>}
        {r.blocks.length > 0 && <span className="hsub">Blocks {r.blocks.length}: {r.blocks.slice(0, 3).map((b) => b.project).join(", ")}{r.blocks.length > 3 ? "…" : ""}</span>}
      </div>
      {r.path && <button className="act" disabled={remote} title={remote ? "Not checked out: there is no folder to open" : undefined} aria-label={`${kind.action}: ${text} (${r.project})`} onClick={() => onOpen(r.path, r.id?.startsWith("i") ? r.id : undefined)}>{kind.action}</button>}
    </li>
  );
}

function Group({ kind, rows, review, hide, onOpen }: { kind: Kind; rows: NeedRow[]; review: boolean; hide: boolean; onOpen: Props["onOpen"] }) {
  if (!rows.length) return null;
  const list = (some: NeedRow[]) => <ul className="hrows">{some.map((r, i) => <Row key={i} r={r} kind={kind} review={review} hide={hide} onOpen={onOpen} />)}</ul>;
  const more = rows.length - SHOWN;
  return (
    <>
      {list(rows.slice(0, SHOWN))}
      {more > 0 && (
        <details className="hmore">
          <summary>{more} more {more === 1 ? kind.one : kind.many}</summary>
          {list(rows.slice(SHOWN))}
        </details>
      )}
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

/** What waits for the owner, across every project. Built from the scan and the list of sessions: it asks nothing of the network itself. */
export function NeedsYou({ projects, work = null, reading, failed, stale = 0, held = 0, scanning = false, remoteMissed = 0, remoteState, useGh, paused = false, hidePrivate, onOpen, only }: Props) {
  // Rows are worked out across every project, then narrowed, so what an item blocks elsewhere is still counted.
  const whole = useMemo(() => homeNeeds(projects, work), [projects, work]);
  const n = useMemo(() => {
    if (!only) return whole;
    const some = (rows: NeedRow[]) => rows.filter((r) => only.paths.has(r.path));
    return { sessions: some(whole.sessions), jobs: some(whole.jobs), decisions: some(whole.decisions), approvals: some(whole.approvals), reviews: some(whole.reviews), blocked: some(whole.blocked) };
  }, [whole, only]);
  const scoped = only ? projects.filter((p) => only.paths.has(p.path)) : projects;
  const total = needCount(n);
  const unread = useGh ? unreadPulls(scoped) : 0;
  const coming = useGh ? waitingPulls(scoped) : 0;
  const unasked = useGh ? unaskedPulls(scoped) : 0;
  // only items and links are read for these, never pull requests
  const remote = scoped.filter((p) => p.remoteOnly).length;
  const missing = only?.missing ?? 0;
  const unknown = unknownSessions(work, only?.paths);
  // A selection has its own count of unread members, so other repositories that are not checked out do not hold it back.
  const waiting = only ? undefined : remoteState;
  const complete = allRead({ projects: scoped, scanning, missing: reading + failed + stale + held + missing + (only ? 0 : remoteMissed), useGh, paused, remote: !!waiting, work, desktop: isDesktop, paths: only?.paths });
  const counts = ORDER.filter((k) => n[k].length > 0).map((k) => `${n[k].length} ${n[k].length === 1 ? KINDS[k].one : KINDS[k].many}`);
  return (
    <section aria-label="Needs you">
      <h1 className="lead">{headline(total, !scanning && !reading && waiting !== "reading", complete, only?.name)}</h1>
      <div className="panel">
        <h2 className="ph">Needs you{counts.length > 0 && <span className="phsub">{counts.join(" · ")}</span>}</h2>
        {total === 0 && (
          <p className="pnote">
            {(scanning || reading) && !scoped.length ? (only ? `Reading ${only.name}…` : "Reading projects…")
              : complete ? `Nothing needs you${only ? ` in ${only.name}` : ""}: no ${isDesktop ? "waiting sessions, " : ""}open decisions, approvals, pull requests to review or blocked work.`
              : `Nothing needs you in what has been read${only ? ` of ${only.name}` : ""} so far.`}
          </p>
        )}
        {ORDER.map((k) => <Group key={k} kind={KINDS[k]} rows={n[k]} review={k === "reviews"} hide={hidePrivate} onOpen={onOpen} />)}
      </div>
      {only && scanning && !reading && <p className="muted small">Still scanning.</p>}
      {only && !scanning && missing > 0 && <p className="muted small">⚠ {missing} {missing === 1 ? "repository" : "repositories"} in {only.name} {missing === 1 ? "is" : "are"} not in what was read.</p>}
      {reading > 0 && <p className="muted small">Still reading {reading} {reading === 1 ? "project" : "projects"}.</p>}
      {failed > 0 && <p className="muted small">⚠ {failed} {failed === 1 ? "folder" : "folders"} could not be read.</p>}
      {held > 0 && <p className="muted small">{held} {held === 1 ? "project was" : "projects were"} not read before the pause.</p>}
      {stale > 0 && <p className="muted small">⚠ {stale} {stale === 1 ? "project" : "projects"} could not be read again, so what is shown of {stale === 1 ? "it" : "them"} is from before.</p>}
      {remoteState === "reading" && <p className="muted small">Still reading repositories that are not checked out.</p>}
      {remoteState === "failed" && <p className="muted small">⚠ Repositories that are not checked out could not be read.</p>}
      {unknown > 0 && <p className="muted small">{unknown} {unknown === 1 ? "session is in a state" : "sessions are in a state"} the app does not know, and may wait for you.</p>}
      {paused && <p className="muted small">Reading is paused, so this can be old.</p>}
      {!useGh && <p className="muted small">Pull requests are not read: GitHub PRs is off.</p>}
      {unread > 0 && <p className="muted small">⚠ Pull requests could not be read for {unread} {unread === 1 ? "project" : "projects"}.</p>}
      {coming > 0 && <p className="muted small">GitHub was not asked yet about {coming} {coming === 1 ? "project" : "projects"}.</p>}
      {unasked > 0 && <p className="muted small">Pull requests are not read yet for {unasked} {unasked === 1 ? "project" : "projects"}: scan again.</p>}
      {remote > 0 && <p className="muted small">Pull requests are not read for {remote} {remote === 1 ? "repository that is" : "repositories that are"} not checked out.</p>}
      {remoteMissed > 0 && <p className="muted small">⚠ {remoteMissed} {remoteMissed === 1 ? "repository that is" : "repositories that are"} not checked out could not be read or {remoteMissed === 1 ? "was" : "were"} left unread.</p>}
    </section>
  );
}
