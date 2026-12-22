import { useMemo } from "react";
import { homeNeeds, unaskedPulls, unreadPulls, type NeedRow } from "../lib/needs";
import { isRemote, shown } from "../lib/org";
import type { Project } from "../lib/types";

const SHOWN = 5;

interface Props {
  projects: Project[];
  /** Folders still being read, and folders that could not be read. */
  reading: number; failed: number;
  /** A scan is running, also while it is still looking for folders and none is counted yet. */
  scanning?: boolean;
  /** Repositories not checked out that could not be read, or were left over the limit. */
  remoteMissed?: number;
  useGh: boolean; hidePrivate: boolean;
  onOpen: (path: string, itemId?: string) => void;
}

function Row({ r, review, hide, onOpen }: { r: NeedRow; review: boolean; hide: boolean; onOpen: Props["onOpen"] }) {
  const masked = hide && r.private;
  const remote = isRemote(r);
  const text = review && !masked ? `${r.rowId} ${r.text}` : shown(r, hide);
  return (
    <li>
      <button disabled={remote} title={remote ? "Not checked out: there is no folder to open" : undefined} onClick={() => onOpen(r.path, r.id?.startsWith("i") ? r.id : undefined)}>
        <span className="proj">{r.project}{remote && <> · remote, not checked out</>}{r.private && <> · 🔒 private</>}{r.priority && <> · {r.priority}</>}</span>
        <span className="txt">{text}</span>
        {!masked && r.file && <span className="muted small">{r.file}{r.line ? `:${r.line}` : ""}</span>}
        {!masked && r.note && <span className="muted small">{r.note}</span>}
        {r.blocks.length > 0 && <span className="small">Blocks {r.blocks.length}: {r.blocks.slice(0, 3).map((b) => b.project).join(", ")}{r.blocks.length > 3 ? "…" : ""}</span>}
      </button>
    </li>
  );
}

function Group({ glyph, title, rows, review = false, hide, onOpen }: { glyph: string; title: string; rows: NeedRow[]; review?: boolean; hide: boolean; onOpen: Props["onOpen"] }) {
  if (!rows.length) return null;
  const list = (some: NeedRow[]) => <ul className="flight">{some.map((r, i) => <Row key={i} r={r} review={review} hide={hide} onOpen={onOpen} />)}</ul>;
  return (
    <div className="band">
      <h3 className="h3"><span aria-hidden="true">{glyph}</span> <b>{rows.length}</b> {title}</h3>
      {list(rows.slice(0, SHOWN))}
      {rows.length > SHOWN && (
        <details>
          <summary className="small">{rows.length - SHOWN} more</summary>
          {list(rows.slice(SHOWN))}
        </details>
      )}
    </div>
  );
}

/** What waits for the owner, across every project. Built from the scan: it asks nothing of the network itself. */
export function NeedsYou({ projects, reading, failed, scanning = false, remoteMissed = 0, useGh, hidePrivate, onOpen }: Props) {
  const n = useMemo(() => homeNeeds(projects), [projects]);
  const total = n.decisions.length + n.approvals.length + n.reviews.length + n.blocked.length;
  const unread = useGh ? unreadPulls(projects) : 0;
  const unasked = useGh ? unaskedPulls(projects) : 0;
  // only items and links are read for these, never pull requests
  const remote = projects.filter((p) => p.remoteOnly).length;
  const complete = !scanning && !reading && !failed && !unread && !unasked && !remote && !remoteMissed && useGh;
  const group = { hide: hidePrivate, onOpen };
  return (
    <section aria-label="Needs you">
      <h2 className="h2">Needs you</h2>
      {total === 0 && (
        <div className="empty">
          {(scanning || reading) && !projects.length ? "Reading projects…" : complete ? "Nothing needs you: no open decisions, approvals, pull requests to review or blocked work." : "Nothing needs you in what has been read so far."}
        </div>
      )}
      <Group glyph="?" title="decisions" rows={n.decisions} {...group} />
      <Group glyph="✋" title="approvals and owner actions" rows={n.approvals} {...group} />
      <Group glyph="⑂" title="pull requests to review" rows={n.reviews} review {...group} />
      <Group glyph="⛔" title="blocked" rows={n.blocked} {...group} />
      {reading > 0 && <p className="muted small">Still reading {reading} {reading === 1 ? "project" : "projects"}.</p>}
      {failed > 0 && <p className="muted small">⚠ {failed} {failed === 1 ? "folder" : "folders"} could not be read.</p>}
      {!useGh && <p className="muted small">Pull requests are not read: GitHub PRs is off.</p>}
      {unread > 0 && <p className="muted small">⚠ Pull requests could not be read for {unread} {unread === 1 ? "project" : "projects"}.</p>}
      {unasked > 0 && <p className="muted small">Pull requests are not read yet for {unasked} {unasked === 1 ? "project" : "projects"}: scan again.</p>}
      {remote > 0 && <p className="muted small">Pull requests are not read for {remote} {remote === 1 ? "repository that is" : "repositories that are"} not checked out.</p>}
      {remoteMissed > 0 && <p className="muted small">⚠ {remoteMissed} {remoteMissed === 1 ? "repository that is" : "repositories that are"} not checked out could not be read or {remoteMissed === 1 ? "was" : "were"} left unread.</p>}
    </section>
  );
}
