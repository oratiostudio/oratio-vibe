import { useState } from "react";
import { Bars, type BarRow, type Tone } from "./Bars";
import { Modal } from "./Modal";
import { isPrivate, shown } from "../lib/org";
import type { Project } from "../lib/types";

export interface FlightRow {
  /** Absent for a runner job whose repository is no project here. */
  p?: Project;
  repository?: string;
  text: string; id?: string; kind: "item" | "pr" | "session" | "job";
  /** False for a session in a state the app does not know. */
  known?: boolean;
  /** A session that is still open and not at work: its last turn is over, or it was not given any. */
  idle?: boolean;
  /** A draft pull request with no branch in the project's folder, such as a cloud agent's. */
  away?: boolean;
  /** Shown when masked. A job's text has only numbers and its state. */
  hidden?: string;
}

const WORDS: Record<FlightRow["kind"], [string, string]> = { pr: ["⑂", "Draft PR"], item: ["▶", "In progress"], session: ["▶", "Session"], job: ["▶", "Runner job"] };

type Group = FlightRow["kind"] | "unknown" | "idle";
const GROUPS: { key: Group; label: string; tone: Tone }[] = [
  { key: "session", label: "Sessions working", tone: "go" }, { key: "idle", label: "Sessions finished or idle", tone: "rest" },
  { key: "unknown", label: "Sessions, state unknown", tone: "wait" },
  { key: "job", label: "Runner jobs", tone: "go" }, { key: "pr", label: "Draft pull requests", tone: "go" }, { key: "item", label: "Items in progress", tone: "go" },
];
const groupOf = (r: FlightRow): Group => (r.known === false ? "unknown" : r.idle ? "idle" : r.kind);

interface Common {
  scanning: boolean;
  /** Folders found that have no data: still being read, or failed. */
  unread: number;
  hidePrivate: boolean;
  onOpen: (path: string, itemId?: string) => void;
}

export function FlightList({ rows, hidePrivate, onOpen }: { rows: FlightRow[]; hidePrivate: boolean; onOpen: Common["onOpen"] }) {
  return (
    <ul className="hrows">
      {rows.map((r, i) => {
        const secret = !r.p || isPrivate(r.p);
        const text = r.kind === "job" || !secret || !hidePrivate ? r.text : r.hidden ?? shown({ text: r.text, private: true, rowId: null }, true);
        const name = r.p?.name ?? (hidePrivate ? "Private repository" : r.repository);
        const [glyph, word] = r.known === false ? ["?", "State unknown"] : r.idle ? ["○", "Session"] : WORDS[r.kind];
        return (
          <li key={i} className="hrow">
            <span className={`kind ${r.known === false || r.idle ? "" : "success"}`}><span aria-hidden="true">{glyph}</span> {word}</span>
            <div className="hbody">
              <span className="htitle">{text}</span>
              <span className="hsub">{name}{r.kind === "session" && r.known !== false && (r.idle ? " · finished or idle, still open" : " · working")}{r.away && " · no branch of it in this folder"}</span>
            </div>
            {r.p && <button className="act" aria-label={`Open: ${text} (${name})`} onClick={() => onOpen(r.p!.path, r.id)}>Open</button>}
          </li>
        );
      })}
    </ul>
  );
}

export function RunningNow({ rows, scanning, unread, within, hidePrivate, notes = [], onOpen }: Common & { rows: FlightRow[]; /** On what is not in the list. */ notes?: string[]; /** The group or repository Home is filtered to. */ within?: string }) {
  const of = within ? ` in ${within}` : "";
  const [open, setOpen] = useState<Group | null>(null);
  const picked = rows.filter((r) => groupOf(r) === open);
  const bars = GROUPS.flatMap((g): BarRow[] => {
    const count = rows.filter((r) => groupOf(r) === g.key).length;
    return count ? [{ key: g.key, label: g.label, opens: "Show the list", parts: [{ tone: g.tone, count, words: String(count) }] }] : [];
  });
  const title = open ? `${GROUPS.find((g) => g.key === open)!.label}: ${picked.length}` : "";
  return (
    <section className="panel running" aria-label="Being worked on now">
      <div className="ph"><h2>Running now</h2></div>
      {rows.length === 0 && <p className="pnote">{scanning ? "Reading projects…" : unread > 0 ? `Nothing in progress in what has been read${within ? ` of ${within}` : ""}.` : `Nothing is marked in progress${of}.`}</p>}
      {bars.length > 0 && <Bars label="By kind" rows={bars} onPick={(k) => setOpen(k as Group)} />}
      {open && <Modal label={title} contentKey={open} onClose={() => setOpen(null)} lead={<b>{title}</b>}>{picked.length > 0 ? <FlightList rows={picked} hidePrivate={hidePrivate} onOpen={onOpen} /> : <p className="pnote">Nothing is left in this list.</p>}</Modal>}
      {notes.map((t) => <p key={t} className="pnote small">{t}</p>)}
    </section>
  );
}
