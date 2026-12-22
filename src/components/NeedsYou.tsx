import { useMemo } from "react";
import { homeNeeds, needCount, unaskedPulls, unreadPulls, type HomeNeeds, type NeedRow } from "../lib/needs";
import { isRemote, shown } from "../lib/org";
import type { Project } from "../lib/types";
import type { RemoteState } from "../lib/useRemote";

const SHOWN = 5;

interface Props {
  projects: Project[];
  /** Folders still being read, and folders that could not be read. */
  reading: number; failed: number;
  /** A scan is running, also while it is still looking for folders and none is counted yet. */
  scanning?: boolean;
  /** Repositories not checked out that could not be read, or were left over the limit. */
  remoteMissed?: number;
  /** Set while repositories that are not checked out are being asked for, or when asking failed. */
  remoteState?: RemoteState;
  useGh: boolean; hidePrivate: boolean;
  onOpen: (path: string, itemId?: string) => void;
}

type Tone = "attention" | "accent" | "danger";
interface Kind { label: string; tone: Tone; action: string; one: string; many: string; glyph: string }

const KINDS: Record<keyof HomeNeeds, Kind> = {
  decisions: { label: "Decide", tone: "attention", action: "Open", one: "decision", many: "decisions", glyph: "?" },
  approvals: { label: "Approve", tone: "attention", action: "Open", one: "approval or owner action", many: "approvals and owner actions", glyph: "✋" },
  reviews: { label: "Review", tone: "accent", action: "Open", one: "pull request to review", many: "pull requests to review", glyph: "⑂" },
  blocked: { label: "Blocked", tone: "danger", action: "Details", one: "blocked", many: "blocked", glyph: "⛔" },
};
const ORDER = Object.keys(KINDS) as (keyof HomeNeeds)[];

function Row({ r, kind, review, hide, onOpen }: { r: NeedRow; kind: Kind; review: boolean; hide: boolean; onOpen: Props["onOpen"] }) {
  const masked = hide && r.private;
  const remote = isRemote(r);
  const text = review && !masked ? `${r.rowId} ${r.text}` : shown(r, hide);
  return (
    <li className="hrow">
      <span className={`kind ${kind.tone}`}><span aria-hidden="true">{kind.glyph}</span> {kind.label}</span>
      <div className="hbody">
        <span className="htitle">{text}</span>
        <span className="hsub">{r.project}{remote && <> · remote, not checked out</>}{r.private && <> · 🔒 private</>}{r.priority && <> · {r.priority}</>}{!masked && r.note && <> · {r.note}</>}</span>
        {!masked && r.file && <span className="hsub">{r.file}{r.line ? `:${r.line}` : ""}</span>}
        {r.blocks.length > 0 && <span className="hsub">Blocks {r.blocks.length}: {r.blocks.slice(0, 3).map((b) => b.project).join(", ")}{r.blocks.length > 3 ? "…" : ""}</span>}
      </div>
      <button className="act" disabled={remote} title={remote ? "Not checked out: there is no folder to open" : undefined} aria-label={`${kind.action}: ${text} (${r.project})`} onClick={() => onOpen(r.path, r.id?.startsWith("i") ? r.id : undefined)}>{kind.action}</button>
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
function headline(total: number, settled: boolean, complete: boolean): string {
  if (total > 0) return `${total} ${total === 1 ? "thing needs" : "things need"} you${settled ? "" : " so far"}`;
  if (complete) return "Nothing needs you";
  return settled ? "Not everything has been read" : "Checking what needs you";
}

/** What waits for the owner, across every project. Built from the scan: it asks nothing of the network itself. */
export function NeedsYou({ projects, reading, failed, scanning = false, remoteMissed = 0, remoteState, useGh, hidePrivate, onOpen }: Props) {
  const n = useMemo(() => homeNeeds(projects), [projects]);
  const total = needCount(n);
  const unread = useGh ? unreadPulls(projects) : 0;
  const unasked = useGh ? unaskedPulls(projects) : 0;
  // only items and links are read for these, never pull requests
  const remote = projects.filter((p) => p.remoteOnly).length;
  const complete = !scanning && !reading && !failed && !unread && !unasked && !remote && !remoteMissed && !remoteState && useGh;
  const counts = ORDER.filter((k) => n[k].length > 0).map((k) => `${n[k].length} ${n[k].length === 1 ? KINDS[k].one : KINDS[k].many}`);
  return (
    <section aria-label="Needs you">
      <h1 className="lead">{headline(total, !scanning && !reading && remoteState !== "reading", complete)}</h1>
      <div className="panel">
        <h2 className="ph">Needs you{counts.length > 0 && <span className="phsub">{counts.join(" · ")}</span>}</h2>
        {total === 0 && (
          <p className="pnote">
            {(scanning || reading) && !projects.length ? "Reading projects…" : complete ? "Nothing needs you: no open decisions, approvals, pull requests to review or blocked work." : "Nothing needs you in what has been read so far."}
          </p>
        )}
        {ORDER.map((k) => <Group key={k} kind={KINDS[k]} rows={n[k]} review={k === "reviews"} hide={hidePrivate} onOpen={onOpen} />)}
      </div>
      {reading > 0 && <p className="muted small">Still reading {reading} {reading === 1 ? "project" : "projects"}.</p>}
      {failed > 0 && <p className="muted small">⚠ {failed} {failed === 1 ? "folder" : "folders"} could not be read.</p>}
      {remoteState === "reading" && <p className="muted small">Still reading repositories that are not checked out.</p>}
      {remoteState === "failed" && <p className="muted small">⚠ Repositories that are not checked out could not be read.</p>}
      {!useGh && <p className="muted small">Pull requests are not read: GitHub PRs is off.</p>}
      {unread > 0 && <p className="muted small">⚠ Pull requests could not be read for {unread} {unread === 1 ? "project" : "projects"}.</p>}
      {unasked > 0 && <p className="muted small">Pull requests are not read yet for {unasked} {unasked === 1 ? "project" : "projects"}: scan again.</p>}
      {remote > 0 && <p className="muted small">Pull requests are not read for {remote} {remote === 1 ? "repository that is" : "repositories that are"} not checked out.</p>}
      {remoteMissed > 0 && <p className="muted small">⚠ {remoteMissed} {remoteMissed === 1 ? "repository that is" : "repositories that are"} not checked out could not be read or {remoteMissed === 1 ? "was" : "were"} left unread.</p>}
    </section>
  );
}
