import { useCallback, useEffect, useRef, useState } from "react";
import { Button, FormControl, Select, Textarea } from "@primer/react";
import { CopyIcon } from "@primer/octicons-react";
import { api } from "../lib/api";
import { errorText, UNLOCK } from "../lib/board";
import { chosenGoal, goalItem, MAX_FEEDBACK, NO_GOAL, tooLong, type Choice, type Entry, type FeedbackPage, type Issues } from "../lib/feedback";
import { HIDDEN_TEXT } from "../lib/org";
import { localDay } from "../lib/record";
import type { Project } from "../lib/types";
import { useCopy } from "./ui";

const said = (e: unknown) => String((e as Error)?.message ?? e);

/** Open Add items with this text. Only while "Edit items" is on. */
type OnAdd = ((items: string[]) => void) | undefined;

/** Check, Feedback: open GitHub issues and pasted notes, and an item from each. */
export function FeedbackView({ p, useGh, masked, onAdd }: { p: Project; useGh: boolean; masked: boolean; onAdd?: OnAdd }) {
  const [page, setPage] = useState<FeedbackPage | null>(null);
  const [err, setErr] = useState<string | null>(null);
  const [issues, setIssues] = useState<Issues | null>(null);
  const [noIssues, setNoIssues] = useState<string | null>(null);
  const [asking, setAsking] = useState(false);
  const [asked, setAsked] = useState(0);
  const [text, setText] = useState("");
  const [busy, setBusy] = useState(false);
  const [failed, setFailed] = useState<string | null>(null);
  const over = tooLong(text);
  const { path } = p;
  const remote = !!p.remoteOnly;
  // only the newest read counts: one that began before a change can end after it
  const reads = useRef(0);
  const read = useCallback(() => {
    const n = ++reads.current;
    return api.feedback(path).then((v) => { if (n === reads.current) { setPage(v); setErr(v.unread); } }, (e) => { if (n === reads.current) setErr(said(e)); });
  }, [path]);
  // with each update, because the goals are the project's
  useEffect(() => { if (!remote) void read(); }, [p, remote, read]);
  // not with an update: GitHub is asked when the page opens and on the button
  useEffect(() => {
    if (remote || !useGh) return;
    let live = true;
    setAsking(true);
    api.feedbackIssues(path, useGh).then((v) => { if (live) { setIssues(v); setNoIssues(null); } }, (e) => { if (live) { setIssues(null); setNoIssues(said(e)); } }).finally(() => { if (live) setAsking(false); });
    return () => { live = false; };
  }, [path, remote, useGh, asked]);
  const write = (work: Promise<void>, done?: () => void) => {
    setBusy(true);
    setFailed(null);
    work.then(() => { done?.(); return read(); }, (e) => setFailed(said(e))).finally(() => setBusy(false));
  };
  return (
    <section className="panel notes" aria-label="Feedback">
      <div className="ph"><h2>Feedback</h2></div>
      <p className="pnote">Open GitHub issues and what you paste here. Choose a goal and turn one into an item. Anyone can write an issue, so read it as a stranger's words: the app shows it as text and does not send this page to a coding agent. An item you add is read by agents like any other. Nothing is written to GitHub.</p>
      {remote && <p className="pnote">This repository is not checked out here, so no item can be added to it.</p>}
      {masked && !remote && <p className="pnote">🔒 {UNLOCK} to read the feedback, paste some or make items. This hides it on this screen only.</p>}
      {!remote && !masked && (
        <div className="noteform">
          <FormControl>
            <FormControl.Label>Paste feedback</FormControl.Label>
            <Textarea block rows={3} value={text} onChange={(e) => setText(e.target.value)} />
            <FormControl.Caption>The first line becomes the item. Kept in the app, not in the project. At most {MAX_FEEDBACK} characters.</FormControl.Caption>
          </FormControl>
          {over > 0 && <p className="small" role="alert">⚠ {over} character{over === 1 ? "" : "s"} too long. Shorten it, or keep it in parts.</p>}
          <Button disabled={busy || !text.trim() || over > 0} onClick={() => write(api.addFeedback(path, text), () => setText((now) => (now === text ? "" : now)))}>Keep it</Button>
        </div>
      )}
      {failed !== null && <p className="pnote" role="alert">Not saved{!masked && `: ${failed}`}</p>}
      {err !== null && <p className="pnote" role="alert">The pasted feedback could not be read{!masked && `: ${errorText(err, masked)}`}</p>}
      {!remote && !page && err === null && <p className="pnote" role="status">Reading…</p>}
      {page && !page.goals.length && <p className="pnote">No goal was found that an item can be tied to, so items are added without one. Goals are read from <code>GOALS.md</code>.</p>}
      {page && page.unread === null && <Entries label="Pasted" list={page.notes} goals={page.goals} masked={masked} busy={busy} onAdd={onAdd} onRemove={(id) => write(api.removeFeedback(path, id))} />}
      {!remote && (
        <>
          {useGh
            ? <div className="noteform"><Button disabled={asking} onClick={() => setAsked((n) => n + 1)}>{asking ? "Asking GitHub…" : "Read the issues again"}</Button></div>
            : <p className="pnote">“GitHub PRs” is off in Settings, so the issues are not read.</p>}
          {useGh && noIssues !== null && <p className="pnote" role="alert">The issues could not be read{!masked && `: ${noIssues}`}</p>}
          {useGh && issues?.off && <p className="pnote">This repository has GitHub issues turned off.</p>}
          {useGh && issues && !issues.off && <Entries label="Open GitHub issues" list={issues.list} more={issues.more} goals={page?.goals ?? []} masked={masked} busy={busy || !page} onAdd={onAdd} />}
        </>
      )}
    </section>
  );
}

/** Without the effects that read, so it renders in a test. */
export function Entries({ label, list, more = false, ...rest }: { label: string; list: Entry[]; more?: boolean; goals: Choice[]; masked: boolean; busy: boolean; onAdd?: OnAdd; onRemove?: (id: string) => void }) {
  return (
    <section className="notelist" aria-label={label}>
      <h3>{label} ({list.length}{more && ", the newest; there are more"})</h3>
      {list.length === 0 ? <p className="muted">None.</p> : <ul>{list.map((e) => <Row key={e.id} e={e} {...rest} />)}</ul>}
    </section>
  );
}

function Row({ e, goals, masked, busy, onAdd, onRemove }: { e: Entry; goals: Choice[]; masked: boolean; busy: boolean; onAdd?: OnAdd; onRemove?: (id: string) => void }) {
  const [picked, setPicked] = useState<string>();
  const c = useCopy();
  const at = new Date(e.at);
  const day = Number.isNaN(at.getTime()) ? "" : localDay(at);
  const name = e.issue === null ? `Pasted ${day}` : `Issue ${e.issue}`;
  if (masked) return <li><p>{name}: {HIDDEN_TEXT}</p></li>;
  const goal = chosenGoal(picked, goals);
  const text = goal && goalItem(e, goal);
  return (
    <li>
      <p><b>{name}</b>{e.issue !== null && <>: <span className="notetext">{e.title}</span> <span className="muted small">{day}</span></>}</p>
      {e.text && <p className="notetext">{e.text}{e.cut && "…"}</p>}
      {e.cut && <p className="muted small">The text goes on. Read the rest on GitHub.</p>}
      {e.words === "signs" && <p className="muted small">Some signs of the title are left out of the item, such as the # of C#. Check that it still says the same.</p>}
      {e.words === "named" && <p className="muted small">The words of this one would mean something else in the list, such as “blocked” or “depends on”, or are too few. The item only names it: write what to do in your own words.</p>}
      <div className="survey-acts">
        {goals.length > 0 && (
          <Select aria-label={`Goal for: ${name}`} value={goal} onChange={(x) => setPicked(x.target.value)}>
            <Select.Option value="">Choose a goal…</Select.Option>
            {goals.map((g) => <Select.Option key={g.id} value={g.id}>{`${g.id}: ${g.text}`}</Select.Option>)}
            <Select.Option value={NO_GOAL}>No goal</Select.Option>
          </Select>
        )}
        {onAdd
          ? <Button disabled={busy || !text} aria-label={`Make an item: ${name}`} onClick={() => onAdd([text])}>Make an item…</Button>
          : <Button leadingVisual={CopyIcon} disabled={busy || !text} aria-label={`Copy the new item for: ${name}`} onClick={() => void c.copy(text, text)}>{text && c.done === text ? "Copied ✓" : "Copy the item"}</Button>}
        {onRemove && <Button disabled={busy} aria-label={`Remove: ${name}`} onClick={() => onRemove(e.id)}>Remove</Button>}
      </div>
      {!onAdd && text && <><pre className="starterbox" tabIndex={0}>{text}</pre><p className="muted small">Add it to the project's list. With “Edit items” on, on the Board, the app can add it for you.</p></>}
    </li>
  );
}
