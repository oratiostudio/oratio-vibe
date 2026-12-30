import { useEffect, useState } from "react";
import { Button, TextInput } from "@primer/react";
import { CopyIcon } from "@primer/octicons-react";
import { api } from "../lib/api";
import { errorText, UNLOCK } from "../lib/board";
import { MAX_NOTE, OPERATE_GROUPS, type OperateLine, type OperatePage } from "../lib/operate";
import { HIDDEN_TEXT } from "../lib/org";
import { localDay } from "../lib/record";
import type { Project } from "../lib/types";
import { useCopy } from "./ui";

const said = (e: unknown) => String((e as Error)?.message ?? e);

/** Open Add items with this text. Only while "Edit items" is on. */
type OnAdd = ((items: string[]) => void) | undefined;

interface Acts {
  busy: boolean;
  onSwitch: (on: boolean) => void;
  /** True once it is saved. */
  onMark: (id: string, note: string) => Promise<boolean>;
  onTakeBack: (id: string, seq: number) => void;
}

/** Check, Operate: what an app that runs a service should have in place, as the owner marks it. */
export function OperateView({ p, masked, onAdd }: { p: Project; masked: boolean; onAdd?: OnAdd }) {
  const [read, setRead] = useState<{ page: OperatePage | null; error: string | null; asked: number } | null>(null);
  const [saveError, setSaveError] = useState<string | null>(null);
  const [asked, setAsked] = useState(0);
  const [saving, setSaving] = useState(false);
  const remote = !!p.remoteOnly;
  useEffect(() => {
    if (remote) return;
    let live = true;
    api.operate(p).then((page) => { if (live) setRead({ page, error: null, asked }); }, (e) => { if (live) setRead({ page: null, error: said(e), asked }); });
    return () => { live = false; };
  }, [p, remote, asked]);
  const save = (act: () => Promise<void>) => {
    setSaving(true);
    setSaveError(null);
    return act().then(() => true, (e) => { setSaveError(said(e)); return false; }).finally(() => { setSaving(false); setAsked((n) => n + 1); });
  };
  const busy = saving || !read || read.asked !== asked;
  return (
    <section className="panel" aria-label="Operate">
      <div className="ph"><h2>Operate</h2></div>
      <p className="pnote">A short built-in checklist for an app that runs a service. A line is done only when you mark it: the app checks none of them, asks no service and writes nothing into the project. It does not send this page to a coding agent: not in hand-offs, prompts, MCP answers or exports. A work item that you add is read by agents like any other.</p>
      {remote && <p className="pnote">This repository is not checked out here, so your marks cannot be read or made.</p>}
      {read?.error != null && <p className="pnote" role="alert">The page could not be read{!masked && `: ${errorText(read.error, masked)}`}</p>}
      {saveError !== null && <p className="pnote" role="alert">It was not saved{!masked && `: ${errorText(saveError, masked)}`}</p>}
      {!remote && !read && <p className="pnote" role="status">Reading…</p>}
      {!remote && read?.page && <OperateBody page={read.page} name={p.name} masked={masked} onAdd={onAdd} busy={busy} onSwitch={(on) => void save(() => api.setOperate(p, on))} onMark={(id, note) => save(() => api.markOperate(p, id, note))} onTakeBack={(id, seq) => void save(() => api.takeBackOperate(p, id, seq))} />}
    </section>
  );
}

/** Without the effect that reads, so it renders in a test. */
export function OperateBody({ page, name, masked, onAdd, ...acts }: { page: OperatePage; name: string; masked: boolean; onAdd?: OnAdd } & Acts) {
  return (
    <>
      {masked && <p className="pnote">🔒 {UNLOCK} to read your notes, mark lines or turn the checklist on or off. This hides them on this screen only.</p>}
      {!masked && <p className="pnote"><label className="ai-switch"><input type="checkbox" checked={page.on} disabled={acts.busy} onChange={(e) => acts.onSwitch(e.target.checked)} /> <span><b>Runs a service</b><span className="hsub">Shows the checklist for {name}. Off keeps your marks.</span></span></label></p>}
      {!page.on && <p className="pnote" role="note">The checklist is off for this project.</p>}
      {page.unsure && <p className="pnote" role="note">⚠ Some of your marks are not shown: the GitHub address of this project could not be read, so the app cannot tell whether they are for this repository.</p>}
      {page.on && (
        <div className="briefparts">
          {OPERATE_GROUPS.map((g) => (
            <section key={g.id} aria-label={g.label}>
              <h3>{g.label}</h3>
              <ul>{page.lines.filter((l) => l.group === g.id).map((l) => <Row key={l.id} l={l} masked={masked} onAdd={onAdd} {...acts} />)}</ul>
            </section>
          ))}
        </div>
      )}
    </>
  );
}

function Row({ l, masked, onAdd, busy, onMark, onTakeBack }: { l: OperateLine; masked: boolean; onAdd?: OnAdd } & Omit<Acts, "onSwitch">) {
  const [note, setNote] = useState("");
  const c = useCopy();
  // counted in characters, as the app's own side does; a long paste is said, not cut
  const long = [...note.trim()].length > MAX_NOTE;
  const marked = l.done?.seq ?? l.earlier;
  return (
    <li>
      <p>{l.done ? "✓ " : "○ "}{l.text}</p>
      <p className="muted small">{l.done ? `Done: marked by you on ${localDay(new Date(l.done.at))}` : "Not done"} · <code>{l.id}</code></p>
      {l.earlier !== null && <p className="small">⚠ You marked an earlier wording of this line. Mark it again if it still holds.</p>}
      {l.done?.note && <p className="dtext">{masked ? HIDDEN_TEXT : l.done.note}</p>}
      {!masked && marked !== null && <div className="survey-acts"><Button disabled={busy} aria-label={`Take back the mark of ${l.id}`} onClick={() => onTakeBack(l.id, marked)}>Take back</Button></div>}
      {!masked && !l.done && (
        <>
          <form className="survey-acts" onSubmit={(e) => { e.preventDefault(); if (!busy && !long) void onMark(l.id, note).then((ok) => { if (ok) setNote(""); }); }}>
            <TextInput value={note} aria-label={`Note for ${l.id}`} placeholder="Note (optional)" onChange={(e) => setNote(e.target.value)} />
            <Button type="submit" disabled={busy || long} aria-label={`Mark ${l.id} done`}>Mark done</Button>
            {onAdd
              ? <Button aria-label={`Make an item for ${l.id}`} onClick={() => onAdd([l.item])}>Make an item…</Button>
              : <Button leadingVisual={CopyIcon} aria-label={`Copy the item for ${l.id}`} onClick={() => void c.copy(l.item, l.item)}>{c.done === l.item ? "Copied ✓" : "Copy the item"}</Button>}
            {long && <span className="small" role="alert">⚠ A note has at most {MAX_NOTE} characters.</span>}
          </form>
          {!onAdd && <><pre className="starterbox" tabIndex={0}>{l.item}</pre><p className="muted small">Add it to the project's list. With “Edit items” on, on the Board, the app can add it for you.</p></>}
        </>
      )}
    </li>
  );
}
