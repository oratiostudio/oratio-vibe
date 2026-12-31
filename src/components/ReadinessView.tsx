import { Button, Flash } from "@primer/react";
import { useEffect, useRef, useState } from "react";
import { api } from "../lib/api";
import { pageStamp } from "../lib/cache";
import { guardProblem } from "../lib/guardrails";
import { hideAnswers, keepGithub, NEED_MARK, NEED_QUESTIONS, needsOf, readyText, type Need } from "../lib/readiness";
import { MAX_ANSWER, startLabel, startText, type Survey, type SurveySuggestions } from "../lib/survey";
import type { Project } from "../lib/types";
import { useCached } from "../lib/useCached";
import { FillGaps } from "./FillGaps";
import { Freshness } from "./Freshness";
import { SuggestedAnswers } from "./SuggestedAnswers";
import { SurveyDialog } from "./Survey";

type Aside = (need: string, on: boolean, why: string) => Promise<void>;

/** What the project should have before new work starts. The files' part is there at once; GitHub's part follows. Nothing in the project is changed. */
export function ReadinessView({ p, useGh, masked, onGuardrails, onChanged, onAdd, answered = 0 }: { /** Counts answers saved elsewhere on the page. */ answered?: number; p: Project; useGh: boolean; masked: boolean; onGuardrails: () => void; /** Add these as work items. */ onAdd?: (items: string[]) => void; /** Something was saved that the project's card shows too. */ onChanged: () => void }) {
  const { entry, refresh } = useCached<Need[]>(`readiness:${useGh}:${p.path}`, {
    scope: p.path,
    stamp: `${pageStamp(p)} ${JSON.stringify(p.readiness ?? [])}`,
    read: () => api.readiness(p, useGh).then(({ needs, github }) => ({ value: needs, readAt: Date.now(), problem: github ? guardProblem({ github }) : undefined })),
    keep: keepGithub,
  });
  const [survey, setSurvey] = useState<Survey | null>(null);
  const [unread, setUnread] = useState<string | null>(null);
  /** The survey is open: at this question, or with `true` where it would start by itself. */
  const [asking, setAsking] = useState<boolean | string>(false);
  const [filling, setFilling] = useState(false);
  const saved = useRef(false);
  const [ai, setAi] = useState<SurveySuggestions | null>(null);
  const [aiError, setAiError] = useState<string | null>(null);
  const [aiAt, setAiAt] = useState(0);
  // whether the questions are still open when an answer has been saved
  const open = useRef(false);
  open.current = !!asking;
  useEffect(() => () => { open.current = false; }, []);
  useEffect(() => {
    let live = true;
    setUnread(null);
    api.survey(p).then((s) => { if (live) setSurvey(s); }, (e) => { if (live) setUnread(String(e?.message ?? e)); });
    return () => { live = false; };
  }, [p.path, p.unanswered, answered]); // eslint-disable-line react-hooks/exhaustive-deps
  useEffect(() => {
    let live = true;
    setAiError(null);
    api.surveySuggestions(p).then((s) => { if (live) setAi(s); }, (e) => { if (live) setAiError(String(e?.message ?? e)); });
    return () => { live = false; };
  }, [p.path, p.unanswered, answered, aiAt, survey]); // eslint-disable-line react-hooks/exhaustive-deps
  const reread = () => setAiAt((n) => n + 1);
  const again = () => { refresh(); onChanged(); };
  /** What was saved or created meanwhile shows in the list, however the dialog was closed. */
  const shut = () => { setAsking(false); setFilling(false); if (saved.current) { saved.current = false; again(); } };
  // Hide private also closes what is open
  useEffect(() => { if (masked) shut(); }, [masked]); // eslint-disable-line react-hooks/exhaustive-deps
  const setAside: Aside = async (need, on, why) => { setSurvey(await api.setNeedAside(p, need, on, why)); again(); };
  const all = entry.value ?? p.readiness ?? [];
  const needs = masked ? hideAnswers(all) : all;
  return (
    <>
      <Freshness entry={entry} onRefresh={refresh} />
      {entry.error && <Flash variant="danger">{masked ? "The list could not be read again." : entry.error}</Flash>}
      {unread && <p role="alert">⚠ {masked ? "Your saved answers could not be read." : `Your saved answers could not be read: ${unread}`}</p>}
      {needs.length > 0 && <ReadinessCard needs={needs} survey={survey} useGh={useGh} masked={masked} onGuardrails={onGuardrails} onAsk={() => setAsking(true)} onFill={() => setFilling(true)} onAside={setAside} />}
      {survey && ai && !masked && (
        <SuggestedAnswers
          survey={survey} ai={ai} name={p.name}
          onAllow={(on) => api.allowSurveySuggestions(on).then(reread)}
          onConfirm={(shown) => api.confirmSurveySuggestions(p, shown).then((s) => { setSurvey(s); again(); }, (e) => { reread(); throw e; })}
          onAsk={() => setAsking(true)} onReread={reread}
        />
      )}
      {aiError && !masked && <p role="alert">⚠ Your AI tool&apos;s suggestions could not be read: {aiError}</p>}
      {filling && survey && !masked && <FillGaps p={p} needs={needs} survey={survey} onSaved={(s) => { setSurvey(s); saved.current = true; }} onMade={() => { saved.current = true; }} onGuardrails={() => { shut(); onGuardrails(); }} onAsk={(q) => { shut(); setAsking(q); }} onClose={shut} onAdd={onAdd && ((items) => { shut(); onAdd(items); })} />}
      {asking && survey && !masked && <SurveyDialog p={p} survey={survey} start={typeof asking === "string" ? asking : undefined} suggested={Object.fromEntries((ai?.waiting ?? []).map((w) => [w.question, w]))} onSaved={(s) => { setSurvey(s); if (open.current) saved.current = true; else again(); }} onClose={shut} />}
    </>
  );
}

export function ReadinessCard({ needs, survey, useGh, masked, onGuardrails, onAsk, onFill, onAside }: { needs: Need[]; /** null: not read. */ survey: Survey | null; useGh: boolean; masked: boolean; onGuardrails: () => void; onAsk: () => void; onFill: () => void; onAside: Aside }) {
  const asks = needs.some((n) => n.id === "protected");
  const list = (required: boolean) => <ul className="hrows">{needsOf(needs, required).map((n) => <Row key={n.id} n={n} masked={masked} canSave={!!survey && !masked} onGuardrails={onGuardrails} onAside={onAside} />)}</ul>;
  return (
    <section className="panel" aria-label="Is this project ready?">
      <div className="ph"><h2>Is this project ready?</h2></div>
      <p className="pnote"><b>{readyText(needs)}</b> The app looks whether each thing is there, not whether it is any good. Looking changes nothing in the project.</p>
      {survey && (
        <div className="survey-start">
          <span>{masked ? 'Turn off "Hide private" to answer questions or set something aside.' : startText(survey)}</span>
          {!masked && <Button variant={startLabel(survey) === "Change answers" ? "default" : "primary"} onClick={onAsk}>{startLabel(survey)}</Button>}
        </div>
      )}
      {survey && !masked && needs.some((n) => n.state === "missing" || (n.state === "notChecked" && NEED_QUESTIONS[n.id]?.required)) && (
        <div className="survey-start">
          <span>The app can draft the files that are missing, and lists the rest as steps and work items.</span>
          <Button onClick={onFill}>Fill the gaps</Button>
        </div>
      )}
      {!useGh && asks && <p className="pnote" role="note">GitHub PRs is off, so GitHub was not asked how the default branch is protected.</p>}
      <h3 className="hkind">Required</h3>
      {list(true)}
      <h3 className="hkind">Recommended</h3>
      {list(false)}
    </section>
  );
}

function Row({ n, masked, canSave, onGuardrails, onAside }: { n: Need; masked: boolean; canSave: boolean; onGuardrails: () => void; onAside: Aside }) {
  const q = NEED_QUESTIONS[n.id], mark = NEED_MARK[n.state];
  const [why, setWhy] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  // the button that was used goes away: the keyboard stays on the row
  const row = useRef<HTMLLIElement>(null);
  const save = (on: boolean) => {
    setBusy(true); setError(null);
    onAside(n.id, on, on ? why ?? "" : "").then(() => { setWhy(null); row.current?.focus(); }, (e) => setError(String(e?.message ?? e))).finally(() => setBusy(false));
  };
  const long = [...(why ?? "")].length > MAX_ANSWER;
  const open = n.state === "missing" || n.state === "notChecked";
  return (
    <li className="hrow" ref={row} tabIndex={-1}>
      <span className={`kind ${mark.tone}`}><span aria-hidden="true">{mark.glyph}</span> {mark.word}</span>
      <div className="hbody">
        <span className="htitle">{q.ask}</span>
        <span className="hsub">{n.detail}{!masked && n.found.length > 0 && `: ${n.found.join(", ")}`}.</span>
        {n.state === "missing" && <span className="hsub">{q.why}</span>}
        {/* secrets are "not checked" only once .gitignore is right, and its fix is about that file */}
        {(n.state === "missing" || (n.state === "notChecked" && n.id !== "secrets")) && <span className="hsub">{q.fix}</span>}
        {canSave && why !== null && open && (
          <form className="survey-own" onSubmit={(e) => { e.preventDefault(); if (why.trim() && !long && !busy) save(true); }}>
            <label><span>Why is this not needed?</span><textarea rows={2} autoFocus value={why} onChange={(e) => setWhy(e.target.value)} /></label>
            {long && <span role="alert">⚠ At most {MAX_ANSWER} characters can be saved.</span>}
            <div className="survey-acts"><Button type="submit" variant="primary" disabled={!why.trim() || long || busy}>Set aside</Button><Button type="button" onClick={() => { setWhy(null); setError(null); row.current?.focus(); }}>Cancel</Button></div>
          </form>
        )}
        {error && !masked && <span className="hsub" role="alert">⚠ That could not be saved: {error}</span>}
      </div>
      {(n.id === "protected" || n.id === "alerts") && n.state !== "met" && <Button aria-label={`See Guardrails: ${q.ask}`} onClick={onGuardrails}>See Guardrails</Button>}
      {canSave && !q.required && open && why === null && <Button aria-label={`Set aside: ${q.ask}`} onClick={() => setWhy("")}>Set aside</Button>}
      {canSave && !q.required && n.state === "setAside" && <Button disabled={busy} aria-label={`Take back: ${q.ask}`} onClick={() => save(false)}>Take back</Button>}
    </li>
  );
}
