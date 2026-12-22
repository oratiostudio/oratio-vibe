import { isPrivate, shown } from "../lib/org";
import { activityScore } from "../lib/format";
import type { Project } from "../lib/types";

/** Rows of "Projects" before the rest is left to the full list lower on Home. */
const LISTED = 6;

export interface FlightRow { p: Project; text: string; id?: string; kind: "item" | "pr" }

interface Common {
  scanning: boolean;
  /** Folders found that have no data: still being read, or failed. */
  unread: number;
  hidePrivate: boolean;
  onOpen: (path: string, itemId?: string) => void;
}

export function RunningNow({ rows, scanning, unread, hidePrivate, onOpen }: Common & { rows: FlightRow[] }) {
  return (
    <section className="panel running" aria-label="Being worked on now">
      <h2 className="ph">Running now</h2>
      {rows.length === 0 && <p className="pnote">{scanning ? "Reading projects…" : unread > 0 ? "Nothing in progress in what has been read." : "Nothing is marked in progress."}</p>}
      <ul className="hrows">
        {rows.map((r, i) => {
          const text = shown({ text: r.text, private: isPrivate(r.p), rowId: null }, hidePrivate);
          return (
            <li key={i} className="hrow">
              <span className="kind success">{r.kind === "pr" ? <><span aria-hidden="true">⑂</span> Draft PR</> : <><span aria-hidden="true">▶</span> In progress</>}</span>
              <div className="hbody">
                <span className="htitle">{text}</span>
                <span className="hsub">{r.p.name}</span>
              </div>
              <button className="act" aria-label={`Open: ${text} (${r.p.name})`} onClick={() => onOpen(r.p.path, r.id)}>Open</button>
            </li>
          );
        })}
      </ul>
    </section>
  );
}

/** One line on where a project stands. The next item's text is masked like any other item text. */
export function projectStatus(p: Project, hidePrivate: boolean): string {
  if (!p.items.length) return "No task list";
  if (p.counts.blocked > 0) return `${p.counts.blocked} blocked`;
  if (p.counts.partial > 0) return `${p.counts.partial} in progress`;
  const next = p.items.find((i) => i.state === "todo");
  return next ? `Next: ${shown({ text: next.text, private: isPrivate(p), rowId: next.rowId }, hidePrivate)}` : "All done";
}

export function ProjectList({ projects, scanning, unread, hidePrivate, onOpen }: Common & { projects: Project[] }) {
  const sorted = [...projects].sort((a, b) => activityScore(b) - activityScore(a) || a.name.localeCompare(b.name));
  const more = sorted.length - LISTED;
  return (
    <section className="panel projlist" aria-label="Projects">
      <h2 className="ph">Projects</h2>
      {sorted.slice(0, LISTED).map((p) => (
        <button key={p.path} className="projrow" onClick={() => onOpen(p.path)}>
          <span className="projtop"><span>{p.name}</span><span>{p.items.length ? `${p.percent}%` : "—"}</span></span>
          <span className="meter" aria-hidden="true"><i style={{ width: `${p.items.length ? p.percent : 0}%` }} /></span>
          <span className="hsub">{projectStatus(p, hidePrivate)}</span>
        </button>
      ))}
      {more > 0 && <p className="pnote">{more} more in the full list below.</p>}
      {unread > 0 && <p className="pnote">{scanning ? `Reading ${unread} more…` : `${unread} could not be read.`}</p>}
    </section>
  );
}
