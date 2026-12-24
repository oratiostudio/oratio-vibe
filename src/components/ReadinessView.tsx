import { Button, Flash } from "@primer/react";
import { api } from "../lib/api";
import { pageStamp } from "../lib/cache";
import { guardProblem } from "../lib/guardrails";
import { keepGithub, NEED_MARK, NEED_QUESTIONS, needsOf, readyText, type Need } from "../lib/readiness";
import type { Project } from "../lib/types";
import { useCached } from "../lib/useCached";
import { Freshness } from "./Freshness";

/** What the project should have before new work starts. The files' part is there at once; GitHub's part follows. Nothing is changed. */
export function ReadinessView({ p, useGh, masked, onGuardrails }: { p: Project; useGh: boolean; masked: boolean; onGuardrails: () => void }) {
  const { entry, refresh } = useCached<Need[]>(`readiness:${useGh}:${p.path}`, {
    scope: p.path,
    stamp: `${pageStamp(p)} ${JSON.stringify(p.readiness ?? [])}`,
    read: () => api.readiness(p, useGh).then(({ needs, github }) => ({ value: needs, readAt: Date.now(), problem: github ? guardProblem({ github }) : undefined })),
    keep: keepGithub,
  });
  const needs = entry.value ?? p.readiness ?? [];
  return (
    <>
      <Freshness entry={entry} onRefresh={refresh} />
      {entry.error && <Flash variant="danger">{masked ? "The list could not be read again." : entry.error}</Flash>}
      {needs.length > 0 && <ReadinessCard needs={needs} useGh={useGh} masked={masked} onGuardrails={onGuardrails} />}
    </>
  );
}

export function ReadinessCard({ needs, useGh, masked, onGuardrails }: { needs: Need[]; useGh: boolean; masked: boolean; onGuardrails: () => void }) {
  const asks = needs.some((n) => n.id === "protected");
  const list = (required: boolean) => <ul className="hrows">{needsOf(needs, required).map((n) => <Row key={n.id} n={n} masked={masked} onGuardrails={onGuardrails} />)}</ul>;
  return (
    <section className="panel" aria-label="Is this project ready?">
      <div className="ph"><h2>Is this project ready?</h2></div>
      <p className="pnote"><b>{readyText(needs)}</b> The app looks whether each thing is there, not whether it is any good. It changes nothing.</p>
      {!useGh && asks && <p className="pnote" role="note">GitHub PRs is off, so GitHub was not asked how the default branch is protected.</p>}
      <h3 className="hkind">Required</h3>
      {list(true)}
      <h3 className="hkind">Recommended</h3>
      {list(false)}
    </section>
  );
}

function Row({ n, masked, onGuardrails }: { n: Need; masked: boolean; onGuardrails: () => void }) {
  const q = NEED_QUESTIONS[n.id], mark = NEED_MARK[n.state];
  return (
    <li className="hrow">
      <span className={`kind ${mark.tone}`}><span aria-hidden="true">{mark.glyph}</span> {mark.word}</span>
      <div className="hbody">
        <span className="htitle">{q.ask}</span>
        <span className="hsub">{n.detail}{!masked && n.found.length > 0 && `: ${n.found.join(", ")}`}.</span>
        {n.state === "missing" && <span className="hsub">{q.why}</span>}
        {/* where secrets are kept is asked only once .gitignore is right, so its fix is done by then */}
        {(n.state === "missing" || (n.state === "notChecked" && n.id !== "secrets")) && <span className="hsub">{q.fix}</span>}
      </div>
      {(n.id === "protected" || n.id === "alerts") && n.state !== "met" && <Button aria-label={`See Guardrails: ${q.ask}`} onClick={onGuardrails}>See Guardrails</Button>}
    </li>
  );
}
