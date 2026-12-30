import { titleOf } from "../lib/format";
import { HIDDEN_TEXT } from "../lib/org";
import { goalRows, progressText, withoutGoal } from "../lib/goals";
import type { Item, Project } from "../lib/types";
import { GoalEdit, type Editing } from "./EditItems";
import { GoalValues, ResultNotes, useResults } from "./GoalResults";

const STATE: Record<Item["state"], string> = { done: "Done", partial: "In progress", todo: "Not started", blocked: "Blocked" };

function Items({ items, masked, onItem }: { items: Item[]; masked: boolean; onItem: (id: string) => void }) {
  return (
    <ul className="goalitems">
      {items.map((i) => <li key={i.id}><button type="button" className="linkbtn" onClick={() => onItem(i.id)}>{masked ? `${i.rowId ? `${i.rowId}: ` : ""}${HIDDEN_TEXT}` : titleOf(i)}</button> <span className="muted small">{STATE[i.state]}</span></li>)}
    </ul>
  );
}

/** What the project is for, and which items say they serve it. `edit`: while "Edit items" is on. */
export function GoalsView({ p, masked, onItem, edit }: { p: Project; masked: boolean; onItem: (id: string) => void; edit?: Editing }) {
  const rows = goalRows(p);
  const loose = withoutGoal(p);
  const unknown = p.goals?.unknown ?? [];
  const results = useResults(p);
  const nameOf = (id: string) => { const i = p.items.find((x) => x.id === id); return i?.rowId ?? (masked || !i ? "An item" : titleOf(i)); };
  return (
    <section className="panel" aria-label="Goals">
      <div className="ph"><h2>Goals</h2></div>
      <p className="pnote">Read from the project's own files. An item belongs to a goal when its text names the goal's id. The bar counts items, not results: only the success check says whether a goal is reached. The values you record against a check are kept in the app, not in the project. The app measures nothing and does not send them to a coding agent.</p>
      <ResultNotes state={results} masked={masked} />
      {!rows.length && <p className="pnote">No goals are written down. Each goal goes in <code>GOALS.md</code> with an id such as G1 and a success check. Define, Readiness, “Fill the gaps” can write the file.</p>}
      {unknown.length > 0 && <p className="pnote" role="note">⚠ {unknown.map((u) => `${nameOf(u.item)} names ${u.goal}`).join("; ")}, which is not in the list of goals.</p>}
      <ul className="hrows goals">
        {rows.map((r) => (
          <li key={r.goal.id}>
            <h3><span className="muted">{r.goal.id}</span> {masked ? HIDDEN_TEXT : r.goal.text}</h3>
            <p>Success check: {r.goal.check === null ? <span className="muted">not written down</span> : masked ? HIDDEN_TEXT : r.goal.check}</p>
            <GoalValues goal={r.goal} masked={masked} state={results} />
            {r.items.length > 0 && <progress max={r.items.length} value={r.done} aria-label={`${r.goal.id}: ${progressText(r)}`} />}
            {r.items.length ? <details><summary>{progressText(r)}</summary><Items items={r.items} masked={masked} onItem={onItem} /></details> : <p className="muted">{progressText(r)}</p>}
            {edit && !masked && <GoalEdit p={p} goal={r.goal} edit={edit} />}
          </li>
        ))}
      </ul>
      {loose.length > 0 && (
        <details className="hmore">
          <summary>{loose.length} unfinished {loose.length === 1 ? "item names" : "items name"} no goal</summary>
          <div className="pnote"><Items items={loose} masked={masked} onItem={onItem} /></div>
        </details>
      )}
    </section>
  );
}
