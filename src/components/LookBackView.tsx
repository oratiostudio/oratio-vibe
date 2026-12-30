import { useEffect, useState } from "react";
import { Button, TextInput } from "@primer/react";
import { CopyIcon } from "@primer/octicons-react";
import { api } from "../lib/api";
import { errorText, UNLOCK } from "../lib/board";
import { lookedAt, MAX_LESSON, unlisted, type Lesson, type LookBackPage, type LookedAt } from "../lib/lookBack";
import { HIDDEN_TEXT } from "../lib/org";
import { localDay } from "../lib/record";
import type { Project } from "../lib/types";
import { useCopy } from "./ui";

const said = (e: unknown) => String((e as Error)?.message ?? e);

const UNREAD = { link: "it is a link", tooLong: "it is too long", unreadable: "it could not be opened" } as const;

interface Acts {
  busy: boolean;
  /** True once it is saved. */
  onAdd: (milestone: string, lesson: string) => Promise<boolean>;
  onTakeBack: (seq: number) => void;
}

/** Check, Look back: what the owner learned from a finished milestone, as rules to copy for the agents. */
export function LookBackView({ p, masked }: { p: Project; masked: boolean }) {
  const [read, setRead] = useState<{ page: LookBackPage | null; error: string | null; asked: number } | null>(null);
  const [saveError, setSaveError] = useState<string | null>(null);
  const [asked, setAsked] = useState(0);
  const [saving, setSaving] = useState(false);
  const remote = !!p.remoteOnly;
  useEffect(() => {
    if (remote) return;
    let live = true;
    api.lookBack(p).then((page) => { if (live) setRead({ page, error: null, asked }); }, (e) => { if (live) setRead({ page: null, error: said(e), asked }); });
    return () => { live = false; };
  }, [p, remote, asked]);
  const save = (act: () => Promise<void>) => {
    setSaving(true);
    setSaveError(null);
    return act().then(() => true, (e) => { setSaveError(said(e)); return false; }).finally(() => { setSaving(false); setAsked((n) => n + 1); });
  };
  const busy = saving || !read || read.asked !== asked;
  return (
    <section className="panel" aria-label="Look back">
      <div className="ph"><h2>Look back</h2></div>
      <p className="pnote">When every item of a milestone is done, write down what you learned, one line each. A lesson can become a rule for your coding agents: copy the line into the project's AGENTS.md yourself. The app keeps lessons on this computer, writes nothing into the project and does not send this page to a coding agent: not in hand-offs, prompts, MCP answers or exports. A rule that you copy into AGENTS.md is read by agents like the rest of that file.</p>
      {remote && <p className="pnote">This repository is not checked out here, so lessons cannot be read or written.</p>}
      {read?.error != null && <p className="pnote" role="alert">The lessons could not be read{!masked && `: ${errorText(read.error, masked)}`}</p>}
      {saveError !== null && <p className="pnote" role="alert">It was not saved{!masked && `: ${errorText(saveError, masked)}`}</p>}
      {!remote && !read && <p className="pnote" role="status">Reading…</p>}
      {!remote && <LookBackBody milestones={lookedAt(p)} page={read?.page ?? null} masked={masked} busy={busy} onAdd={(m, lesson) => save(() => api.addLesson(p, m, lesson))} onTakeBack={(seq) => void save(() => api.takeBackLesson(p, seq))} />}
    </section>
  );
}

/** Without the effect that reads, so it renders in a test. `page` is null while the lessons are not there. */
export function LookBackBody({ milestones, page, masked, ...acts }: { milestones: LookedAt[]; page: LookBackPage | null; masked: boolean } & Acts) {
  return (
    <>
      {masked && <p className="pnote">🔒 {UNLOCK} to read, write or copy lessons. This hides them on this screen only.</p>}
      {!milestones.length && <p className="pnote">No item names a milestone. Write <code>(milestone: v1)</code> in a row, or a Milestone column in a table.</p>}
      {page?.unread && <p className="pnote" role="note">⚠ AGENTS.md was not read, because {UNREAD[page.unread]}. The page cannot say which rules are in it.</p>}
      {page?.unsure && <p className="pnote" role="note">⚠ Some of your lessons are not shown: the GitHub address of this project could not be read, so the app cannot tell whether they are for this repository. No lesson can be added until it can.</p>}
      <ul className="hrows goals">
        {milestones.map((m, n) => <Milestone key={m.name} m={m} title={masked ? `Milestone ${n + 1}` : m.name} lessons={page && Object.hasOwn(page.milestones, m.name) ? page.milestones[m.name] : []} ready={page !== null && !page.unsure} masked={masked} {...acts} />)}
      </ul>
    </>
  );
}

function Milestone({ m, title, lessons, ready, masked, busy, onAdd, onTakeBack }: { m: LookedAt; title: string; lessons: Lesson[]; ready: boolean; masked: boolean } & Acts) {
  const [text, setText] = useState("");
  const c = useCopy();
  // counted in characters, as the app's own side does; a long paste is said, not cut
  const words = unlisted(text);
  const long = [...words].length > MAX_LESSON;
  return (
    <li>
      <h3>{title}</h3>
      <p className="muted small">{m.finished ? "✓ Finished" : "Not finished"} · {m.done} of {m.total} {m.total === 1 ? "item" : "items"} done</p>
      {lessons.length > 0 && (
        <ul>
          {lessons.map((l) => (
            <li key={l.seq}>
              <p className="dtext">{masked ? HIDDEN_TEXT : l.text}</p>
              <p className="muted small">Written on {localDay(new Date(l.at))}{!masked && l.there !== null && ` · ${l.there ? "This rule is in AGENTS.md" : "This rule is not in AGENTS.md"}`}</p>
              {!masked && (
                <>
                  <pre className="starterbox" tabIndex={0}>{l.rule}</pre>
                  <div className="survey-acts">
                    <Button leadingVisual={CopyIcon} aria-label={`Copy the rule: ${l.text}`} onClick={() => void c.copy(String(l.seq), l.rule)}>{c.done === String(l.seq) ? "Copied ✓" : "Copy the rule"}</Button>
                    <Button disabled={busy} aria-label={`Take back the lesson: ${l.text}`} onClick={() => onTakeBack(l.seq)}>Take back</Button>
                  </div>
                </>
              )}
            </li>
          ))}
        </ul>
      )}
      {!masked && ready && m.finished && (
        <form className="survey-acts" onSubmit={(e) => { e.preventDefault(); if (!busy && !long && words) void onAdd(m.name, text).then((ok) => { if (ok) setText((now) => (now === text ? "" : now)); }); }}>
          <TextInput value={text} aria-label={`Lesson from ${m.name}`} placeholder="What should an agent do differently?" onChange={(e) => setText(e.target.value)} />
          <Button type="submit" disabled={busy || long || !words} aria-label={`Add the lesson from ${m.name}`}>Add lesson</Button>
          {long && <span className="small" role="alert">⚠ A lesson has at most {MAX_LESSON} characters.</span>}
        </form>
      )}
    </li>
  );
}
