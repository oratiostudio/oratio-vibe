import { Button } from "@primer/react";
import { useEffect, useRef, useState } from "react";
import { api } from "../lib/api";
import { answerText, asked, isAnswered, MAX_ANSWER, namesOf, nextOpen, NOTICE, openCount, step, type Survey, type SurveyQuestion } from "../lib/survey";
import type { Project } from "../lib/types";
import { Modal } from "./Modal";

/** The questions, one at a time. Each answer is saved when "Save" is pressed, so it can be closed and gone on with later. */
export function SurveyDialog({ p, survey, onSaved, onClose }: { p: Project; survey: Survey; onSaved: (s: Survey) => void; onClose: () => void }) {
  const [at, setAt] = useState<string | null>(() => nextOpen(survey, null) ?? asked(survey)[0].id);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const head = useRef<HTMLHeadingElement>(null);
  const list = asked(survey);
  const q = list.find((x) => x.id === at) ?? null;
  const page = !survey.accepted ? "notice" : q?.id ?? "end";
  // the keyboard and a screen reader follow to the new question
  useEffect(() => { head.current?.focus(); }, [page]);

  const save = (answer: Promise<Survey>, then: (s: Survey) => void) => {
    setBusy(true); setError(null);
    answer.then((s) => { onSaved(s); then(s); }, (e) => setError(String(e?.message ?? e))).finally(() => setBusy(false));
  };
  const go = (id: string | null) => { setError(null); setAt(id); };

  return (
    <Modal label="Questions about this project" contentKey={page} onClose={onClose} lead={<b>{page === "notice" ? "Before you start" : q ? `Question ${list.indexOf(q) + 1} of ${list.length}` : "Your answers"}</b>}>
      {page === "notice" ? (
        <div className="survey">
          <h3 ref={head} tabIndex={-1}>This way of working uses more tokens</h3>
          {NOTICE.map((t) => <p key={t}>{t}</p>)}
          <p className="muted small">Your answers are saved on this computer, in the record of {p.name}. Nothing is written into the project.</p>
          {error && <p role="alert">⚠ That could not be saved: {error}</p>}
          <div className="survey-acts"><Button variant="primary" disabled={busy} onClick={() => save(api.acceptSurvey(p), () => {})}>I understand, go on</Button><Button onClick={onClose}>Not now</Button></div>
        </div>
      ) : q ? (
        <QuestionForm
          key={q.id} q={q} survey={survey} busy={busy} error={error} head={head}
          onBack={step(survey, q.id, -1) ? () => go(step(survey, q.id, -1)) : undefined}
          onSkip={() => go(step(survey, q.id, 1))}
          onSave={(choice, text, names) => save(api.answerSurvey(p, q.id, choice, text, names), (s) => setAt(survey.answers[q.id] ? step(s, q.id, 1) : nextOpen(s, q.id)))}
        />
      ) : (
        <div className="survey">
          <h3 ref={head} tabIndex={-1}>{openCount(survey) ? `${openCount(survey)} of ${list.length} questions still have no answer` : "Every question has an answer"}</h3>
          <ul className="survey-list">
            {list.map((x) => (
              <li key={x.id}>
                <div className="hbody"><span className="htitle">{x.ask}</span><span className="hsub">{survey.answers[x.id] ? answerText(x, survey.answers[x.id]) : "Not answered yet"}{survey.answers[x.id] && !isAnswered(survey, x) && ". Say which ones."}</span></div>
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

export function QuestionForm({ q, survey, busy, error, head, onBack, onSkip, onSave }: {
  q: SurveyQuestion; survey: Survey; busy: boolean; error: string | null; head?: React.Ref<HTMLHeadingElement>;
  onBack?: () => void; onSkip: () => void; onSave: (choice: string | null, text: string | null, names: string[]) => void;
}) {
  const old = survey.answers[q.id];
  const [pick, setPick] = useState<string | null>(old ? old.choice ?? "own" : null);
  const [text, setText] = useState(old?.text ?? "");
  const [names, setNames] = useState(old?.names?.join("\n") ?? "");
  const which = q.choices.find((c) => c.id === pick)?.names;
  const own = pick === "own", length = [...text].length;
  const ready = own ? text.trim() !== "" && length <= MAX_ANSWER : pick !== null && (!which || namesOf(names).length > 0);
  return (
    <form className="survey" onSubmit={(e) => { e.preventDefault(); if (ready && !busy) onSave(own ? null : pick, own ? text : null, which ? namesOf(names) : []); }}>
      <h3 ref={head} tabIndex={-1} id="survey-ask">{q.ask}</h3>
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
          <textarea rows={3} value={names} onChange={(e) => setNames(e.target.value)} />
        </label>
      )}
      {own && (
        <label className="survey-own">
          <span>Your answer. Never put a password or key here.</span>
          <textarea rows={3} value={text} onChange={(e) => setText(e.target.value)} />
          {length > MAX_ANSWER && <span role="alert">⚠ {length} characters. At most {MAX_ANSWER} can be saved.</span>}
        </label>
      )}
      {error && <p role="alert">⚠ The answer could not be saved: {error}</p>}
      <div className="survey-acts">
        <Button type="submit" variant="primary" disabled={!ready || busy}>{busy ? "Saving…" : "Save"}</Button>
        <Button type="button" disabled={busy} onClick={onSkip}>{old ? "Next" : "Skip"}</Button>
        {onBack && <Button type="button" disabled={busy} onClick={onBack}>Back</Button>}
      </div>
    </form>
  );
}
