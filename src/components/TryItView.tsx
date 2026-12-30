import { useEffect, useState } from "react";
import { Button } from "@primer/react";
import { CopyIcon } from "@primer/octicons-react";
import { api } from "../lib/api";
import { errorText, UNLOCK } from "../lib/board";
import { followItem } from "../lib/follow";
import { HIDDEN_TEXT } from "../lib/org";
import { fixText, isCut, markOf, markText, STEP, tryGroups, type Marks, type Try, type TryGroup, type Verdict } from "../lib/tryIt";
import type { Project } from "../lib/types";
import { useCopy } from "./ui";

const said = (e: unknown) => String((e as Error)?.message ?? e);

interface Acts {
  onItem: (id: string) => void;
  /** Open Add items with this text. Only while "Edit items" is on. */ onAdd?: (items: string[]) => void;
}

/** Check, Try it: what to try for each goal and item, and the owner's pass or fail. */
export function TryItView({ p, masked, onItem, onAdd }: { p: Project; masked: boolean } & Acts) {
  // the marks go by the ids of the scan they were read with
  const [read, setRead] = useState<{ p: Project; marks: Marks | null; asked: number } | null>(null);
  const [err, setErr] = useState<string | null>(null);
  const [failed, setFailed] = useState<string | null>(null);
  const [asked, setAsked] = useState(0);
  const [saving, setSaving] = useState(false);
  // until the marks are there again, so that the next press goes by what is shown
  const busy = saving || (read !== null && read.asked !== asked);
  const remote = !!p.remoteOnly;
  useEffect(() => {
    if (remote) return;
    let live = true;
    api.tried(p).then((marks) => { if (live) { setRead({ p, marks, asked }); setErr(null); } }, (e) => { if (live) { setRead({ p, marks: null, asked }); setErr(said(e)); } });
    return () => { live = false; };
  }, [p, remote, asked]);
  const mark = (r: Try, result: Verdict | null) => {
    if (!read || busy) return;
    setSaving(true);
    setFailed(null);
    api.markTried(read.p, r.on, r.id, result).catch((e) => setFailed(said(e))).finally(() => { setSaving(false); setAsked((n) => n + 1); });
  };
  return (
    <section className="panel" aria-label="Try it">
      <div className="ph"><h2>Try it</h2></div>
      <p className="pnote">What to try is the “Done when” of an item and the success check of a goal, as the project's files say it. Try it yourself, then press Passed or Failed; press it again to take it back. Your marks are kept in the app, not in the project, and start or finish nothing. The app does not send them to a coding agent.</p>
      {remote && <p className="pnote">This repository is not checked out here, so there is nothing to try.</p>}
      {err !== null && <p className="pnote" role="alert">Your marks could not be read{!masked && `: ${errorText(err, masked)}`}</p>}
      {failed !== null && <p className="pnote" role="alert">The mark was not saved{!masked && `: ${errorText(failed, masked)}`}</p>}
      {!remote && !read && <p className="pnote" role="status">Reading…</p>}
      {!remote && read && <TryItBody p={read.p} marks={read.marks} masked={masked} busy={busy} onMark={mark} onItem={(id) => onItem(followItem(read.p, p, id))} onAdd={onAdd} />}
    </section>
  );
}

/** Without the effect that reads, so it renders in a test. `marks`: null when they could not be read. */
export function TryItBody({ p, marks, masked, busy = false, onMark, ...acts }: { p: Project; marks: Marks | null; masked: boolean; /** A mark is being saved. */ busy?: boolean; onMark: (r: Try, result: Verdict | null) => void } & Acts) {
  const groups = tryGroups(p);
  return (
    <>
      {masked && <p className="pnote">🔒 {UNLOCK} to read the checks and mark them. This hides them on this screen only.</p>}
      {marks?.unsure && <p className="pnote" role="note">⚠ Some of your marks are not shown: the GitHub address of this project could not be read, so the app cannot tell whether they are for this repository.</p>}
      {!groups.length && <p className="pnote">This project has no goals and no items yet.</p>}
      {groups.map((g) => <Group key={g.label} g={g} marks={marks} masked={masked} busy={busy} onMark={onMark} {...acts} />)}
    </>
  );
}

function Group({ g, ...rest }: { g: TryGroup; marks: Marks | null; masked: boolean; busy: boolean; onMark: (r: Try, result: Verdict | null) => void } & Acts) {
  const [most, setMost] = useState(STEP);
  const without = g.rows.filter((r) => r.check === null).length;
  return (
    <section aria-label={g.label}>
      <h3 className="pnote">{g.label} ({g.rows.length}{without > 0 && `, ${without} without a check`})</h3>
      <ul className="hrows goals">{g.rows.slice(0, most).map((r) => <Row key={r.id} r={r} {...rest} />)}</ul>
      {g.rows.length > most && <button type="button" className="more" onClick={() => setMost(most + STEP)}>Show more ({g.rows.length - most} left)</button>}
    </section>
  );
}

function Row({ r, marks, masked, busy, onMark, onItem, onAdd }: { r: Try; marks: Marks | null; masked: boolean; busy: boolean; onMark: (r: Try, result: Verdict | null) => void } & Acts) {
  const name = masked ? `${r.rowId ? `${r.rowId}: ` : ""}${HIDDEN_TEXT}` : r.on === "goal" ? `${r.id}: ${r.title}` : r.title;
  const mark = marks ? markOf(marks, r) : undefined;
  const canMark = r.check !== null && !isCut(r.check);
  return (
    <li>
      <h4>{r.on === "goal" ? name : <button type="button" className="linkbtn" onClick={() => onItem(r.id)}>{name}</button>}</h4>
      {r.check === null
        ? <p className="muted">Nothing to try: no {r.on === "goal" ? "success check" : "“Done when”"} is written down.</p>
        : <p>Try: {masked ? HIDDEN_TEXT : r.check}</p>}
      {r.check !== null && !canMark && <p className="muted small">The app does not have the whole check, so it cannot be marked. Shorten it, or close its bracket, in the file.</p>}
      {canMark && marks && <p className="small">{markText(mark)}</p>}
      {canMark && marks && !masked && (
        <div className="survey-acts">
          {(["pass", "fail"] as const).map((v) => <Button key={v} disabled={busy} aria-pressed={mark?.state === v} aria-label={`${v === "pass" ? "Passed" : "Failed"}: ${name}`} onClick={() => onMark(r, mark?.state === v ? null : v)}>{v === "pass" ? "✓ Passed" : "✕ Failed"}</Button>)}
        </div>
      )}
      {mark?.state === "fail" && !masked && <Fix text={fixText(r, mark.at)} name={name} onAdd={onAdd} />}
    </li>
  );
}

/** A fail as a new item: through Add items, or as text to copy. */
function Fix({ text, name, onAdd }: { text: string; name: string; onAdd?: (items: string[]) => void }) {
  const c = useCopy();
  if (onAdd) return <div className="survey-acts"><Button aria-label={`Add an item to fix this: ${name}`} onClick={() => onAdd([text])}>Add an item to fix this…</Button></div>;
  return (
    <>
      <p className="muted small">To fix this, add an item to the project's list. With “Edit items” on, on the Board, the app can add it for you.</p>
      <pre className="starterbox" tabIndex={0}>{text}</pre>
      <div className="survey-acts"><Button leadingVisual={CopyIcon} aria-label={`Copy the new item for: ${name}`} onClick={() => void c.copy(text, text)}>{c.done === text ? "Copied ✓" : "Copy the item"}</Button></div>
    </>
  );
}
