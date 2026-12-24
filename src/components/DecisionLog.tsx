import { useState } from "react";
import { Label } from "@primer/react";
import { factsOf, logRows, STATE_WORD, type LogRow } from "../lib/decisions";
import { HIDDEN_TEXT } from "../lib/org";
import type { Project } from "../lib/types";

const FIRST = 50;

/** Rows of the log. `onOpen` is given where rows of several projects are listed together. */
export function DecisionRows({ rows, onOpen }: { rows: LogRow[]; onOpen?: (path: string) => void }) {
  const [all, setAll] = useState(false);
  const shown = all ? rows : rows.slice(0, FIRST);
  return (
    <>
      <ul className="hrows declog">
        {shown.map((r) => (
          <li key={`${r.path}:${r.e.file}:${r.e.line}`}>
            <p>
              <Label variant={r.e.state === "open" ? (r.e.kind === "risk" ? "severe" : "attention") : "secondary"}>{STATE_WORD[r.e.kind][r.e.state]}</Label>{" "}
              {onOpen && <><button type="button" className="linkbtn" onClick={() => onOpen(r.path)}>{r.project}</button>: </>}
              <b>{r.hidden ? HIDDEN_TEXT : r.e.text}</b>
            </p>
            {r.e.answer !== null && <p>{r.e.kind === "risk" ? "Mitigation" : "Answer"}: {r.hidden ? HIDDEN_TEXT : r.e.answer}</p>}
            <p className="muted small declog-facts">{factsOf(r).map((f) => <span key={f}>{f}</span>)}</p>
          </li>
        ))}
      </ul>
      {rows.length > shown.length && <button type="button" className="act" onClick={() => setAll(true)}>Show all {rows.length}</button>}
    </>
  );
}

/** The project's decisions and risks, closed ones included. */
export function DecisionLog({ p, hidePrivate }: { p: Project; hidePrivate: boolean }) {
  const rows = logRows([p], hidePrivate);
  return (
    <section className="panel" aria-label="Decisions and risks">
      <div className="ph"><h2>Decisions and risks</h2></div>
      <p className="pnote">Read from the project's own files. It holds what was written down: a decision made in a chat and never recorded is not here.</p>
      {(p.log?.length ?? 0) >= 500 && <p className="pnote" role="note">⚠ Only the first 500 rows are read.</p>}
      {rows.length ? <DecisionRows rows={rows} /> : p.remoteOnly ? (
        <p className="pnote">Nothing was read. This repository is not checked out here, so only files that its <code>.agentic/project.toml</code> lists as <code>decisions</code> or <code>risks</code> are read.</p>
      ) : (
        <p className="pnote">Nothing is written down yet. Add a <code>DECISIONS.md</code> or a <code>RISKS.md</code> with a table, for example <code>| Date | Risk | Mitigation | Owner | Status |</code>, and it shows here.</p>
      )}
    </section>
  );
}
