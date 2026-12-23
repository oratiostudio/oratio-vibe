import { isPrivate, shown } from "../lib/org";
import type { Project } from "../lib/types";

export interface FlightRow {
  /** Absent for a runner job whose repository is no project here. */
  p?: Project;
  repository?: string;
  text: string; id?: string; kind: "item" | "pr" | "session" | "job";
  /** False for a session in a state the app does not know. */
  known?: boolean;
  /** Shown when masked. A job's text has only numbers and its state. */
  hidden?: string;
}

const WORDS: Record<FlightRow["kind"], [string, string]> = { pr: ["⑂", "Draft PR"], item: ["▶", "In progress"], session: ["▶", "Session"], job: ["▶", "Runner job"] };

interface Common {
  scanning: boolean;
  /** Folders found that have no data: still being read, or failed. */
  unread: number;
  hidePrivate: boolean;
  onOpen: (path: string, itemId?: string) => void;
}

export function RunningNow({ rows, scanning, unread, within, hidePrivate, notes = [], onOpen }: Common & { rows: FlightRow[]; /** On what is not in the list. */ notes?: string[]; /** The group or repository Home is filtered to. */ within?: string }) {
  const of = within ? ` in ${within}` : "";
  return (
    <section className="panel running" aria-label="Being worked on now">
      <h2 className="ph">Running now</h2>
      {rows.length === 0 && <p className="pnote">{scanning ? "Reading projects…" : unread > 0 ? `Nothing in progress in what has been read${within ? ` of ${within}` : ""}.` : `Nothing is marked in progress${of}.`}</p>}
      <ul className="hrows">
        {rows.map((r, i) => {
          const secret = !r.p || isPrivate(r.p);
          const text = r.kind === "job" || !secret || !hidePrivate ? r.text : r.hidden ?? shown({ text: r.text, private: true, rowId: null }, true);
          const name = r.p?.name ?? (hidePrivate ? "Private repository" : r.repository);
          const [glyph, word] = r.known === false ? ["?", "State unknown"] : WORDS[r.kind];
          return (
            <li key={i} className="hrow">
              <span className={`kind ${r.known === false ? "" : "success"}`}><span aria-hidden="true">{glyph}</span> {word}</span>
              <div className="hbody">
                <span className="htitle">{text}</span>
                <span className="hsub">{name}{r.kind === "session" && r.known !== false && " · working"}</span>
              </div>
              {r.p && <button className="act" aria-label={`Open: ${text} (${name})`} onClick={() => onOpen(r.p!.path, r.id)}>Open</button>}
            </li>
          );
        })}
      </ul>
      {notes.map((t) => <p key={t} className="pnote small">{t}</p>)}
    </section>
  );
}
