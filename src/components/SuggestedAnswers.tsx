import { Button } from "@primer/react";
import { useState } from "react";
import { answerText, split, type Survey, type SurveySuggestions, type WaitingAnswer } from "../lib/survey";

/** What a connected AI tool read out of the project, apart from what only the owner can answer. One click confirms what is shown. */
export function SuggestedAnswers({ survey, ai, name, onAllow, onConfirm, onAsk, onReread }: {
  survey: Survey; ai: SurveySuggestions; name: string;
  onAllow: (on: boolean) => Promise<void>; onConfirm: (shown: WaitingAnswer[]) => Promise<void>;
  /** Opens the questions, filled in with the suggestions. */ onAsk: () => void; onReread: () => void;
}) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const { filled, yours } = split(survey, ai.waiting);
  const run = (work: () => Promise<void>) => {
    setBusy(true); setError(null);
    work().catch((e) => setError(String((e as Error)?.message ?? e))).finally(() => setBusy(false));
  };
  return (
    <section className="panel aians" aria-label="Answers from your AI tool">
      <div className="ph"><h2>Answers from your AI tool</h2></div>
      <div className="pnote">
        <label className="ai-switch">
          <input type="checkbox" checked={ai.on} disabled={busy} onChange={(e) => { const on = e.target.checked; run(() => onAllow(on)); }} />
          <span><b>Let connected AI tools suggest survey answers</b><span className="hsub">For any project. A suggestion answers nothing until you confirm it.</span></span>
        </label>
      </div>
      {filled.length === 0 ? (
        ai.on && yours.length > 0 && <p className="pnote">Nothing is suggested yet. Ask your connected AI tool: &quot;Fill in the Oratio Vibe survey for {name} from the project&apos;s files.&quot;</p>
      ) : (
        <>
          <h3 className="hkind">Filled in by an AI tool: check each one</h3>
          <ul className="survey-list">
            {filled.map(({ q, a }) => (
              <li key={q.id}>
                <div className="hbody"><span className="htitle">{q.ask}</span><span className="hsub">{answerText(q, { ...a, at: "" })}</span><span className="hsub muted">AI suggestion, because: {a.why}</span></div>
              </li>
            ))}
          </ul>
          <div className="survey-acts">
            {survey.accepted
              ? <Button variant="primary" disabled={busy} onClick={() => run(() => onConfirm(filled.map((f) => f.a)))}>{filled.length === 1 ? "Confirm this answer" : `Confirm all ${filled.length}`}</Button>
              : <Button variant="primary" onClick={onAsk}>Read the notice first</Button>}
            {survey.accepted && <Button disabled={busy} onClick={onAsk}>Change one</Button>}
          </div>
          {yours.length > 0 && (
            <>
              <h3 className="hkind">Only you can answer</h3>
              <ul className="survey-list">{yours.map((q) => <li key={q.id}><div className="hbody"><span className="htitle">{q.ask}</span></div></li>)}</ul>
            </>
          )}
        </>
      )}
      {ai.on && <div className="survey-acts"><Button disabled={busy} onClick={onReread}>Look for new suggestions</Button></div>}
      {error && <p role="alert">⚠ That did not work: {error}</p>}
    </section>
  );
}
