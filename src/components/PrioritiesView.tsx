import { STATE_META, titleOf } from "../lib/format";
import { HIDDEN_TEXT } from "../lib/org";
import { hasCut, isRow, priorityOf, RELEASE, releaseOf, releases } from "../lib/priorities";
import type { Item, Project } from "../lib/types";

const None = () => <span className="muted">—</span>;

/** Each open item with its goal, value and effort, above and below the cut line of the first release. */
export function PrioritiesView({ p, masked, onItem }: { p: Project; masked: boolean; onItem: (id: string) => void }) {
  const groups = releases(p);
  return (
    <section className="panel" aria-label="Priorities">
      <div className="ph"><h2>Priorities and first version</h2></div>
      <p className="pnote">
        Read from the project's own files: <code>(goal: G1)</code>, <code>(value: high)</code> and <code>(effort: small)</code> at the end of an item, or columns named Goal, Value and Effort.
        Value is high, medium or low; effort is small, medium or large. The app orders nothing by them.
      </p>
      {!hasCut(p) && <p className="pnote" role="note">⚠ No cut line for the first release. Put <code>{"<!-- cut line: first release -->"}</code> on a line of its own between two items of a list, or a row <code>| Cut line: first release |</code> in a table. What stands above it is in the first release.</p>}
      {!groups.length && <p className="pnote">No open items in the project's files.</p>}
      {groups.map(({ release, items }) => (
        <div key={release} className="prios">
          <h3>{RELEASE[release]} <span className="muted">({items.length})</span></h3>
          <table>
            <thead><tr><th scope="col">Item</th><th scope="col">Goal</th><th scope="col">Value</th><th scope="col">Effort</th><th scope="col">Missing</th></tr></thead>
            <tbody>
              {items.map((i) => {
                const f = priorityOf(p, i, masked);
                return (
                  <tr key={i.id}>
                    <th scope="row"><button type="button" className="linkbtn" onClick={() => onItem(i.id)}>{masked ? `${i.rowId ? `${i.rowId}: ` : ""}${HIDDEN_TEXT}` : titleOf(i)}</button> <span className="muted small">{STATE_META[i.state].label}</span></th>
                    <td>{f.goal ?? <None />}</td><td>{f.value ?? <None />}</td><td>{f.effort ?? <None />}</td>
                    <td>{f.missing.length ? f.missing.join(", ") : <None />}</td>
                  </tr>
                );
              })}
            </tbody>
          </table>
        </div>
      ))}
    </section>
  );
}

/** The same for one item, on its page. */
export function ItemPriority({ p, it, masked }: { p: Project; it: Item; masked: boolean }) {
  if (!isRow(it)) return null;
  const f = priorityOf(p, it, masked);
  const said = [f.goal && `Goal ${f.goal}`, f.value && `value ${f.value}`, f.effort && `effort ${f.effort}`].filter(Boolean).join(" · ");
  return (
    <section>
      <h3>Priority</h3>
      {said && <p>{said}</p>}
      {f.missing.length > 0 && <p className="muted small">Missing: {f.missing.join(", ")}</p>}
      <p className="muted small">{releaseOf(p, it) === "unsaid" ? "Its file has no cut line for the first release" : RELEASE[releaseOf(p, it)]}</p>
    </section>
  );
}
