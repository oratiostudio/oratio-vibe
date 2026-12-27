import { useEffect, useState } from "react";
import { api } from "../lib/api";
import { useAmounts } from "../lib/amounts";
import { draftOf, FIELDS, parseLimits, type Draft, type LimitsView } from "../lib/runnerLimits";

const message = (e: unknown) => (e instanceof Error ? e.message : String(e));

/** The background runner's limits for each job. Only these are changed, and only on Save. */
export function RunnerLimits() {
  const { hidden } = useAmounts();
  const [view, setView] = useState<LimitsView | null>(null);
  const [draft, setDraft] = useState<Draft | null>(null);
  const [note, setNote] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const show = (v: LimitsView) => {
    setView(v);
    setDraft(v.state === "ok" ? draftOf(v.limits) : null);
  };
  const read = () => api.runnerLimits().then(show, (e) => setNote(message(e)));
  useEffect(() => { void read(); }, []);

  const save = () => {
    if (view?.state !== "ok" || !draft) return;
    const parsed = parseLimits(draft);
    if ("error" in parsed) return setNote(parsed.error);
    setBusy(true);
    setNote(null);
    api.setRunnerLimits(view.limits, parsed.limits)
      .then((v) => { show(v); setNote("Saved. It holds from the next agent turn."); }, (e) => { setNote(message(e)); void read(); })
      .finally(() => setBusy(false));
  };

  return (
    <section className="panel" aria-labelledby="set-limits">
      <div className="ph"><h2 id="set-limits">Runner job limits</h2></div>
      <div className="limits">
        {view?.state === "missing" && <p className="limitfoot small">The background runner is not set up: there is no <code>{view.path}</code>.</p>}
        {view?.state === "invalid" && <p className="limitfoot small">⚠ The runner does not accept <code>{view.path}</code>, so it is off. Correct the file by hand.</p>}
        {view?.state === "byHand" && <p className="limitfoot small">Change <code>{view.path}</code> by hand: {view.why}.</p>}
        {view?.state === "ok" && hidden && <p className="limitfoot small muted">The limits are not shown while “Hide amounts” is on.</p>}
        {view?.state === "ok" && draft && !hidden && (
          <>
            <p className="limitfoot small muted">Each limit covers a whole job, over every attempt. A job over one waits for your decision. Saving rewrites the file’s layout.{!view.enabled && " The runner is off."}</p>
            {FIELDS.map((f) => (
              <label className="setrow" key={f.key}>
                <span className="settext"><span className="setlabel">{f.label}</span><span className="setcap">{f.help}</span></span>
                <input type="number" min={f.min} step={f.whole ? 1 : 0.01} value={draft[f.key]} onChange={(e) => setDraft({ ...draft, [f.key]: e.target.value })} />
              </label>
            ))}
            <div className="limitfoot"><button type="button" className="act" disabled={busy} onClick={save}>Save limits</button></div>
          </>
        )}
        {note && <p className="limitfoot small" role="status">{note}</p>}
      </div>
    </section>
  );
}
