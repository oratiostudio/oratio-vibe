import { useEffect, useState } from "react";
import { Button, FormControl, Label, Select, Textarea } from "@primer/react";
import { api, isDesktop } from "../lib/api";
import { errorText, UNLOCK } from "../lib/board";
import { ago } from "../lib/format";
import { KINDS, MAX_NOTE, noteItem, NOTES_CHANGED, notesReach, noteViews, SEEN_TEXT, useNoteChanges, type NoteKind, type NotesPage, type NoteView } from "../lib/guidance";
import { visibilityOf } from "../lib/org";
import { useShareChanges } from "../lib/sharePrivate";
import type { Item, Project } from "../lib/types";
import { SharePrivateSwitch } from "./SharePrivate";

/** The owner's notes to the coding agent, for a project or for one of its items. Not for a repository that is not checked out. */
export function GuidanceNotes({ p, useGh, masked, item, switchBelow = false }: {
  p: Project; useGh: boolean; masked: boolean; item?: Item; /** The page shows the share switch further down. */ switchBelow?: boolean;
}) {
  const [page, setPage] = useState<NotesPage | null>(null);
  const [err, setErr] = useState<string | null>(null);
  const [failed, setFailed] = useState<string | null>(null);
  const [kind, setKind] = useState<NoteKind>("correction");
  const [text, setText] = useState("");
  const [busy, setBusy] = useState(false);
  const changes = useNoteChanges();
  const share = useShareChanges();
  useEffect(() => {
    if (!isDesktop) return;
    let live = true;
    api.notes(p.path, useGh).then((n) => { if (live) { setPage(n); setErr(null); } }, (e) => { if (live) { setPage(null); setErr(String((e as Error)?.message ?? e)); } });
    return () => { live = false; };
  }, [p, useGh, share, changes]);
  const write = async (f: () => Promise<void>) => {
    setBusy(true);
    setFailed(null);
    try { await f(); } catch (e) { setFailed(String((e as Error)?.message ?? e)); } finally { setBusy(false); window.dispatchEvent(new Event(NOTES_CHANGED)); }
  };
  const add = () => write(async () => {
    await api.addNote(p.path, kind, text, item ? noteItem(item) : null);
    setText("");
  });
  return (
    <section className="panel notes" aria-label="Notes to the agent">
      <div className="ph"><h2>{item ? "Notes on this item" : "Notes"}</h2></div>
      <p className="pnote">Write a correction, what to do next or what to stop. {SEEN_TEXT} A note approves nothing and lifts no rule of the project.</p>
      {!isDesktop && <p className="pnote">Notes are written in the desktop app.</p>}
      {err !== null && <p className="pnote" role="alert">The notes could not be read{!masked && `: ${errorText(err, masked)}`}</p>}
      {isDesktop && !page && err === null && <p className="pnote" role="status">Reading…</p>}
      {page && (
        <>
          <p className="pnote" role="status"><Label variant={page.open ? "success" : "attention"}>{page.open ? "Shared with agents" : "Withheld from agents"}</Label> {notesReach(page.open)}{!page.open && switchBelow && " The switch is under Project brief, below."}</p>
          {masked
            ? <p className="pnote">🔒 {UNLOCK} to read, write and finish notes. This hides them on this screen only.</p>
            : (
              <div className="noteform">
                <FormControl>
                  <FormControl.Label>Kind</FormControl.Label>
                  <Select value={kind} onChange={(e) => setKind(e.target.value as NoteKind)}>
                    {KINDS.map((k) => <Select.Option key={k.id} value={k.id}>{k.label}</Select.Option>)}
                  </Select>
                </FormControl>
                <FormControl>
                  <FormControl.Label>Note</FormControl.Label>
                  <Textarea block rows={3} maxLength={MAX_NOTE} value={text} onChange={(e) => setText(e.target.value)} />
                </FormControl>
                <Button disabled={busy || !text.trim()} onClick={add}>Add note</Button>
              </div>
            )}
          {failed !== null && <p className="pnote" role="alert">Not saved{!masked && `: ${failed}`}</p>}
          <NotesList {...noteViews(page.notes, masked, item && noteItem(item))} locked={masked} busy={busy} onDone={(id) => write(() => api.doneNote(p.path, id))} onDelete={(id) => write(() => api.deleteNote(p.path, id))} />
          {!page.open && !switchBelow && <SharePrivateSwitch projectPath={p.path} visibility={visibilityOf(p)} />}
        </>
      )}
    </section>
  );
}

/** Plain elements only, so it renders in a test. */
export function NotesList({ open, done, locked = false, busy, onDone, onDelete }: { open: NoteView[]; done: NoteView[]; /** The texts are hidden, so nothing is finished or deleted unseen. */ locked?: boolean; busy: boolean; onDone: (id: string) => void; onDelete: (id: string) => void }) {
  const row = (n: NoteView, finished: boolean) => (
    <li key={n.id}>
      <p><Label>{n.kind}</Label> <span className="notetext">{n.text}</span></p>
      <p className="muted small">{finished ? "Done" : "Written"} {ago(n.at)}{n.about && <> · <code>{n.about}</code></>}</p>
      {!locked && (
        <p className="noteacts">
          {!finished && <button type="button" className="linkbtn" disabled={busy} onClick={() => onDone(n.id)}>Done</button>}
          <button type="button" className="linkbtn" disabled={busy} onClick={() => onDelete(n.id)}>Delete</button>
        </p>
      )}
    </li>
  );
  return (
    <div className="notelist">
      {open.length === 0 ? <p className="muted">No open notes.</p> : <ul aria-label="Open notes">{open.map((n) => row(n, false))}</ul>}
      {done.length > 0 && (
        <details>
          <summary>Finished notes ({done.length})</summary>
          <ul>{done.map((n) => row(n, true))}</ul>
        </details>
      )}
    </div>
  );
}
