import type { LiveJob } from "../lib/types";
import { CHECKS, FLAGS, duration, elapsed, estimateText, pullKey, stateMark, tokenText, type Mark, type PullRead } from "../lib/live";
import { MASK } from "../lib/amounts";

export interface Lane { job: LiveJob; masked: boolean; pull?: PullRead }

function Verdict({ m }: { m: Mark }) {
  return <span className="verdict" data-tone={m.tone}><span aria-hidden="true">{m.glyph}</span> {m.word}</span>;
}

function Pull({ lane, useGh }: { lane: Lane; useGh: boolean }) {
  const { job, masked, pull } = lane;
  if (!pullKey(job)) return <p className="muted small">No pull request yet.</p>;
  const v = pull?.view;
  return (
    <>
      <p className="small">
        PR #{job.job.pr}{v && ` · ${v.state}`}
        {!useGh && <span className="muted"> · turn on GitHub PRs to read its checks and flags</span>}
        {useGh && !pull && <span className="muted"> · reading…</span>}
        {pull?.error && <span> · ⚠ {masked ? "could not be read" : pull.error}</span>}
      </p>
      {v && (
        <>
          <ul className="badges small" aria-label="Checks">
            {v.checks.map((c, i) => (
              <li key={i}>{masked ? MASK : c.name} <Verdict m={CHECKS[c.state]} /></li>
            ))}
            {!v.checks.length && !v.checksNote && <li className="muted">No checks reported</li>}
          </ul>
          {v.checksNote && <p className="muted small">⚠ Checks: {v.checksNote}.</p>}
          {v.flags.length > 0 && (
            <ul className="links small" aria-label="Review flags">
              {v.flags.map((f, i) => (
                <li key={i}><span className="verdict" data-tone="bad"><span aria-hidden="true">⚑</span> {FLAGS[f.kind]}</span>: {masked ? MASK : f.path}</li>
              ))}
            </ul>
          )}
          {v.filesNote ? (
            <p className="muted small">⚠ Flags may be missing: {v.filesNote}.</p>
          ) : (
            !v.flags.length && <p className="muted small">No check-file or test flags. That is not a review.</p>
          )}
        </>
      )}
    </>
  );
}

/** One lane per job. Plain elements only, so it renders in a test. */
export function LiveLanes({ lanes, now, useGh, hideAmounts }: { lanes: Lane[]; now: number; useGh: boolean; hideAmounts: boolean }) {
  return (
    <div className="lanes">
      {lanes.map((lane) => {
        const { job: j, masked } = lane;
        const f = j.feed;
        const estimate = f && estimateText(f.estimatedUsdMicros, f.estimateIncomplete || f.outcome === null, hideAmounts);
        return (
          <section className="lane" key={j.job.id} aria-label={`Job ${j.job.id}`}>
            <h3>{j.job.repository}{masked && " · 🔒"} · {j.job.itemId} · <Verdict m={stateMark(j.job.state)} /></h3>
            <p className="muted small">
              Job {j.job.id} · {elapsed(j, now)}
              {f?.model && ` · ${f.model}`}
              {f && ` · ${f.outcome ? `last turn: ${f.outcome}` : "turn not finished"}`}
            </p>
            {f?.notContained && <p className="small"><span className="verdict" data-tone="warn">⚠ {f.notContained}</span></p>}
            {f ? <p className="small">{tokenText(f.tokens, hideAmounts)}{estimate && ` · ${estimate}`}</p> : <p className="muted small">No agent report for this job.</p>}
            <Pull lane={lane} useGh={useGh} />
            {f && f.steps.length > 0 && (
              <details open={j.job.state === "building"}>
                <summary className="small">Steps ({f.stepCount}{f.stepCount > f.steps.length && `, latest ${f.steps.length} shown`})</summary>
                <ol className="feed small">
                  {[...f.steps].reverse().map((s, i) => (
                    <li key={i}>{duration(now - s.at)} ago · {s.tool}{s.path && ` · ${masked ? MASK : s.path}`}</li>
                  ))}
                </ol>
              </details>
            )}
          </section>
        );
      })}
    </div>
  );
}
