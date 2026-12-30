import { Button, Flash, Select } from "@primer/react";
import { useCallback, useEffect, useRef, useState } from "react";
import { api, isDesktop } from "../lib/api";
import { checkedLines, firstPlace, HOLD, isHeld, itemLines, itemsProblem, MAX_ITEM_TEXT, MAX_SECTION, MAX_WORDS, placeKeys, placeText, savedText, waitingLines, wordsProblem, type AddItemsInfo, type Before, type Change, type Edit, type Gate, type ItemRow, type SavedEdit, type WordPart } from "../lib/editItems";
import { STATE_META } from "../lib/format";
import { MAX_ANSWER } from "../lib/survey";
import type { DecisionEntry, Item, Project, State } from "../lib/types";
import { Modal } from "./Modal";

const message = (e: unknown) => String((e as Error)?.message ?? e);

/** The "Edit items" switch of one project. */
export interface Editing { on: boolean; set: (on: boolean) => Promise<void>; error: string | null; useGh: boolean; /** A save that failed after its form was closed. */ lost: string | null; setLost: (why: string | null) => void; /** A file was changed: read the project again. */ onSaved: () => void }

export function useEditing(path: string, useGh: boolean, onSaved: () => void): Editing {
  const [on, setOn] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [lost, setLost] = useState<string | null>(null);
  useEffect(() => {
    let live = true;
    setOn(false); setError(null); setLost(null);
    api.editItems(path).then((v) => { if (live) setOn(v); }, (e) => { if (live) setError(message(e)); });
    return () => { live = false; };
  }, [path]);
  const set = useCallback(async (v: boolean) => {
    setError(null);
    try { await api.setEditItems(path, v); setOn(v); } catch (e) { setError(message(e)); }
  }, [path]);
  return { on, set, error, useGh, lost, setLost, onSaved };
}

export function EditSwitch({ name, edit }: { name: string; edit: Pick<Editing, "on" | "set" | "error"> }) {
  return (
    <>
      <label className="ai-switch"><input type="checkbox" checked={edit.on} disabled={!isDesktop} onChange={(e) => void edit.set(e.target.checked)} /> <span><b>Edit items</b><span className="hsub">Lets you change and add items of {name} here, and change its goals and what it will not do. You see every change to a file before it is saved, and nothing is committed or sent to GitHub.</span></span></label>
      {edit.error && <Flash variant="danger"><span role="alert">{edit.error}</span></Flash>}
    </>
  );
}

/** The lines that would be taken out and added, with those around them. */
export function ChangePreview({ change, focus }: { change: Change; /** Move the keyboard to it when it comes. */ focus?: boolean }) {
  const box = useRef<HTMLDivElement>(null);
  useEffect(() => { if (focus) box.current?.focus(); }, [focus, change.digest]);
  const line = (sign: string, word: string, texts: string[], cls: string) => texts.map((t, n) => (
    <div key={`${cls}${n}`} className={`cline ${cls}`}><span aria-hidden="true">{sign}</span>{word && <span className="sr">{word}: </span>}<code>{t || " "}</code></div>
  ));
  return (
    <figure className="cprev">
      <figcaption><b>{change.file}</b>, line {change.line}</figcaption>
      <div className="cbox" ref={box} tabIndex={0} role="group" aria-label="The change">
        {line(" ", "", change.above, "stay")}{line("−", "Taken out", change.removed, "out")}{line("+", "Added", change.added, "in")}{line(" ", "", change.below, "stay later")}
      </div>
    </figure>
  );
}

/** Preview, then save. One change at a time. */
function useChange(project: string, edit: Editing, onDone?: (s: SavedEdit) => void) {
  const [plan, setPlan] = useState<{ edit: Edit; change: Change } | null>(null);
  const [saved, setSaved] = useState<SavedEdit | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState<"" | "show" | "save">("");
  /** How often saving ended, well or not: the button that was pressed is gone then. */
  const [ended, setEnded] = useState(0);
  // only the newest choice counts
  const asked = useRef(0);
  useEffect(() => () => { asked.current = -1; }, []);
  const run = async (what: "show" | "save", f: (mine: () => boolean) => Promise<void>) => {
    const n = ++asked.current, mine = () => asked.current === n;
    setBusy(what); setError(null); setSaved(null);
    try { await f(mine); } catch (e) { if (mine()) { setPlan(null); setError(message(e)); } else if (what === "save") edit.setLost(message(e)); } finally { if (mine()) { setBusy(""); if (what === "save") setEnded((x) => x + 1); } }
  };
  return {
    plan, saved, error, ended, busy: busy !== "", saving: busy === "save",
    show: (e: Edit) => run("show", async (mine) => { const change = await api.previewItemEdit(project, e); if (mine()) setPlan({ edit: e, change }); }),
    save: () => plan && !busy && run("save", async (mine) => {
      const s = await api.saveItemEdit(project, plan.edit, plan.change.digest, edit.useGh);
      // also when the dialog was closed meanwhile: the file is another one now
      edit.onSaved();
      if (mine()) { setPlan(null); setSaved(s); onDone?.(s); }
    }),
    // a save that is running goes on, and what comes of it is shown
    drop: () => { if (busy === "save") return; asked.current++; setPlan(null); setError(null); setBusy(""); },
  };
}
type Changing = ReturnType<typeof useChange>;

export function SavedNote({ saved }: { saved: SavedEdit }) {
  return <Flash variant={saved.notNoted ? "warning" : "success"}><span role="status">{savedText(saved)}{saved.notNoted && ` The saved record has no line about it: ${saved.notNoted}`}</span></Flash>;
}

function Confirm({ c, focus, onCancel }: { c: Changing; focus?: boolean; onCancel?: () => void }) {
  return (
    <>
      {c.plan && <ChangePreview change={c.plan.change} focus={focus} />}
      {c.plan && <div className="survey-acts"><Button variant="primary" disabled={c.busy} onClick={() => void c.save()}>{c.saving ? "Saving…" : "Save the change"}</Button><Button disabled={c.busy} onClick={() => { c.drop(); onCancel?.(); }}>Cancel</Button></div>}
      {c.error && <Flash variant="danger"><span role="alert">{c.error}</span></Flash>}
      {c.saved && <SavedNote saved={c.saved} />}
    </>
  );
}

const STATES: State[] = ["todo", "partial", "done", "blocked"];
/** The board's name for it, and what it means. */
const stateText = (s: State) => STATE_META[s].label + (s === "todo" ? " (not started)" : s === "partial" ? " (in progress)" : "");

/** The state and priority of one item, on its page. */
export function ItemEdit({ p, it, edit }: { p: Project; it: Item; edit: Editing }) {
  const [row, setRow] = useState<ItemRow | null>(null);
  const [why, setWhy] = useState<string | null>(null);
  const c = useChange(p.path, edit);
  const box = useRef<HTMLElement>(null);
  useEffect(() => {
    let live = true;
    setWhy(null);
    api.itemRow(p.path, it).then((r) => { if (live) setRow(r); }, (e) => { if (live) { setRow(null); setWhy(message(e)); } });
    return () => { live = false; };
  }, [p, it.file, it.line, it.hash, it.state, c.ended]); // eslint-disable-line react-hooks/exhaustive-deps
  // the button that saved is gone
  useEffect(() => { if (c.ended) box.current?.focus(); }, [c.ended]);
  const at = { file: it.file, line: it.line, hash: it.hash };
  return (
    <section className="iedit" aria-label="Change this item" ref={box} tabIndex={-1}>
      <h3>Change this item</h3>
      {why && !c.saved && <p className="muted small">{why}</p>}
      {row && <ItemChoices row={row} chosen={c.plan?.edit} busy={c.saving} onState={(to) => void c.show({ type: "state", ...at, to })} onPriority={(to) => void c.show({ type: "priority", ...at, to })} onKeep={c.drop} />}
      <p className="sr" role="status">{c.plan ? "The change is shown below. It is not saved yet." : ""}</p>
      <Confirm c={c} onCancel={() => box.current?.focus()} />
      {(["text", "check"] as const).map((part) => (
        <ChangeWords key={part} project={p.path} edit={edit} {...ITEM_WORDS[part]} off={row?.[part] === null} wait={!row}
          read={async () => ({ was: known((await api.itemRow(p.path, it))[part]) })} make={({ was }, to) => ({ type: "words", ...at, part, was, to })} />
      ))}
      {!it.rowId && row && <p className="hsub">This item has no id, such as A1. Notes that you wrote on it do not follow it when its words change.</p>}
    </section>
  );
}

const known = (words: string | null, why = "This can only be changed in the file.") => { if (words === null) throw new Error(why); return words; };

const ITEM_WORDS: Record<WordPart, WordsKind> = {
  text: { button: "Change the text", label: "Text", hint: "An id at the start stays as it is. Rows of other projects that name this item by its text are not checked. If you approved a run with the old words, approve it again.", max: MAX_WORDS },
  check: { button: "Change the check", label: "Done when", hint: "How you will know that it works. Leave it empty to take the check away.", max: MAX_ITEM_TEXT, optional: true },
};
const GOAL_WORDS: Record<WordPart, WordsKind> = {
  text: { button: "Change the goal", label: "Goal", hint: "Its id stays, so the items that name it still do.", max: MAX_WORDS },
  check: { button: "Change the check", label: "Success check", hint: "How you will know that it is reached. Leave it empty to take the check away.", max: MAX_WORDS, optional: true },
};

/** The words of one goal, under Define, Goals. */
export function GoalEdit({ p, goal, edit }: { p: Pick<Project, "path">; goal: { id: string; file: string; line: number }; edit: Editing }) {
  const at = { file: goal.file, line: goal.line, id: goal.id };
  return (
    <div className="iwords">
      {(["text", "check"] as const).map((part) => (
        <ChangeWords key={part} project={p.path} edit={edit} {...GOAL_WORDS[part]} of={goal.id}
          read={async () => ({ was: known((await api.goalWords(p.path, at))[part], part === "check" ? "This table has no column for the success check. Add one in the file, such as Success check." : undefined) })}
          make={({ was }, to) => ({ type: "goal", ...at, part, was, to })} />
      ))}
    </div>
  );
}

/** What the product will not do, under Define, Brief. */
export function NotForEdit({ p, edit }: { p: Pick<Project, "path">; edit: Editing }) {
  return (
    <ChangeWords project={p.path} edit={edit} button="Change this" label="What it will not do" of="What it will not do" rows={6} max={MAX_SECTION}
      hint="The whole section below its heading, as the file has it."
      read={async () => { const { file, text } = await api.notForWords(p.path); return { was: text, file }; }} make={({ was, file = "" }, to) => ({ type: "notFor", file, was, to })} />
  );
}

interface WordsKind { button: string; label: string; hint: string; max: number; /** They can be taken away. */ optional?: boolean; rows?: number }
/** The words as the file has them, and which one it is where the caller does not know. */
interface Read { was: string; file?: string }

/** One change of words: read them from the file, write others, see the change, save it. */
export function ChangeWords({ project, edit, button, label, hint, max, optional = false, rows = 3, of, off, wait, read, make }: WordsKind & { project: string; edit: Editing; /** Whose words, for a button that is there more than once. */ of?: string; /** The app cannot change them. */ off?: boolean; /** Not known yet. */ wait?: boolean; read: () => Promise<Read>; /** With the place where the words are now, which can be another one than when they were read. */ make: (r: Read, to: string) => Edit }) {
  const [open, setOpen] = useState<(Read & { to: string }) | null>(null);
  const [failed, setFailed] = useState<string | null>(null);
  const c = useChange(project, edit, () => setOpen(null));
  const box = useRef<HTMLDivElement>(null);
  const live = useRef(true);
  useEffect(() => { live.current = true; return () => { live.current = false; }; }, []);
  // the button that saved is gone
  useEffect(() => { if (c.ended) box.current?.focus(); }, [c.ended]);
  const start = () => { setFailed(null); read().then((r) => { if (live.current) { c.drop(); setOpen({ ...r, to: r.was }); } }, (e) => { if (live.current) setFailed(message(e)); }); };
  const shut = () => { c.drop(); setOpen(null); box.current?.focus(); };
  if (!open) return (
    <div ref={box} tabIndex={-1} className="ianswer">
      {c.saved && <SavedNote saved={c.saved} />}
      {off ? <p className="hsub">{label}: can only be changed in the file.</p> : <Button aria-label={of && `${button}: ${of}`} disabled={wait} onClick={start}>{button}</Button>}
      {failed && <Flash variant="danger"><span role="alert">{failed}</span></Flash>}
    </div>
  );
  const problem = wordsProblem(open.to, open.was, max, optional);
  return (
    <div className="ianswer" ref={box} tabIndex={-1}>
      <form className="survey-own" onSubmit={(ev) => { ev.preventDefault(); if (!problem && !c.busy) void c.show(make(open, open.to)); }}>
        <WordsField label={label} hint={hint} rows={rows} to={open.to} readOnly={c.saving} problem={open.to === open.was ? null : problem} onTo={(to) => { setOpen({ ...open, to }); c.drop(); }} />
        {!c.plan && <div className="survey-acts"><Button type="submit" variant="primary" disabled={!!problem || c.busy}>Show the change</Button><Button type="button" onClick={shut}>Cancel</Button></div>}
      </form>
      <Confirm c={c} focus onCancel={shut} />
    </div>
  );
}

export function WordsField({ label, hint, rows, to, readOnly, problem, onTo }: { label: string; hint: string; rows: number; to: string; readOnly?: boolean; problem: string | null; onTo: (to: string) => void }) {
  return (
    <>
      <label><span>{label}</span><textarea rows={rows} autoFocus readOnly={readOnly} value={to} onChange={(e) => onTo(e.target.value)} /></label>
      <span className="hsub">{hint}</span>
      {problem && <span role="alert">⚠ {problem}</span>}
    </>
  );
}

/** Only what the file can be made to say. */
export function ItemChoices({ row, chosen, busy, onState, onPriority, onKeep }: { row: ItemRow; chosen?: Edit; busy: boolean; onState: (s: State) => void; onPriority: (p: string | null) => void; onKeep: () => void }) {
  const state = chosen?.type === "state" ? chosen.to : row.state;
  const prio = chosen?.type === "priority" ? chosen.to : row.priority;
  const prios = [null, "P0", "P1", "P2", "P3"].filter((x) => x === row.priority || row.priorities.includes(x));
  return (
    <div className="ichoices">
      <label><span>State</span><Select value={state} disabled={busy || !row.states.length} onChange={(e) => { const to = e.target.value as State; if (to === row.state) onKeep(); else onState(to); }}>
        {STATES.filter((s) => s === row.state || row.states.includes(s)).map((s) => <Select.Option key={s} value={s}>{stateText(s)}</Select.Option>)}
      </Select></label>
      <label><span>Priority</span><Select value={prio ?? ""} disabled={busy || !row.priorities.length} onChange={(e) => { const to = e.target.value || null; if (to === row.priority) onKeep(); else onPriority(to); }}>
        {prios.map((x) => <Select.Option key={x ?? ""} value={x ?? ""}>{x ?? "None"}</Select.Option>)}
      </Select></label>
      {(!row.states.length || !row.priorities.length) && <p className="hsub">What cannot be chosen here can only be changed in the file.</p>}
    </div>
  );
}

/** Answer one open decision in its file. */
export function AnswerDecision({ p, e, edit }: { p: Project; e: DecisionEntry; edit: Editing }) {
  const [text, setText] = useState<string | null>(null);
  const c = useChange(p.path, edit, () => setText(null));
  const box = useRef<HTMLDivElement>(null);
  // the button that saved is gone
  useEffect(() => { if (c.ended) box.current?.focus(); }, [c.ended]);
  const long = [...(text ?? "")].length > MAX_ITEM_TEXT;
  const shut = () => { c.drop(); setText(null); box.current?.focus(); };
  if (text === null) return <div ref={box} tabIndex={-1} className="ianswer">{c.saved ? <SavedNote saved={c.saved} /> : <Button aria-label={`Answer: ${e.text}`} onClick={() => setText("")}>Answer</Button>}</div>;
  return (
    <div className="ianswer" ref={box} tabIndex={-1}>
      <form className="survey-own" onSubmit={(ev) => { ev.preventDefault(); if (text.trim() && !long && !c.busy) void c.show({ type: "answer", file: e.file, line: e.line, text: e.text, answer: text }); }}>
        <label><span>What did you decide?</span><textarea rows={2} autoFocus readOnly={c.saving} value={text} onChange={(ev) => { setText(ev.target.value); c.drop(); }} /></label>
        {long && <span role="alert">⚠ At most {MAX_ITEM_TEXT} characters can be saved.</span>}
        {!c.plan && <div className="survey-acts"><Button type="submit" variant="primary" disabled={!text.trim() || long}>Show the change</Button><Button type="button" onClick={shut}>Cancel</Button></div>}
      </form>
      <Confirm c={c} focus onCancel={shut} />
    </div>
  );
}

/** New work items. `start`: suggested ones, which the owner can change before they are added. */
export function AddItems({ p, start = [], edit, returnTo, onClose }: { p: Project; start?: string[]; edit: Editing; returnTo?: () => HTMLElement | null; onClose: () => void }) {
  const [info, setInfo] = useState<AddItemsInfo | null>(null);
  const [failed, setFailed] = useState<string | null>(null);
  const [text, setText] = useState(start.join("\n"));
  const [picked, setPicked] = useState<string | null>(null);
  const [names, setNames] = useState<string[]>([]);
  const [check, setCheck] = useState("");
  const [leaving, setLeaving] = useState(false);
  const c = useChange(p.path, edit);
  const head = useRef<HTMLHeadingElement>(null);
  const read = useCallback(() => {
    setFailed(null);
    // the place shown first stays the place, whatever is finished meanwhile
    return api.addItems(p.path, edit.useGh).then((i) => { setInfo(i); setPicked((k) => k ?? placeKeys(i.places)[firstPlace(i.places)] ?? null); }, (e) => setFailed(message(e)));
  }, [p.path, edit.useGh]);
  // again after every scan, and when a change was refused: the lines may have moved
  useEffect(() => { void read(); }, [read, p, c.error]);
  const stage = c.saved ? "saved" : c.plan ? "preview" : "write";
  useEffect(() => { head.current?.focus(); }, [stage]);
  const before = info?.before ?? [];
  // one that was finished meanwhile is nothing to wait for
  const on = names.filter((x) => before.some((b) => b.name === x));
  const written = itemLines(text), items = checkedLines(waitingLines(written, on), check), problem = itemsProblem(items);
  const keys = placeKeys(info?.places ?? []);
  const gone = picked !== null && !keys.includes(picked);
  const n = picked !== null && !gone ? keys.indexOf(picked) : firstPlace(info?.places ?? []);
  const at = info?.places[n];
  const held = !!info && isHeld(info.gate);
  // while it asks, only its own button loses the text
  const close = () => { if (c.saving || leaving) return; if (!c.saved && (check.trim() || written.join("\n") !== itemLines(start.join("\n")).join("\n"))) setLeaving(true); else onClose(); };
  return (
    <Modal label="Add items" returnTo={returnTo} contentKey={stage} onClose={close} lead={<b>Add items</b>}>
      <div className="survey newp">
        {leaving && !c.saved && (
          <div className="newp-git" role="alert">
            <p><b>The items you wrote are not saved.</b></p>
            <div className="survey-acts"><Button variant="primary" autoFocus onClick={() => setLeaving(false)}>Keep editing</Button><Button onClick={onClose}>Leave and lose them</Button></div>
          </div>
        )}
        <h3 ref={head} tabIndex={-1}>{stage === "saved" ? "The items are in the file" : stage === "preview" ? "This is added to the file" : `Add work items to ${p.name}`}</h3>
        {stage === "write" && (
          <>
            {!edit.on && <EditSwitch name={p.name} edit={edit} />}
            {failed && <Flash variant="danger"><span role="alert">{failed}</span></Flash>}
            {!info && !failed && <p role="status">Looking at what the project has…</p>}
            {info && info.gate.left.length > 0 && <GateNote gate={info.gate} onAside={async (on, why) => { await api.setNeedAside(p, HOLD, on, why); await read(); }} />}
            {info && !held && (info.places.length ? (
              <form className="survey-own" onSubmit={(e) => { e.preventDefault(); if (at && items.length && !problem && edit.on && !c.busy) void c.show({ type: "add", file: at.file, after: at.after, section: at.section, items }); }}>
                <label><span>Items, one on each line</span><textarea rows={6} readOnly={c.busy} value={text} onChange={(e) => { setText(e.target.value); setLeaving(false); }} /></label>
                <label><span>Done when (optional)</span><textarea rows={2} readOnly={c.busy} disabled={written.length > 1} value={check} onChange={(e) => { setCheck(e.target.value); setLeaving(false); }} /></label>
                <span className="hsub">{written.length > 1 ? "For one item at a time. With several, end a line with (done when: …) to give it a check." : `How you will know that it works. With the item, at most ${MAX_ITEM_TEXT} characters.`}</span>
                {problem && <span role="alert">⚠ {problem}</span>}
                <label className="iplace"><span>Where</span><Select value={keys[n]} onChange={(e) => setPicked(e.target.value)}>{info.places.map((x, i) => <Select.Option key={keys[i]} value={keys[i]}>{placeText(x)}</Select.Option>)}</Select></label>
                {before.length > 0 && <WaitFor before={before} names={on} disabled={c.busy} onNames={setNames} />}
                {gone && <span role="alert">⚠ The place you had is no longer in the file. Look at where the items go now.</span>}
                <div className="survey-acts"><Button type="submit" variant="primary" disabled={!items.length || !!problem || !edit.on || c.busy}>{c.busy ? "Preparing…" : "Show the change"}</Button></div>
              </form>
            ) : <p>No task list was found that items can be added to. &quot;Fill the gaps&quot;, on the Safety tab under Readiness, can draft a <code>ROADMAP.md</code>.</p>)}
          </>
        )}
        <Confirm c={c} />
        {stage === "saved" && <div className="survey-acts"><Button variant="primary" onClick={onClose}>Close</Button></div>}
      </div>
    </Modal>
  );
}

/** Which unfinished items the new ones wait for. */
export function WaitFor({ before, names, disabled, onNames }: { before: Before[]; names: string[]; disabled?: boolean; onNames: (names: string[]) => void }) {
  const pick = useRef<HTMLSelectElement>(null);
  const label = (b: Before) => { const t = [...b.text]; return t.length > 90 ? `${t.slice(0, 90).join("").trimEnd()}…` : b.text; };
  return (
    <div className="iplace">
      <label className="iplace"><span>Wait for (optional)</span>
        <Select ref={pick} value="" disabled={disabled} onChange={(e) => { if (e.target.value) onNames([...names, e.target.value]); }}>
          <Select.Option value="">{names.length ? "Pick another item" : "Pick an item that has to be done first"}</Select.Option>
          {before.filter((b) => !names.includes(b.name)).map((b) => <Select.Option key={b.name} value={b.name}>{label(b)}</Select.Option>)}
        </Select>
      </label>
      {names.length > 0 && (
        <>
          <span className="hsub">Every item above will say that it depends on:</span>
          <ul className="iwaits">
            {names.map((x) => (
              <li key={x}><span>{x}</span><Button type="button" disabled={disabled} aria-label={`Remove ${x}`} onClick={() => { onNames(names.filter((y) => y !== x)); pick.current?.focus(); }}>Remove</Button></li>
            ))}
          </ul>
        </>
      )}
    </div>
  );
}

/** What new items wait for, or that the owner set the wait aside. */
export function GateNote({ gate, onAside }: { gate: Gate; onAside: (on: boolean, why: string) => Promise<void> }) {
  const [why, setWhy] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const held = isHeld(gate), long = [...(why ?? "")].length > MAX_ANSWER;
  const save = (on: boolean) => { setBusy(true); setError(null); onAside(on, on ? why ?? "" : "").then(() => setWhy(null), (e) => setError(message(e))).finally(() => setBusy(false)); };
  const list = <ul className="ai-items">{gate.left.map((l) => <li key={l}>{l}</li>)}</ul>;
  return (
    <div className="igate" role="note">
      {held ? <p><b>New items wait until the project has everything it requires.</b> Work that is under way can go on. The Safety tab, under Readiness, helps with what is left:</p>
        : <p><b>You let new items go ahead: {gate.aside!.why}</b> Not met yet:</p>}
      {list}
      {error && <Flash variant="danger"><span role="alert">{error}</span></Flash>}
      {!held ? <div className="survey-acts"><Button disabled={busy} onClick={() => save(false)}>Make new items wait again</Button></div>
        : !gate.underWay ? <p className="hsub">This project has no work items yet, so the wait cannot be set aside.</p>
        : why === null ? <div className="survey-acts"><Button onClick={() => setWhy("")}>Set this aside</Button></div> : (
          <form className="survey-own" onSubmit={(e) => { e.preventDefault(); if (why.trim() && !long && !busy) save(true); }}>
            <label><span>Why can new items go ahead?</span><textarea rows={2} autoFocus value={why} onChange={(e) => setWhy(e.target.value)} /></label>
            {long && <span role="alert">⚠ At most {MAX_ANSWER} characters can be saved.</span>}
            <div className="survey-acts"><Button type="submit" variant="primary" disabled={!why.trim() || long || busy}>Set aside</Button><Button type="button" onClick={() => setWhy(null)}>Cancel</Button></div>
          </form>
        )}
    </div>
  );
}

