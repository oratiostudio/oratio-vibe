import { titleOf } from "../lib/format";
import { HIDDEN_TEXT } from "../lib/org";
import { milestones } from "../lib/planning";
import type { Item, Planned, Project } from "../lib/types";

const STATE: Record<Item["state"], string> = { done: "Done", partial: "In progress", todo: "Not started", blocked: "Blocked" };

function facts(state: Item["state"], p: Planned, masked: boolean): string {
  const date = p.due ? `due ${p.due}` : p.badDue ? `⚠ date not readable${masked ? "" : `: "${p.badDue}"`}` : null;
  return [STATE[state], date, p.owner && !masked ? p.owner : null].filter(Boolean).join(" · ");
}

/** Items by the milestone their rows name, with owners and dates as written. */
export function MilestonesView({ p, masked, onItem }: { p: Project; masked: boolean; onItem: (id: string) => void }) {
  const all = milestones(p);
  return (
    <section className="panel" aria-label="Milestones">
      <div className="ph"><h2>Milestones</h2></div>
      <p className="pnote">Owners, dates and milestones as the project's own files give them. A date is what was typed, not a forecast. Write dates as 2027-01-15.</p>
      {!all.length && <p className="pnote">No item has an owner, a date or a milestone any more.</p>}
      <ul className="hrows goals">
        {all.map((m, n) => (
          <li key={m.name ?? ""}>
            <h3>{m.name === null ? "No milestone" : masked ? `Milestone ${n + 1}` : m.name}{m.due && <span className="muted"> · last date {m.due}</span>}</h3>
            <progress max={m.rows.length} value={m.done} aria-label={`${m.done} of ${m.rows.length} done`} />
            <details>
              <summary>{m.done} of {m.rows.length} {m.rows.length === 1 ? "item" : "items"} done</summary>
              <ul className="goalitems">
                {m.rows.map(({ item, planned }) => (
                  <li key={item.id}><button type="button" className="linkbtn" onClick={() => onItem(item.id)}>{masked ? `${item.rowId ? `${item.rowId}: ` : ""}${HIDDEN_TEXT}` : titleOf(item)}</button> <span className="muted small">{facts(item.state, planned, masked)}</span></li>
                ))}
              </ul>
            </details>
          </li>
        ))}
      </ul>
    </section>
  );
}
