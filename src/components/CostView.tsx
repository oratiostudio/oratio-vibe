import { useEffect } from "react";
import { Flash } from "@primer/react";
import { UNLOCK } from "../lib/board";
import { exportKinds, loadConsent } from "../lib/cost";
import type { RunData } from "../lib/useRunData";
import { BudgetLine, CostMarker, CostSetup, ExportPanel, RunCost, RunUsage, TokenBudgetLine, UsageReader } from "./CostPanel";

/** The project's cost, budget, usage and export parts. The figures and switches are the same ones Hand to agent reads. */
export function CostView({ path, data, useGh, masked, active = true, onHand }: {
  path: string; data: RunData; useGh: boolean; masked: boolean; active?: boolean; onHand: () => void;
}) {
  const { rec, setRec, ledger, runner, runnerErr, err, costOn, costChanged, combined, warn, load } = data;
  useEffect(() => { if (active) load(); }, [active, load]);
  const hand = <button type="button" className="linkbtn" onClick={onHand}>Plan, then Hand to agent</button>;
  return (
    <section aria-label="Cost and usage">
      <h2 className="h2">Cost and usage</h2>
      <p className="muted small">
        What this project's work used: tokens and minutes, a token budget, and reports you can export. With cost tracking on it also shows dollar amounts, a money budget,
        spend, a forecast and the planned and actual cost of the latest run. The figures come from the run log an AI session keeps and from the latest run you approved.
      </p>
      {!costOn && <p className="small">Cost tracking is off, so no dollar amounts are shown. To see them, use <b>Turn on cost tracking</b> below: it first lists what could leave this computer.</p>}
      {!rec && !ledger && !runner?.rows.length && data.loaded && <p className="small">No approved run and no run log were found, so there is nothing to total yet. Approve a queue under {hand}, and keep a run log in the project.</p>}
      {(rec || ledger) && (
        <p className="muted small">
          {ledger ? (masked ? <>🔒 Run log file hidden. {UNLOCK} to read its name.</> : <>Run log: <code>{ledger.path}</code>.</>) : "No run log was read."}
          {" "}To change it, or to see the run's rows, go to {hand}.
        </p>
      )}
      {err && data.path && <p className="muted small">Could not read the run log{!masked && `: ${err}`}</p>}
      {/* mounted only while shown, so its switches are read again each time */}
      {costOn ? <p className="small">{active && <CostMarker projectPath={path} onChange={costChanged} />}</p> : <CostSetup projectPath={path} onChange={costChanged} />}
      {!costOn && rec && (rec.planned || rec.actual) && <RunUsage rec={rec} />}
      {/* the reader has its own opt-in and works without cost tracking: it saves measured tokens only, with no price table and no amount */}
      {!costOn && rec && <UsageReader rec={rec} price={null} onSaved={setRec} masked={masked} />}
      {!rec && <p className="muted small">After a run is approved, you can also let the app total the tokens Claude Code recorded for this project. That has its own permission.</p>}
      {costOn && <BudgetLine projectPath={path} ledger={ledger} rec={rec} combined={combined} masked={masked} />}
      <TokenBudgetLine projectPath={path} ledger={ledger} rec={rec} combined={combined} />
      {ledger?.parsed
        ? <ExportPanel projectPath={path} ledgerPath={ledger.path} full={exportKinds(costOn, loadConsent(localStorage)?.allow.exports === true).full} masked={masked} useGh={useGh} />
        : <p className="muted small">Exporting a report needs a run log with a queue table.</p>}
      {costOn && rec && <RunCost rec={rec} ledger={ledger} onSaved={setRec} masked={masked} />}
      {warn && <Flash variant="warning" className="topflash">{warn}</Flash>}
      {runnerErr && <p className="muted small">Could not read the background runner's figures{!masked && `: ${runnerErr}`}</p>}
    </section>
  );
}
