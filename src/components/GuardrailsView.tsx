import { Button, Flash } from "@primer/react";
import { api } from "../lib/api";
import { pageStamp } from "../lib/cache";
import { ago } from "../lib/format";
import { guardProblem, headline, loginText, QUESTIONS, settingsUrl, STATE_MARK, stepsOf, type GuardAnswer, type Guardrails } from "../lib/guardrails";
import type { Project } from "../lib/types";
import { useCached } from "../lib/useCached";
import { Freshness } from "./Freshness";

/** How the project's default branch is protected on GitHub. Read when it is opened; no setting is ever changed. */
export function GuardrailsView({ p, useGh, masked }: { p: Project; useGh: boolean; masked: boolean }) {
  const { entry, refresh } = useCached<Guardrails>(`guardrails:${useGh}:${p.path}`, {
    scope: p.path,
    stamp: pageStamp(p),
    read: () => api.guardrails(p, useGh).then((value) => ({ value, readAt: Date.now(), problem: guardProblem(value) })),
  });
  return (
    <>
      <Freshness entry={entry} onRefresh={refresh} />
      {entry.error && <Flash variant="danger">{masked ? "The guardrails could not be read." : entry.error}</Flash>}
      {!entry.value && entry.busy && <p className="muted" role="status">Asking GitHub…</p>}
      {entry.value && <GuardrailsCard g={entry.value} masked={masked} />}
    </>
  );
}

export function GuardrailsCard({ g, masked }: { g: Guardrails; masked: boolean }) {
  const login = loginText(g);
  return (
    <section className="panel" aria-label="Guardrails">
      <div className="ph"><h2>Guardrails on GitHub</h2></div>
      <p className="pnote">
        {g.answers.length > 0 ? <><b>{headline(g)}</b> The app only reads these settings. You change them on GitHub.</> : `⚠ ${g.note ?? "Not checked"}.`}
      </p>
      {login && <p className="pnote" role="note">⚠ {login}</p>}
      <ul className="hrows">{g.answers.map((a) => <Row key={a.id} g={g} a={a} masked={masked} />)}</ul>
      {g.changes.length > 0 && (
        <details className="hmore">
          <summary>What changed</summary>
          <ul className="hrows">
            {g.changes.map((c) => (
              <li key={`${c.at} ${c.id}`} className="hrow"><div className="hbody">
                <span className="htitle">{QUESTIONS[c.id]?.ask ?? "Another question"}</span>
                <span className="hsub">From {c.from} to {c.to}, seen {ago(Date.parse(c.at) / 1000)}</span>
              </div></li>
            ))}
          </ul>
        </details>
      )}
      {g.warning && <p className="pnote small">⚠ The answers could not be added to the saved record{masked ? "" : `: ${g.warning}`}.</p>}
    </section>
  );
}

function Row({ g, a, masked }: { g: Guardrails; a: GuardAnswer; masked: boolean }) {
  const q = QUESTIONS[a.id], mark = STATE_MARK[a.state];
  const url = settingsUrl(g, a);
  const checks = a.id === "checks" && !masked && g.checks.length > 0 ? `: ${g.checks.join(", ")}` : "";
  return (
    <li className="hrow">
      <span className={`kind ${mark.tone}`}><span aria-hidden="true">{mark.glyph}</span> {mark.word}</span>
      <div className="hbody">
        <span className="htitle">{q.ask}</span>
        {(a.detail || a.state === "unknown") && <span className="hsub">{a.detail || "GitHub did not say"}{checks}.</span>}
        {a.state === "no" && <span className="hsub">{q.why}</span>}
        {a.state !== "yes" && <span className="hsub">{a.state === "unknown" ? "See it in the settings. If it is off: " : "To fix it: "}{stepsOf(a).steps}</span>}
      </div>
      {a.state !== "yes" && url && <Button aria-label={`Open the settings on GitHub: ${q.ask}`} onClick={() => api.openUrl(url)}>Open settings</Button>}
    </li>
  );
}
