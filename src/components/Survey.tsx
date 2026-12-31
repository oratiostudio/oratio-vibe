import { Button } from "@primer/react";
import { useCallback, useEffect, useRef, useState } from "react";
import { asSuggested, type Suggested } from "../lib/aiDrafts";
import { api } from "../lib/api";
import { answerText, asked, isAnswered, isChanged, MAX_ANSWER, namesOf, nextOpen, NOTICE, openCount, step, type Survey, type SurveyQuestion } from "../lib/survey";
import type { Project } from "../lib/types";
import { Modal } from "./Modal";
import { GrowText } from "./ui";

/** The questions, one at a time. Each answer is saved on its own, so it can be closed and gone on with later. Leaving a changed answer asks first. */
export function SurveyDialog({ p, survey, suggested, start, onSaved, onClose }: { p: Project; survey: Survey; /** The question to open at. */ start?: string; /** By question: what an AI tool suggests. Only Save makes it an answer. */ suggested?: Record<string, Suggested>; onSaved: (s: Survey) => void; onClose: () => void }) {
  const [at, setAt] = useState<string | null>(() => start ?? nextOpen(survey, null) ?? asked(survey)[0].id);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const head = useRef<HTMLHeadingElement>(null);
  const changed = useRef(false);
  /** Where the owner was going when a changed answer was not saved. */
  const [leaving, setLeaving] = useState<{ go: (s: Survey) => void } | null>(null);
  const list = asked(survey);
  const q = list.find((x) => x.id === at) ?? null;
  const page = !survey.accepted ? "notice" : q?.id ?? "end";
  // the keyboard and a screen reader follow to the new question
  useEffect(() => { head.current?.focus(); }, [page]);

  const save = (answer: Promise<Survey>, then: (s: Survey) => void) => {
    setBusy(true); setError(null);
    answer.then((s) => { onSaved(s); then(s); }, (e) => setError(String(e?.message ?? e))).finally(() => setBusy(false));
  };
  const go = (id: string | null) => { setError(null); setLeaving(null); setAt(id); };
  const leave = (to: (s: Survey) => void) => { if (changed.current && !busy) setLeaving({ go: to }); else to(survey); };
  const onDraft = useCallback((is: boolean) => { changed.current = is; setLeaving(null); }, []);

  return (
    <Modal label="Questions about this project" contentKey={page} onClose={() => leave(onClose)} lead={<b>{page === "notice" ? "Before you start" : q ? `Question ${list.indexOf(q) + 1} of ${list.length}` : "Your answers"}</b>}>
      {page === "notice" ? (
        <div className="survey">
          <h3 ref={head} tabIndex={-1}>This way of working uses more tokens</h3>
          {NOTICE.map((t) => <p key={t}>{t}</p>)}
          <p className="muted small">Your answers are saved on this computer, in the record of {p.name}. They go into the project&apos;s files only if you create those with New project or Fill the gaps, which show them to you first.</p>
          {error && <p role="alert">⚠ That could not be saved: {error}</p>}
          <div className="survey-acts"><Button variant="primary" disabled={busy} onClick={() => save(api.acceptSurvey(p), () => {})}>I understand, go on</Button><Button onClick={onClose}>Not now</Button></div>
        </div>
      ) : q ? (
        <QuestionForm
          key={q.id} q={q} survey={survey} suggestion={suggested?.[q.id]} busy={busy} error={error} head={head}
          onBack={step(survey, q.id, -1) ? () => leave((s) => go(step(s, q.id, -1))) : undefined}
          onSkip={() => leave((s) => go(step(s, q.id, 1)))}
          onDraft={onDraft}
          leaving={leaving ? { discard: () => leaving.go(survey), stay: () => { setLeaving(null); head.current?.focus(); } } : undefined}
          onSave={(choice, text, names, byAi) => save(api.answerSurvey(p, q.id, choice, text, names, byAi), leaving?.go ?? ((s) => go(survey.answers[q.id] ? step(s, q.id, 1) : nextOpen(s, q.id))))}
        />
      ) : (
        <div className="survey">
          <h3 ref={head} tabIndex={-1}>{openCount(survey) ? `${openCount(survey)} of ${list.length} questions still have no answer` : "Every question has an answer"}</h3>
          <ul className="survey-list">
            {list.map((x) => (
              <li key={x.id}>
                <div className="hbody"><span className="htitle">{x.ask}</span><span className="hsub">{survey.answers[x.id] ? `${answerText(x, survey.answers[x.id])}${survey.answers[x.id].suggested ? " (suggested by an AI tool, saved by you)" : ""}` : "Not answered yet"}{survey.answers[x.id] && !isAnswered(survey, x) && ". Say which ones."}</span></div>
                <Button aria-label={`${survey.answers[x.id] ? "Change" : "Answer"}: ${x.ask}`} onClick={() => go(x.id)}>{survey.answers[x.id] ? "Change" : "Answer"}</Button>
              </li>
            ))}
          </ul>
          <div className="survey-acts"><Button variant="primary" onClick={onClose}>Done</Button></div>
        </div>
      )}
    </Modal>
  );
}

export function QuestionForm({ q, survey, suggestion, busy, error, head, onBack, onSkip, onSave, onDraft, leaving }: {
  q: SurveyQuestion; survey: Survey; /** Filled in while there is no answer. */ suggestion?: Suggested; busy: boolean; error: string | null; head?: React.Ref<HTMLHeadingElement>;
  onBack?: () => void; onSkip: () => void; onSave: (choice: string | null, text: string | null, names: string[], suggested: boolean) => void;
  /** On every edit: whether it differs from the saved answer. */ onDraft?: (changed: boolean) => void;
  /** Set while the owner is asked what to do with a changed answer. */ leaving?: { discard: () => void; stay: () => void };
}) {
  const old = survey.answers[q.id];
  // one of another version of the app is left out
  const hint = !old && suggestion && (suggestion.choice === null || q.choices.some((c) => c.id === suggestion.choice)) ? suggestion : undefined;
  const from = old ?? hint;
  const [pick, setPick] = useState<string | null>(from ? from.choice ?? "own" : null);
  const [text, setText] = useState(from?.text ?? "");
  const [names, setNames] = useState(from?.names?.join("\n") ?? "");
  const which = q.choices.find((c) => c.id === pick)?.names;
  const own = pick === "own", length = [...text].length;
  const ready = own ? text.trim() !== "" && length <= MAX_ANSWER : pick !== null && (!which || namesOf(names).length > 0);
  const changed = isChanged(hint ? { ...hint, at: "" } : old, pick, text, which ? names : "");
  useEffect(() => { onDraft?.(changed); }, [onDraft, changed, pick, text, names]);
  useEffect(() => () => onDraft?.(false), [onDraft]);
  const ask = useRef<HTMLParagraphElement>(null);
  const asking = !!leaving;
  useEffect(() => { if (asking) ask.current?.focus(); }, [asking]);
  return (
    <form className="survey" onSubmit={(e) => { e.preventDefault(); if (ready && !busy) onSave(own ? null : pick, own ? text : null, which ? namesOf(names) : [], asSuggested(hint, pick, text, which ? names : "")); }}>
      <h3 ref={head} tabIndex={-1} id="survey-ask">{q.ask}</h3>
      {hint && <p role="note"><b>An AI tool suggests the answer below.</b> It counts only once you press Save. Change it if it is not right.</p>}
      <div role="radiogroup" aria-labelledby="survey-ask" className="survey-picks">
        {q.choices.map((c) => (
          <label key={c.id}>
            <input type="radio" name="survey" checked={pick === c.id} onChange={() => setPick(c.id)} />
            <span><b>{c.label}</b>{c.recommended && <span className="muted small"> Recommended</span>}<span className="hsub">{c.means}</span></span>
          </label>
        ))}
        <label>
          <input type="radio" name="survey" checked={own} onChange={() => setPick("own")} />
          <span><b>Something else</b><span className="hsub">Say it in your own words.</span></span>
        </label>
      </div>
      {which && (
        <label className="survey-own">
          <span>{which}</span>
          <GrowText value={names} onText={setNames} />
        </label>
      )}
      {own && (
        <label className="survey-own">
          <span>Your answer. Never put a password or key here.</span>
          <GrowText value={text} onText={setText} />
          {length > MAX_ANSWER && <span role="alert">⚠ {length} characters. At most {MAX_ANSWER} can be saved.</span>}
        </label>
      )}
      {error && <p role="alert">⚠ The answer could not be saved: {error}</p>}
      {leaving && <p ref={ask} tabIndex={-1} role="alert"><b>This answer is not saved.</b>{!ready && (own && length > MAX_ANSWER ? " It is too long, so it cannot be saved yet." : " It is not complete, so it cannot be saved yet.")}</p>}
      <div className="survey-acts">
        <Button type="submit" variant="primary" disabled={!ready || busy}>{busy ? "Saving…" : "Save"}</Button>
        {leaving ? (
          <>
            <Button type="button" disabled={busy} onClick={leaving.discard}>Do not save</Button>
            <Button type="button" disabled={busy} onClick={leaving.stay}>Keep editing</Button>
          </>
        ) : (
          <>
            {/* with a changed answer, going on saves it */}
            <Button type={old && changed && ready ? "submit" : "button"} disabled={busy} onClick={old && changed && ready ? undefined : onSkip}>{old ? "Next" : "Skip"}</Button>
            {onBack && <Button type="button" disabled={busy} onClick={onBack}>Back</Button>}
          </>
        )}
      </div>
    </form>
  );
}
