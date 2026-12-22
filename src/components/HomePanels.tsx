import { isPrivate, shown } from "../lib/org";
import type { Project } from "../lib/types";

export interface FlightRow { p: Project; text: string; id?: string; kind: "item" | "pr" }

interface Common {
  scanning: boolean;
  /** Folders found that have no data: still being read, or failed. */
  unread: number;
  hidePrivate: boolean;
  onOpen: (path: string, itemId?: string) => void;
}

export function RunningNow({ rows, scanning, unread, within, hidePrivate, onOpen }: Common & { rows: FlightRow[]; /** The group or repository Home is filtered to. */ within?: string }) {
  const of = within ? ` in ${within}` : "";
  return (
    <section className="panel running" aria-label="Being worked on now">
      <h2 className="ph">Running now</h2>
      {rows.length === 0 && <p className="pnote">{scanning ? "Reading projects…" : unread > 0 ? `Nothing in progress in what has been read${within ? ` of ${within}` : ""}.` : `Nothing is marked in progress${of}.`}</p>}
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
