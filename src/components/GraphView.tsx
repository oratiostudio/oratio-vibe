import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { api, isDesktop } from "../lib/api";
import { followItem } from "../lib/follow";
import { given, githubNotes, leftOut, pieceView, STEPS, type Graph, type Piece, type Place } from "../lib/graph";
import { useNow } from "../lib/useNow";
import type { Note } from "../lib/watch";
import { workNotes, type Work } from "../lib/work";
import type { Project, Sel } from "../lib/types";

/** The graph and the scan it was made from: the ids in it are that scan's. */
export interface Drawn { p: Project; graph: Graph }

const PAGE = 5;

/** Five steps that stay where they are, and the work that moves over them. */
export function GraphView({ p, note, work, sel, onSel, masked }: {
  p: Project; note?: Note; work: Work | null; sel: Sel | null; onSel: (s: Sel) => void; masked: boolean;
}) {
  const [drawn, setDrawn] = useState<Drawn | null>(null);
  const [error, setError] = useState<string | null>(null);
  const now = useNow();
  const box = useRef<HTMLDivElement>(null);
  const cards = useRef(new Map<string, HTMLElement>());
  // the card with the keyboard, just before an update may move it to another step
  const held = useRef<string | null>(null);
  const look = note?.github;
  useEffect(() => {
    let current = true;
    api.graphs([given(p, look, work)]).then(
      ([graph]) => {
        if (!current) return;
        held.current = [...cards.current].find(([, el]) => el === document.activeElement)?.[0] ?? null;
        setDrawn({ p, graph });
        setError(null);
      },
      (e) => { if (current) setError(String(e?.message ?? e)); },
    );
    return () => { current = false; };
  }, [p, look, work]);
  useLayoutEffect(() => {
    const key = held.current;
    held.current = null;
    if (key === null) return;
    const el = cards.current.get(key);
    if (el !== document.activeElement) (el ?? box.current)?.focus();
  }, [drawn]);

  const notes = [...githubNotes(p, note, masked), ...workNotes(work, isDesktop, false, now), ...(drawn ? leftOut(drawn.graph) : [])];
  return (
    <div ref={box} tabIndex={-1} className="graph">
      <ul className="muted small gnotes">{notes.map((n) => <li key={n}>{n}</li>)}</ul>
      {error !== null && <p className="small" role="alert">⚠ The graph could not be made{masked ? "" : ` (${error})`}.{drawn && " What is shown is from before."}</p>}
      {!drawn ? error === null && <p className="muted">Working it out…</p>
        : <Steps drawn={drawn} sel={sel} masked={masked} cards={cards.current} onSel={(s) => onSel(s.t === "item" ? { t: "item", id: followItem(drawn.p, p, s.id) } : s)} />}
    </div>
  );
}

interface Shared { p: Project; sel: Sel | null; onSel: (s: Sel) => void; masked: boolean; cards?: Map<string, HTMLElement> }

export function Steps({ drawn: { p, graph }, ...rest }: { drawn: Drawn } & Omit<Shared, "p">) {
  const linked = graph.pieces.filter((x) => x.itemId !== null), loose = graph.pieces.filter((x) => x.itemId === null);
  return (
    <>
      <Row title="Items" empty="No item is ready, waiting for another or being worked on." pieces={linked} p={p} {...rest} />
      {loose.length > 0 && <Row title="Not linked" hint="Work that no item could be tied to by a number, an id or its words." pieces={loose} p={p} {...rest} />}
    </>
  );
}

function Row({ title, hint, empty, pieces, ...shared }: { title: string; hint?: string; empty?: string; pieces: Piece[] } & Shared) {
  const at = (place: Place | null) => pieces.filter((x) => x.place === place);
  const between = at("pullOpen"), nowhere = at(null);
  return (
    <section className="gband" aria-label={title}>
      <h2 className="h2">{title} <span className="count">{pieces.length}</span></h2>
      {hint && <p className="muted small">{hint}</p>}
      {pieces.length === 0 && <p className="muted small">{empty}</p>}
      <ol className="gsteps">
        {STEPS.map((s) => (
          <li key={s.id} className="gstep">
            <h3>{s.label} <span className="count">{at(s.id).length}</span></h3>
            {!hint && <p className="muted small">{s.what}</p>}
            <Cards pieces={at(s.id)} {...shared} />
          </li>
        ))}
        {between.length > 0 && (
          <li className="gstep gbetween">
            <h3>Pull request open, checks not known <span className="count">{between.length}</span></h3>
            <p className="muted small">Between Build and Checks</p>
            <Cards pieces={between} {...shared} />
          </li>
        )}
        {nowhere.length > 0 && (
          <li className="gstep gnowhere">
            <h3>Step not known <span className="count">{nowhere.length}</span></h3>
            <p className="muted small">Jobs that stopped, and do not say at which step</p>
            <Cards pieces={nowhere} {...shared} />
          </li>
        )}
      </ol>
    </section>
  );
}

function Cards({ pieces, ...shared }: { pieces: Piece[] } & Shared) {
  const [all, setAll] = useState(false);
  return (
    <>
      {pieces.length > 0 && <ul className="gcards">{(all ? pieces : pieces.slice(0, PAGE)).map((x) => <li key={x.key}><Card x={x} {...shared} /></li>)}</ul>}
      {!all && pieces.length > PAGE && <button type="button" className="more" onClick={() => setAll(true)}>+ {pieces.length - PAGE} more</button>}
    </>
  );
}

const isSel = (a: Sel | null, b: Sel) => JSON.stringify(a) === JSON.stringify(b);

function Card({ x, p, sel, onSel, masked, cards }: { x: Piece } & Shared) {
  const v = pieceView(p, x, masked);
  const open = v.sel;
  const keep = (el: HTMLElement | null) => { if (el) cards?.set(x.key, el); else cards?.delete(x.key); };
  const inside = (
    <>
      <span className="itext">{v.tag && <span className="idtag">{v.tag}</span>} {v.title}</span>
      {v.lines.map((l, i) => <span key={i} className="gline" data-tone={l.tone}><span aria-hidden="true">{l.glyph}</span> <span>{l.what}: {l.word}</span></span>)}
    </>
  );
  if (!open) return <div className="icard still">{inside}</div>;
  return <button ref={keep} type="button" className={`icard${isSel(sel, open) ? " on" : ""}`} data-item={open.t === "item" ? open.id : undefined} onClick={() => onSel(open)}>{inside}</button>;
}
