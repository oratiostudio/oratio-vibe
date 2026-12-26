import { itemView } from "../lib/board";
import { moreText, unblocks, waitsFor } from "../lib/depends";
import type { Item, Project, Sel } from "../lib/types";

/** What an item waits for and what finishing it unblocks. Nothing when no row says so. */
export function Waiting({ p, id, masked, onSelect }: { p: Project; id: string; masked: boolean; onSelect: (s: Sel) => void }) {
  const on = waitsFor(p, id), next = unblocks(p, id);
  const link = (i: Item, note = "") => (
    <li key={i.id}><button type="button" className="linkbtn" onClick={() => onSelect({ t: "item", id: i.id })}>{itemView(i, masked).full}</button>{note && <span className="muted small"> ({note})</span>}</li>
  );
  return (
    <>
      {on.length > 0 && <section className="waiting"><h3 className="h3">Waits for</h3><ul>{on.map((i) => link(i))}</ul></section>}
      {next.length > 0 && <section className="waiting"><h3 className="h3">Finishing this unblocks</h3><ul>{next.map((x) => link(x.item, moreText(x.more)))}</ul></section>}
    </>
  );
}
