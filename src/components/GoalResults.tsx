import { useEffect, useState } from "react";
import { Button, TextInput } from "@primer/react";
import { api } from "../lib/api";
import { errorText, UNLOCK } from "../lib/board";
import { MAX_VALUE, type Results, type Value } from "../lib/goals";
import { HIDDEN_TEXT } from "../lib/org";
import { localDay } from "../lib/record";
import { isCut } from "../lib/tryIt";
import type { Goal, Project } from "../lib/types";

const said = (e: unknown) => String((e as Error)?.message ?? e);

export interface ResultState {
  /** null: not read yet, or it could not be read. */
  results: Results | null;
  readError: string | null;
  saveError: string | null;
  remote: boolean;
  /** A value is being saved, or what is shown is not read again yet. */
  busy: boolean;
  /** True once it is saved. */
  record: (id: string, value: string) => Promise<boolean>;
  takeBack: (id: string, seq: number) => Promise<boolean>;
}

/** The values of a project's goals, and how to add one or take one back. */
export function useResults(p: Project): ResultState {
  const [read, setRead] = useState<{ p: Project; results: Results | null; error: string | null; asked: number } | null>(null);
  const [saveError, setSaveError] = useState<string | null>(null);
  const [asked, setAsked] = useState(0);
  const [saving, setSaving] = useState(false);
  const remote = !!p.remoteOnly;
  useEffect(() => {
    if (remote) return;
    let live = true;
    api.goalResults(p).then((results) => { if (live) setRead({ p, results, error: null, asked }); }, (e) => { if (live) setRead({ p, results: null, error: said(e), asked }); });
    return () => { live = false; };
  }, [p, remote, asked]);
  const save = (act: () => Promise<void>) => {
    setSaving(true);
    setSaveError(null);
    return act().then(() => true, (e) => { setSaveError(said(e)); return false; }).finally(() => { setSaving(false); setAsked((n) => n + 1); });
  };
  return {
    results: read?.results ?? null,
    readError: read?.error ?? null,
    saveError,
    remote,
    busy: saving || !read || read.p !== p || read.asked !== asked,
    record: (id, value) => save(() => api.recordGoalResult(p, id, value)),
    takeBack: (id, seq) => save(() => api.takeBackGoalResult(p, id, seq)),
  };
}

/** What holds for all goals at once. */
export function ResultNotes({ state, masked }: { state: ResultState; masked: boolean }) {
  return (
    <>
      {masked && <p className="pnote">🔒 {UNLOCK} to read the goals, checks and values, and to record one. This hides them on this screen only.</p>}
      {state.remote && <p className="pnote">This repository is not checked out here, so no value can be recorded.</p>}
      {state.readError !== null && <p className="pnote" role="alert">Your values could not be read{!masked && `: ${errorText(state.readError, masked)}`}</p>}
      {state.saveError !== null && <p className="pnote" role="alert">It was not saved{!masked && `: ${errorText(state.saveError, masked)}`}</p>}
      {state.results?.unsure && <p className="pnote" role="note">⚠ Some of your values are not shown: the GitHub address of this project could not be read, so the app cannot tell whether they are for this repository.</p>}
    </>
  );
}

/** The latest value of one goal, the earlier ones, and the field for a new one. */
export function GoalValues({ goal, masked, state }: { goal: Goal; masked: boolean; state: ResultState }) {
  const { results, busy } = state;
  if (!results) return null;
  const [latest, ...earlier] = results.goals[goal.id] ?? [];
  const canRecord = goal.check !== null && !isCut(goal.check);
  const row = (v: Value) => (
    <>
      {masked ? HIDDEN_TEXT : v.value} <span className="muted small">recorded on {localDay(new Date(v.at))}</span>
      {v.changed && <span className="small"> ⚠ For an earlier wording of the success check.</span>}
      {" "}{!masked && <button type="button" className="linkbtn small" disabled={busy} aria-label={`Take back the value of ${goal.id}: ${v.value}`} onClick={() => void state.takeBack(goal.id, v.seq)}>Take back</button>}
    </>
  );
  return (
    <>
      {latest ? <p>Latest value: {row(latest)}</p> : <p className="muted">No value is recorded.</p>}
      {earlier.length > 0 && (
        <details>
          <summary>Earlier values ({earlier.length})</summary>
          <ul className="goalitems">{earlier.map((v) => <li key={v.seq}>{row(v)}</li>)}</ul>
        </details>
      )}
      {!canRecord && <p className="muted small">{goal.check === null ? "Write down a success check to record a value for it." : "The app does not have the whole check, so no value can be recorded for it. Shorten it, or close its bracket, in the file."}</p>}
      {canRecord && !masked && <Record key={goal.check} goal={goal.id} busy={busy} record={state.record} />}
    </>
  );
}

function Record({ goal, busy, record }: { goal: string; busy: boolean; record: ResultState["record"] }) {
  const [text, setText] = useState("");
  // counted in characters, as the app's own side does; a long paste is said, not cut
  const long = [...text.trim()].length > MAX_VALUE;
  const off = busy || long || !text.trim();
  return (
    <form className="survey-acts" onSubmit={(e) => { e.preventDefault(); if (!off) void record(goal, text).then((ok) => { if (ok) setText((now) => (now === text ? "" : now)); }); }}>
      <TextInput value={text} aria-label={`Measured value of ${goal}`} placeholder="Measured value" onChange={(e) => setText(e.target.value)} />
      <Button type="submit" disabled={off} aria-label={`Record the value of ${goal}`}>Record value</Button>
      {long && <span className="small" role="alert">⚠ A value has at most {MAX_VALUE} characters.</span>}
    </form>
  );
}
