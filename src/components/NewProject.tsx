import { Button, Flash, TextInput } from "@primer/react";
import { useEffect, useRef, useState } from "react";
import { aboutOf, markUsed, wroteAbout, type AiDraft } from "../lib/aiDrafts";
import { api, isDesktop } from "../lib/api";
import { asksGoals, asksPurpose, emptyAbout, MAX_GOALS, MAX_LINE, MAX_NAME, MAX_TEXT, missing, moved, newFiles, nextSteps, wrote, type About, type Created, type Draft, type Folder, type Step } from "../lib/newProject";
import { openCount, startText, type Survey } from "../lib/survey";
import { Modal } from "./Modal";
import { SurveyDialog } from "./Survey";
import { GrowText } from "./ui";

type Stage = "folder" | "questions" | "about" | "preview" | "done";
const STEP: Partial<Record<Stage, string>> = { folder: "Step 1 of 4: Folder", questions: "Step 2 of 4: Questions", about: "Step 3 of 4: About the project", preview: "Step 4 of 4: Files" };
const said = (e: unknown) => String((e as Error)?.message ?? e);

/** A new project, step by step. Nothing is written into the folder before "Create" on the last step. */
export function NewProject({ hidePrivate, idea, onClose, onOpen }: { hidePrivate: boolean; /** What an AI tool drafted. The owner still goes through every step. */ idea?: AiDraft; onClose: () => void; /** Files were created in a project that the app shows. */ onOpen: (path: string) => void }) {
  const [stage, setStage] = useState<Stage>("folder");
  const [folder, setFolder] = useState<Folder | null>(null);
  const [survey, setSurvey] = useState<Survey | null>(null);
  // the questions can save and close in one step, before this is drawn again
  const latest = useRef<Survey | null>(null);
  const keep = (s: Survey | null) => { latest.current = s; setSurvey(s); };
  const [about, setAbout] = useState<About>(() => (idea ? aboutOf(idea) : emptyAbout()));
  const start = useRef(idea ? JSON.stringify(aboutOf(idea)) : null);
  /** Closing would lose words of the owner. Those of the AI are still in its draft. */
  const unsaved = () => (start.current === null ? wrote(about, folder?.name ?? "") : JSON.stringify(about) !== start.current);
  const [notLinked, setNotLinked] = useState<string | null>(null);
  const [draft, setDraft] = useState<Draft | null>(null);
  const [made, setMade] = useState<Created | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [leaving, setLeaving] = useState(false);
  const head = useRef<HTMLHeadingElement>(null);
  useEffect(() => { head.current?.focus(); }, [stage]);

  const p = folder?.project ?? null;
  const run = async (f: () => Promise<void>) => {
    setBusy(true); setError(null);
    try { await f(); } catch (e) { setError(said(e)); } finally { setBusy(false); }
  };
  const look = (path: string) => run(async () => {
    const found = await api.newProjectFolder(path);
    const answers = found.project && await api.survey(found.project);
    if (!idea && found.path !== folder?.path) setAbout((a) => moved(a, folder?.name ?? "", found.name));
    setFolder(found); keep(answers); setDraft(null);
  });
  const choose = async () => { const path = await api.pickFolder().catch((e) => { setError(said(e)); return null; }); if (path) await look(path); };
  const go = (to: Stage) => { setError(null); setLeaving(false); setStage(to); };
  const preview = () => run(async () => { setDraft(await api.previewProjectFiles(p!, about, null)); setStage("preview"); });
  const create = () => run(async () => { const m = await api.createProjectFiles(p!, about, null, draft!.digest);
    setNotLinked(await markUsed(idea, m.error, p!.path, api.linkAiDraft));
    setMade(m); setStage("done"); });
  /** Every file was there already, so nothing is created: the owner says that the draft is about this project. */
  const adopt = () => run(async () => { await api.linkAiDraft(idea!.id, p!.path); if (folder!.listed) onOpen(p!.path); else onClose(); });
  const close = () => {
    if (busy) return;
    if (stage === "done") { if (folder!.listed) onOpen(p!.path); else onClose(); return; }
    // only its own button loses the text, not a second Escape or click
    if (leaving) return;
    if (unsaved()) { setLeaving(true); return; }
    onClose();
  };

  if (stage === "questions" && p && survey) {
    // the questions are a dialog of their own; every answer is saved as it is given
    return <SurveyDialog p={p} survey={survey} suggested={idea?.answers} onSaved={keep} onClose={() => { const s = latest.current ?? survey; go(openCount(s) || !s.accepted ? "folder" : "about"); }} />;
  }
  const answered = !!survey?.accepted && openCount(survey) === 0;
  return (
    <Modal label="New project" contentKey={`${stage}${leaving}`} onClose={close} lead={<b>{STEP[stage] ?? "New project"}</b>}>
      <div className="survey newp">
        {/* on top: the page starts there again when this shows */}
        {leaving && (
          <div className="newp-git" role="alert">
            <p><b>What you wrote about the project is not saved.</b> Your answers to the questions are.</p>
            <div className="survey-acts"><Button variant="primary" onClick={() => setLeaving(false)}>Keep editing</Button><Button onClick={onClose}>Close and lose it</Button></div>
          </div>
        )}
        {hidePrivate ? <p>Turn off &quot;Hide private&quot; first: this shows the folder, your answers and the files.</p>
          : stage === "folder" ? (
            <>
              <h3 ref={head} tabIndex={-1}>Where will the project live?</h3>
              {idea && <p><b>{idea.name}</b> was drafted by an AI tool. You confirm each answer and text yourself; nothing is decided yet.</p>}
              <p>Choose a folder that is a Git repository, new or already under way. Then answer a few questions, and the app drafts the files a project should start with. You see every file before anything is written.</p>
              <div><Button variant={folder ? "default" : "primary"} disabled={busy || !isDesktop} onClick={choose}>{folder ? "Choose another folder" : "Choose folder…"}</Button></div>
              {!isDesktop && <p className="muted small">Choosing a folder needs the desktop app.</p>}
              {folder && <p><b>{folder.name}</b><br /><span className="muted small">{folder.path}</span></p>}
              {folder && !p && (folder.inside
                ? <p role="alert">⚠ This folder is a part of another repository, {folder.inside}. Choose a folder outside it.</p>
                : (
                  <div className="newp-git" role="alert">
                    <p>⚠ This folder has no Git yet. Git keeps every version of your files, so that a mistake can be undone. Open a terminal in the folder and run:</p>
                    <pre className="starterbox" tabIndex={0}>git init</pre>
                    <Button variant="primary" disabled={busy} onClick={() => look(folder.path)}>Check again</Button>
                  </div>
                ))}
              {p && survey && <p>{startText(survey)}</p>}
            </>
          ) : stage === "about" ? <AboutForm about={about} byAi={!!idea && wroteAbout(idea)} head={head} onChange={(a) => { setAbout(a); setLeaving(false); }} />
          : stage === "preview" && draft ? <Files draft={draft} head={head} />
          : made && p ? <Done made={made} steps={nextSteps(made.created, p, survey?.answers.kind?.choice === "docs", folder!.listed, !!draft?.envOpen)} head={head} /> : null}
        {notLinked && stage === "done" && <p role="alert">⚠ The files are there, but the AI draft could not be marked as used, so it still shows as open: {notLinked}</p>}
        {error && <Flash variant="danger"><span role="alert">{error}</span></Flash>}
        {!hidePrivate && !leaving && (
          <div className="survey-acts">
            {stage === "folder" && p && survey && <Button variant="primary" disabled={busy} onClick={() => go(answered ? "about" : "questions")}>{answered ? "Go on" : "Go on to the questions"}</Button>}
            {stage === "folder" && p && answered && <Button disabled={busy} onClick={() => go("questions")}>Change answers</Button>}
            {stage === "about" && <Button variant="primary" disabled={busy || missing(about).length > 0} onClick={preview}>{busy ? "Preparing…" : "Show the files"}</Button>}
            {stage === "about" && <Button disabled={busy} onClick={() => go("folder")}>Back</Button>}
            {stage === "preview" && draft && newFiles(draft).length > 0 && <Button variant="primary" disabled={busy} onClick={create}>{busy ? "Creating…" : `Create ${newFiles(draft).length} ${newFiles(draft).length === 1 ? "file" : "files"}`}</Button>}
            {stage === "preview" && idea && draft && newFiles(draft).length === 0 && <Button variant="primary" disabled={busy} onClick={adopt}>Use this project for the draft</Button>}
            {stage === "preview" && <Button disabled={busy} onClick={() => go("about")}>Back</Button>}
            {stage === "done" && <Button variant="primary" onClick={close}>{folder!.listed ? "Open the project" : "Close"}</Button>}
          </div>
        )}
      </div>
    </Modal>
  );
}

type Head = React.Ref<HTMLHeadingElement>;

export function AboutForm({ about: a, only, byAi, head, onChange }: { about: About; /** An AI tool wrote some of it. */ byAi?: boolean; /** The files that will be made; without it all of them. */ only?: string[]; head?: Head; onChange: (a: About) => void }) {
  const area = (key: "purpose" | "users" | "notFor", label: string, hint: string) => (
    <label className="survey-own">
      <span><b>{label}</b><span className="hsub"> {hint}</span></span>
      <GrowText maxLength={MAX_TEXT} value={a[key]} onText={(s) => onChange({ ...a, [key]: s })} />
    </label>
  );
  const goal = (n: number, part: Partial<About["goals"][number]>) => onChange({ ...a, goals: a.goals.map((g, i) => (i === n ? { ...g, ...part } : g)) });
  const gaps = missing(a, only);
  return (
    <>
      <h3 ref={head} tabIndex={-1}>What is it about?</h3>
      {byAi && <p role="note"><b>An AI tool wrote this.</b> Read every line and change what is not right: it becomes what your project says about itself.</p>}
      <p>A sentence or two is enough. This goes into the project's files, which everyone can read if the repository is public. Never put a password or key here.</p>
      <label className="survey-own"><b>Name</b><TextInput block maxLength={MAX_NAME} value={a.name} onChange={(e) => onChange({ ...a, name: e.target.value })} /></label>
      {asksPurpose(only) && area("purpose", "What is it for?", "The problem it solves.")}
      {asksPurpose(only) && area("users", "Who uses it?", "For example customers, your team or only you.")}
      {asksPurpose(only) && area("notFor", "What will it not do?", "An AI then does not add it by itself.")}
      {asksGoals(only) && <div className="survey-own" role="group" aria-label="Goals">
        <span><b>Goals</b><span className="hsub"> What it should reach, and how you will know that it works.</span></span>
        {a.goals.map((g, n) => (
          <div className="newp-goal" key={n}>
            <GrowText oneLine maxLength={MAX_LINE} aria-label={`Goal ${n + 1}`} placeholder="For example: ordering is quick" value={g.text} onText={(text) => goal(n, { text })} />
            <GrowText oneLine maxLength={MAX_LINE} aria-label={`How you know that goal ${n + 1} works`} placeholder="For example: five people order in under a minute" value={g.check} onText={(check) => goal(n, { check })} />
            {a.goals.length > 1 && <Button aria-label={`Remove goal ${n + 1}`} onClick={() => onChange({ ...a, goals: a.goals.filter((_, i) => i !== n) })}>Remove</Button>}
          </div>
        ))}
        {a.goals.length < MAX_GOALS && <div><Button onClick={() => onChange({ ...a, goals: [...a.goals, { text: "", check: "" }] })}>Add a goal</Button></div>}
      </div>}
      {gaps.length > 0 && <p className="muted small" role="status">Still to fill in: {gaps.join(", ")}.</p>}
    </>
  );
}

export function Files({ draft, head }: { draft: Draft; head?: Head }) {
  const fresh = newFiles(draft), kept = draft.files.filter((f) => f.there);
  return (
    <>
      <h3 ref={head} tabIndex={-1}>{fresh.length ? "These files will be created" : "Every file is already there"}</h3>
      <p>{fresh.length ? "Open one to read it, exactly as it will be written. No file that exists is changed, and nothing is committed or sent to GitHub." : "There is nothing to create."}</p>
      {fresh.length > 0 && <div className="newp-files">{fresh.map((f) => <details key={f.path}><summary>{f.path}</summary><pre className="starterbox" tabIndex={0}>{f.text}</pre></details>)}</div>}
      {kept.length > 0 && (
        <>
          <h3>Kept as they are</h3>
          <ul className="survey-list">{kept.map((f) => <li key={f.path}><span className="hbody"><span className="htitle">{f.there}</span>{f.there !== f.path && <span className="hsub">Used in place of {f.path}</span>}</span></li>)}</ul>
        </>
      )}
    </>
  );
}

export function Done({ made, steps, head }: { made: Created; steps: Step[]; head?: Head }) {
  return (
    <>
      <h3 ref={head} tabIndex={-1}>{made.error ? "Not every file could be created" : `${made.created.length} ${made.created.length === 1 ? "file was" : "files were"} created`}</h3>
      {made.error && <p role="alert">⚠ It stopped here: {made.error}. {made.created.length ? `Created before that: ${made.created.join(", ")}.` : "No file was finished."}</p>}
      {made.notNoted && <p role="alert">⚠ The files are there, but the project&apos;s record has no line about them: {made.notNoted}</p>}
      <p><b>What is left for you</b></p>
      <ol className="newp-steps">{steps.map((s) => <li key={s.text}>{s.text}{s.command && <pre className="starterbox" tabIndex={0}>{s.command}</pre>}</li>)}</ol>
    </>
  );
}
