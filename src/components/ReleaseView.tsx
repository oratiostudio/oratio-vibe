import { useEffect, useState } from "react";
import { Button, Select } from "@primer/react";
import { CopyIcon } from "@primer/octicons-react";
import { api } from "../lib/api";
import { errorText, UNLOCK } from "../lib/board";
import { titleOf } from "../lib/format";
import { HIDDEN_TEXT } from "../lib/org";
import { notes as qualityNotes, type Quality } from "../lib/quality";
import { LIST_MAX, releaseNotes, tried, unplaced, versions, type Rollback, type Version } from "../lib/release";
import type { Marks } from "../lib/tryIt";
import type { Item, Project } from "../lib/types";
import { useCopy } from "./ui";

/** What one read gave: null while it is on its way. */
export type Got<T> = { value: T } | { error: string } | null;

/** `keep`: what was read goes by no ids, so it stays on screen while the project is read again. */
function useRead<T>(p: Project, read: () => Promise<T>, keep = false): Got<T> {
  const [got, setGot] = useState<{ p: Project; got: Got<T> } | null>(null);
  useEffect(() => {
    if (p.remoteOnly) return;
    let live = true;
    read().then((value) => { if (live) setGot({ p, got: { value } }); }, (e) => { if (live) setGot({ p, got: { error: String((e as Error)?.message ?? e) } }); });
    return () => { live = false; };
  }, [p]);
  // what was read with an older scan can go by ids that are others now
  return got && (keep || got.p === p) ? got.got : null;
}

/** Check, Release: what a version holds, the checks before release, a draft of the notes and how to roll back. Read only. */
export function ReleaseView({ p, masked, onItem }: { p: Project; masked: boolean; onItem: (id: string) => void }) {
  const marks = useRead(p, () => api.tried(p));
  const quality = useRead(p, () => api.quality(p), true);
  const rollback = useRead(p, () => api.rollback(p.path), true);
  return (
    <section className="panel" aria-label="Release">
      <div className="ph"><h2>Release</h2></div>
      <p className="pnote">What the project's files and your marks say about a version. The app releases, tags, publishes and runs nothing, and writes nothing into the project. It does not send this page to a coding agent: not in hand-offs, prompts, MCP answers or exports.</p>
      <ReleaseBody p={p} masked={masked} marks={marks} quality={quality} rollback={rollback} onItem={onItem} />
    </section>
  );
}

interface Reads { marks: Got<Marks>; quality: Got<Quality>; rollback: Got<Rollback> }

/** Without the effects that read, so it renders in a test. */
export function ReleaseBody({ p, masked, marks, quality, rollback, onItem }: { p: Project; masked: boolean; onItem: (id: string) => void } & Reads) {
  const all = versions(p);
  const [picked, setPicked] = useState<string | null>(null);
  const v = all.find((x) => x.key === picked) ?? all[0];
  const remote = !!p.remoteOnly;
  const label = (x: Version) => (x.name === null ? "First release (above the cut line)" : masked ? `Milestone ${all.filter((y) => y.name !== null).indexOf(x) + 1}` : x.name);
  return (
    <>
      {masked && <p className="pnote">🔒 {UNLOCK} to read the items, the notes and the rollback steps. This hides them on this screen only.</p>}
      {remote && <p className="pnote">This repository is not checked out here, so its files, your marks and its milestones were not read.</p>}
      {!v && remote && <p className="pnote" role="note">No cut line was found, and milestones are not read here.</p>}
      {!v && !remote && <p className="pnote" role="note">No version is written down. Give rows a milestone, in a “Milestone” table column or as <code>(milestone: v1)</code>, or mark the first release with <code>&lt;!-- cut line: first release --&gt;</code> on a line of its own.</p>}
      {v && (
        <>
          <p className="pnote"><label>Version <Select value={String(all.indexOf(v))} onChange={(e) => setPicked(all[Number(e.target.value)].key)}>{all.map((x, n) => <Select.Option key={x.key} value={String(n)}>{label(x)}</Select.Option>)}</Select></label></p>
          <Holds p={p} v={v} masked={masked} onItem={onItem} />
          <Checks v={v} masked={masked} remote={remote} marks={marks} quality={quality} onItem={onItem} />
          <Notes p={p} v={v} masked={masked} />
        </>
      )}
      <RollbackPart masked={masked} remote={remote} got={rollback} />
    </>
  );
}

function Items({ label, items, masked, onItem }: { label: string; items: Item[]; masked: boolean; onItem: (id: string) => void }) {
  if (!items.length) return null;
  return (
    <>
      <p>{label} ({items.length})</p>
      <ul className="goalitems">
        {items.slice(0, LIST_MAX).map((i) => <li key={i.id}><button type="button" className="linkbtn" onClick={() => onItem(i.id)}>{masked ? `${i.rowId ? `${i.rowId}: ` : ""}${HIDDEN_TEXT}` : titleOf(i)}</button></li>)}
      </ul>
      {items.length > LIST_MAX && <p className="muted small">And {items.length - LIST_MAX} more, not listed here.</p>}
    </>
  );
}

function Holds({ p, v, masked, onItem }: { p: Project; v: Version; masked: boolean; onItem: (id: string) => void }) {
  const done = v.items.filter((i) => i.state === "done");
  const missing = unplaced(p, v);
  return (
    <section aria-label="What it holds">
      <h3>What it holds</h3>
      {!v.items.length && <p className="pnote">No item is above the cut line.</p>}
      {missing > 0 && <p className="pnote" role="note">⚠ {missing} open {missing === 1 ? "item is" : "items are"} {v.name === null ? "in a file without a cut line" : "without a milestone"}, so it is not known whether {missing === 1 ? "it belongs" : "they belong"} to a version.</p>}
      {v.items.length > 0 && !done.length && <p className="pnote">No item of this version is done yet.</p>}
      <Items label="Done" items={done} masked={masked} onItem={onItem} />
    </section>
  );
}

function Checks({ v, masked, remote, marks, quality, onItem }: { v: Version; masked: boolean; remote: boolean; marks: Got<Marks>; quality: Got<Quality>; onItem: (id: string) => void }) {
  const open = v.items.filter((i) => i.state !== "done");
  const failedRead = (what: string, error: string) => <p className="pnote" role="alert">{what} could not be read{!masked && `: ${errorText(error, masked)}`}</p>;
  const list = (label: string, items: Item[]) => <Items label={label} items={items} masked={masked} onItem={onItem} />;
  return (
    <section aria-label="Checks before release">
      <h3>Checks before release</h3>
      <p className="pnote">The app runs none of them. It shows what is written down and what you marked.</p>
      {!v.items.length ? <p className="pnote">This version holds no item, so there is no open item or mark to show.</p> : (
        <>
          <h4>Open items</h4>
          {!open.length && <p className="pnote">✓ Every item listed for this version is done.</p>}
          {list("○ Not done", open)}
          <h4>Try it</h4>
          {remote && <p className="pnote">Not read.</p>}
          {!remote && !marks && <p className="pnote" role="status">Reading…</p>}
          {marks && "error" in marks && failedRead("Your marks", marks.error)}
          {marks && "value" in marks && (() => {
            const t = tried(v.items, marks.value);
            return (
              <>
                {marks.value.unsure && <p className="pnote" role="note">⚠ Some of your marks are left out: the GitHub address of this project could not be read.</p>}
                <p className="pnote">{t.passed.length} of {v.items.length} items are marked as passed.</p>
                {list("✕ Failed", t.failed)}
                {list("⚠ The check changed since you marked it", t.changed)}
                {list("○ Not tried", t.untried)}
                {list("⚠ The check is cut off, so it cannot be marked", t.unmarkable)}
                {list("⚠ No “Done when” is written, so there is nothing to try", t.noCheck)}
              </>
            );
          })()}
        </>
      )}
      <h4>Quality bar</h4>
      {remote && <p className="pnote">Not read.</p>}
      {!remote && !quality && <p className="pnote" role="status">Reading…</p>}
      {quality && "error" in quality && failedRead("The Quality bar", quality.error)}
      {quality && "value" in quality && <QualityTicks q={quality.value} />}
    </section>
  );
}

/** The ticks are for the whole project, not for one version. The words of the checks are the app's own. */
function QualityTicks({ q }: { q: Quality }) {
  if (q.kind === null) return <p className="pnote">The kind of app is not known, so there are no checks. See the Quality bar page.</p>;
  const open = q.unread ? [] : q.checks.filter((c) => c.said !== "done");
  return (
    <>
      <p className="pnote">The ticks are for the whole project, not for one version.</p>
      {notes(q).map((n) => <p key={n} className="pnote">{n}</p>)}
      <ul>{open.map((c) => <li key={c.id}>○ <code>{c.id}</code> {c.text}</li>)}</ul>
    </>
  );
}

/** As the Quality bar page says it, without its pointer to the template that is only there. */
const notes = (q: Quality): string[] => qualityNotes(q).map((n) => n.replace("Copy the template below into a new file of that name.", "The Quality bar page has a template."));

function Notes({ p, v, masked }: { p: Project; v: Version; masked: boolean }) {
  const c = useCopy();
  const draft = releaseNotes(p, v);
  return (
    <section aria-label="Release notes">
      <h3>Release notes</h3>
      {draft === null && <p className="pnote">No item of this version is done, so there is nothing to draft.</p>}
      {draft !== null && masked && <p className="pnote">{HIDDEN_TEXT}</p>}
      {draft !== null && !masked && (
        <>
          <p className="pnote">A draft from the titles of the done items. Rewrite it for the people who read it, and check it for names and details that should not go out.</p>
          <pre className="starterbox" tabIndex={0}>{draft}</pre>
          <div className="actions"><Button leadingVisual={CopyIcon} onClick={() => c.copy(draft, draft)}>{c.done === draft ? "Copied ✓" : "Copy release notes"}</Button></div>
        </>
      )}
    </section>
  );
}

const WHY_UNREAD = { link: "it is a link, or is reached through one", tooLong: "it is too long", unreadable: "it is not a text file that can be opened" } as const;

function RollbackPart({ masked, remote, got }: { masked: boolean; remote: boolean; got: Got<Rollback> }) {
  const c = useCopy();
  const r = got && "value" in got ? got.value : null;
  return (
    <section aria-label="How to roll back">
      <h3>How to roll back</h3>
      <p className="pnote">Read from <code>ROLLBACK.md</code> or <code>docs/ROLLBACK.md</code>. The app rolls nothing back.</p>
      {!remote && !got && <p className="pnote" role="status">Reading…</p>}
      {got && "error" in got && <p className="pnote" role="alert">The file could not be read{!masked && `: ${errorText(got.error, masked)}`}</p>}
      {r?.unread && <p className="pnote" role="alert">{r.file} was not read: {WHY_UNREAD[r.unread]}.</p>}
      {r && r.text !== null && (masked ? <p className="pnote">{HIDDEN_TEXT}</p> : <pre className="starterbox" tabIndex={0}>{r.text}</pre>)}
      {r?.cut && !masked && <p className="muted small">Shortened: {r.file} says more.</p>}
      {r && r.template !== "" && (
        <>
          <p className="pnote" role="note">⚠ {r.file === null ? "The project has no rollback file" : `${r.file} is empty`}: how to roll back is not written down. Copy the template and fill it in.</p>
          <pre className="starterbox" tabIndex={0}>{r.template}</pre>
          <div className="actions"><Button leadingVisual={CopyIcon} onClick={() => c.copy(r.template, r.template)}>{c.done === r.template ? "Copied ✓" : "Copy template"}</Button></div>
        </>
      )}
    </section>
  );
}
