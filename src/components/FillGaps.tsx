import { Button, Flash } from "@primer/react";
import { useEffect, useRef, useState } from "react";
import { api } from "../lib/api";
import { addedSteps, gapsOf, hasGaps, needsAnswers, rowsText, type Gaps } from "../lib/gaps";
import { emptyAbout, missing, newFiles, wrote, type About, type Created, type Draft } from "../lib/newProject";
import type { Need } from "../lib/readiness";
import { asked, isAnswered, openCount, type Survey } from "../lib/survey";
import type { Project } from "../lib/types";
import { Modal } from "./Modal";
import { AboutForm, Done, Files } from "./NewProject";
import { SurveyDialog } from "./Survey";
import { useCopy } from "./ui";

type Stage = "gaps" | "questions" | "about" | "preview" | "done";
const said = (e: unknown) => String((e as Error)?.message ?? e);

/** The files not picked, without those that ask for text already typed: the form hides the fields of a file that is not picked. */
export const keptLeft = (a: About, left: string[]): string[] => left.filter((f) => !(
  (f === "docs/DESIGN.md" && [a.purpose, a.users, a.notFor].some((t) => t.trim())) || (f === "GOALS.md" && a.goals.some((g) => g.text.trim() || g.check.trim()))
));

/** Where "Keep editing" goes, so that the text is in view. The list of gaps has none of it: it goes where its button does. Null: stay. */
export const keepEditing = (stage: Stage, picked: number, asks: boolean): Stage | null => (stage === "gaps" && picked > 0 ? (asks ? "questions" : "about") : null);

/** What a project under way lacks, and what to do about it. Nothing is written into the project before the owner says yes, after a preview. */
export function FillGaps({ p, needs, survey, onSaved, onMade, onGuardrails, onAsk, onAdd, onClose }: {
  p: Project; /** Open the survey at this question. */ onAsk: (question: string) => void; needs: Need[]; survey: Survey; onSaved: (s: Survey) => void; /** Files were created. */ onMade: () => void; onGuardrails: () => void; /** Add these as work items. */ onAdd?: (items: string[]) => void; onClose: () => void;
}) {
  const [stage, setStage] = useState<Stage>("gaps");
  const [lacking, setLacking] = useState<string[] | null>(null);
  // all are picked at first
  const [left, setLeft] = useState<string[]>([]);
  const latest = useRef(survey);
  latest.current = survey;
  const [about, setAbout] = useState<About>(emptyAbout(p.name));
  const [draft, setDraft] = useState<Draft | null>(null);
  const [made, setMade] = useState<Created | null>(null);
  /** The question whether to write is open. */
  const [asking, setAsking] = useState(false);
  const write = useRef<HTMLButtonElement>(null);
  const declined = useRef(false);
  // "Not now": back to the button that asked
  useEffect(() => { if (!asking && declined.current) { declined.current = false; write.current?.focus(); } }, [asking]);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [leaving, setLeaving] = useState<(() => void) | null>(null);
  const head = useRef<HTMLHeadingElement>(null);
  useEffect(() => { head.current?.focus(); }, [stage, lacking]);
  useEffect(() => {
    let live = true;
    api.lackingFiles(p).then((f) => { if (live) setLacking(f); }, (e) => { if (live) { setLacking([]); setError(said(e)); } });
    return () => { live = false; };
  }, [p.path]); // eslint-disable-line react-hooks/exhaustive-deps

  const gaps = lacking && gapsOf(needs, lacking);
  const only = (gaps?.files ?? []).map((f) => f.path).filter((f) => !left.includes(f));
  const asks = needsAnswers(only) && (!survey.accepted || openCount(survey) > 0);
  const go = (to: Stage) => { setError(null); setLeaving(null); setAsking(false); setStage(to); };
  const run = async (f: () => Promise<void>) => {
    setBusy(true); setError(null);
    try { await f(); } catch (e) { setError(said(e)); } finally { setBusy(false); }
  };
  const preview = () => run(async () => { setDraft(await api.previewProjectFiles(p, about, only)); setStage("preview"); });
  const create = () => run(async () => { const m = await api.createProjectFiles(p, about, only, draft!.digest); if (m.created.length) onMade(); setMade(m); setStage("done"); }).finally(() => setAsking(false));
  /** Where the owner goes when the text on the form may be lost. */
  const leave = (to: () => void) => {
    // only its own button loses the text, not a second Escape or click
    if (busy || leaving) return;
    if (stage !== "done" && wrote(about, p.name)) { setLeaving(() => to); return; }
    to();
  };
  const close = () => leave(onClose);
  const stay = () => {
    const back = stage === "gaps" ? keptLeft(about, left) : left;
    const picked = (gaps?.files ?? []).map((f) => f.path).filter((f) => !back.includes(f));
    const to = keepEditing(stage, picked.length, needsAnswers(picked) && (!survey.accepted || openCount(survey) > 0));
    setLeft(back);
    setAsking(false);
    if (to) go(to); else setLeaving(null);
  };

  if (stage === "questions") {
    return <SurveyDialog p={p} survey={survey} onSaved={(s) => { latest.current = s; onSaved(s); }} onClose={() => { const s = latest.current; go(openCount(s) || !s.accepted ? "gaps" : "about"); }} />;
  }
  const fresh = draft ? newFiles(draft).length : 0;
  return (
    <Modal label="Fill the gaps" contentKey={`${stage}${!!leaving}`} onClose={close} lead={<b>Fill the gaps</b>}>
      <div className="survey newp">
        {/* on top: the page starts there again when this shows */}
        {leaving && (
          <div className="newp-git" role="alert">
            <p><b>What you wrote about the project is not saved.</b></p>
            <div className="survey-acts"><Button variant="primary" onClick={stay}>Keep editing</Button><Button onClick={leaving}>Leave and lose it</Button></div>
          </div>
        )}
        {stage === "gaps" ? (gaps ? <GapList gaps={gaps} left={left} asks={asks} head={head} survey={survey} onAsk={(q) => leave(() => onAsk(q))} onLeft={setLeft} onDraft={() => go(asks ? "questions" : "about")} onGuardrails={() => leave(onGuardrails)} onAdd={onAdd && ((items) => leave(() => onAdd(items)))} /> : <p role="status">Looking at the files…</p>)
          : stage === "about" ? <AboutForm about={about} only={only} head={head} onChange={(a) => { setAbout(a); setLeaving(null); }} />
          : stage === "preview" && draft ? <Files draft={draft} head={head} />
          : made ? <Done made={made} steps={addedSteps(made.created, p, !!draft?.envOpen)} head={head} /> : null}
        {error && <Flash variant="danger"><span role="alert">{error}</span></Flash>}
        {!leaving && stage === "preview" && asking && fresh > 0 && <WriteAsk files={fresh} pr={!!(p.remote && p.head)} busy={busy} onYes={create} onNo={() => { declined.current = true; setAsking(false); }} />}
        {!leaving && stage !== "gaps" && !(stage === "preview" && asking) && (
          <div className="survey-acts">
            {stage === "about" && <Button variant="primary" disabled={busy || missing(about, only).length > 0} onClick={preview}>{busy ? "Preparing…" : "Show the files"}</Button>}
            {stage === "about" && <Button disabled={busy} onClick={() => go("gaps")}>Back</Button>}
            {stage === "preview" && fresh > 0 && <Button ref={write} variant="primary" onClick={() => { setError(null); setAsking(true); }}>{`Write ${fresh} ${fresh === 1 ? "file" : "files"}…`}</Button>}
            {stage === "preview" && <Button disabled={busy} onClick={() => go("about")}>Back</Button>}
            {stage === "done" && <Button variant="primary" onClick={close}>Back to the list</Button>}
          </div>
        )}
      </div>
    </Modal>
  );
}

/** Asked before anything is written. `pr`: the project has a remote and a commit, so a pull request can follow. */
export function WriteAsk({ files, pr, busy, onYes, onNo }: { files: number; pr: boolean; busy: boolean; onYes: () => void; onNo: () => void }) {
  const n = `${files} ${files === 1 ? "file" : "files"}`;
  const head = useRef<HTMLParagraphElement>(null);
  // the button that was pressed is gone
  useEffect(() => { head.current?.focus(); head.current?.parentElement?.scrollIntoView({ block: "nearest" }); }, []);
  return (
    <div className="newp-git" role="group" aria-label="Write the files?">
      <p ref={head} tabIndex={-1}><b>Write {n} into the project&apos;s folder?</b></p>
      <p>{pr ? "Most repositories take changes only through a pull request. The app does not commit, push or open one: after writing, it shows the commands for a new branch, and you open the pull request." : "The app does not commit or push them. After writing, it shows the commands to save them in Git."}</p>
      <div className="survey-acts"><Button variant="primary" disabled={busy} onClick={onYes}>{busy ? "Writing…" : `Yes, write ${n}`}</Button><Button disabled={busy} onClick={onNo}>Not now</Button></div>
    </div>
  );
}

export function GapList({ gaps, left, asks, head, survey, onAsk, onLeft, onDraft, onGuardrails, onAdd }: { gaps: Gaps; /** Files not picked. */ left: string[]; /** The picked files need answers first. */ asks: boolean; head?: React.Ref<HTMLHeadingElement>; survey: Survey; onAsk: (question: string) => void; onLeft: (left: string[]) => void; onDraft: () => void; onGuardrails: () => void; onAdd?: (items: string[]) => void }) {
  const c = useCopy();
  const picked = gaps.files.filter((f) => !left.includes(f.path)).length;
  // the question of a need that is still open, else its first one
  const questionOf = (need: string) => { const all = asked(survey).filter((q) => q.need === need); return (all.find((q) => !isAnswered(survey, q)) ?? all[0])?.id; };
  if (!hasGaps(gaps)) return <><h3 ref={head} tabIndex={-1}>Nothing here can be filled in</h3><p>Nothing that the app can help with was seen to be missing. A recommended one that is &quot;not checked&quot; may still be open.</p></>;
  return (
    <>
      <h3 ref={head} tabIndex={-1}>What is missing, and who can put it right</h3>
      <p>Work that is under way can go on. No file that exists is changed.</p>
      {gaps.unsure.length > 0 && (
        <section>
          <h4>Could not be checked</h4>
          <p className="hsub">These are required, so new items wait for them too.</p>
          <ul className="survey-list">
            {gaps.unsure.map((u) => {
              const q = questionOf(u.id);
              return (
                <li key={u.id}>
                  <div className="hbody"><span className="htitle">{u.ask}</span><span className="hsub">{u.detail}</span></div>
                  {u.id === "protected" && <Button aria-label={`See Guardrails: ${u.ask}`} onClick={onGuardrails}>See Guardrails</Button>}
                  {q && <Button aria-label={`Answer: ${u.ask}`} onClick={() => onAsk(q)}>{survey.answers[q] ? "Change the answer" : "Answer"}</Button>}
                </li>
              );
            })}
          </ul>
        </section>
      )}
      {gaps.files.length > 0 && (
        <fieldset className="gap-files">
          <legend>Files the app can draft</legend>
          <p className="hsub">You see each one before it is created.{asks && " Some of them say what you decided, so a few questions come first."}</p>
          {gaps.files.map((f) => (
            <label key={f.path}>
              <input type="checkbox" checked={!left.includes(f.path)} onChange={(e) => onLeft(e.target.checked ? left.filter((x) => x !== f.path) : [...left, f.path])} />
              <span><b>{f.path}</b><span className="hsub">{f.ask}</span></span>
            </label>
          ))}
          <Button variant="primary" disabled={!picked} onClick={onDraft}>{asks ? "Go on to the questions" : `Draft ${picked} ${picked === 1 ? "file" : "files"}`}</Button>
        </fieldset>
      )}
      {gaps.owner.length > 0 && (
        <section>
          <h4>Only you can do</h4>
          <ul className="survey-list">
            {gaps.owner.map((o) => (
              <li key={o.id}>
                <div className="hbody"><span className="htitle">{o.ask}</span>{o.github && <span className="hsub">In the repository&apos;s settings on GitHub:</span>}{o.steps.map((s) => <span className="hsub" key={s}>{s}</span>)}</div>
                {o.github && <Button aria-label={`See Guardrails: ${o.ask}`} onClick={onGuardrails}>See Guardrails</Button>}
              </li>
            ))}
          </ul>
        </section>
      )}
      {gaps.rows.length > 0 && (
        <section>
          <h4>Work for an agent</h4>
          <p className="hsub">Add these to your roadmap if you agree. You see the change before it is saved.</p>
          <ul className="survey-list">{gaps.rows.map((r) => <li key={r}><span>{r}</span></li>)}</ul>
          <div className="survey-acts">
            {onAdd && <Button variant="primary" onClick={() => onAdd(gaps.rows)}>Add to the roadmap</Button>}
            <Button onClick={() => c.copy("rows", rowsText(gaps.rows))}>{c.done === "rows" ? "Copied ✓" : `Copy ${gaps.rows.length === 1 ? "it" : "them"} as roadmap lines`}</Button>
          </div>
        </section>
      )}
    </>
  );
}
