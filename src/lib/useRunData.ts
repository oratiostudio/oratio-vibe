import { useCallback, useEffect, useState } from "react";
import { api } from "./api";
import { exposureWarning, projectCostOn } from "./cost";
import { hasCostColumns, hasCostFigures } from "./run";
import { latestPrice, mergeRunner } from "./runnerUsage";
import type { Ledger, PriceTable, Project, RunRecord } from "./types";

const LEDGER_KEY = "pe.run.ledger.";

/**
 * The latest run, its run log, the background runner's figures and the cost switch: one copy for the project page, shared by
 * Hand to agent and Cost. Nothing is read until a view calls `load`, which it does when it is shown.
 */
export function useRunData(p: Project, useGh: boolean) {
  const [rec, setRec] = useState<RunRecord | null>(null);
  const [ledger, setLedger] = useState<Ledger | null>(null);
  const [runner, setRunner] = useState<Ledger | null>(null);
  const [runnerErr, setRunnerErr] = useState<string | null>(null);
  const [price, setPrice] = useState<PriceTable | null>(null);
  const [err, setErr] = useState<string | null>(null);
  // only what was saved or typed is state: until then the path follows the scan, so a run log that appears later is picked up
  const [typed, setTyped] = useState<string | null>(() => localStorage.getItem(LEDGER_KEY + p.path));
  const path = typed ?? p.ledgers[0] ?? "";
  const [busy, setBusy] = useState(false);
  // true once a reading has finished, so "nothing found" is not said before anything was looked at
  const [loaded, setLoaded] = useState(false);
  const [, setCostTick] = useState(0);
  const [visibility, setVisibility] = useState<string | null>(null);
  const costOn = projectCostOn(localStorage, p.path);
  const costCols = ledger?.parsed ? hasCostFigures(ledger.rows) : false;
  const usageCols = ledger?.parsed ? hasCostColumns(ledger.rows) : false;

  useEffect(() => {
    if (!usageCols) { setVisibility(null); return; }
    let live = true;
    api.remoteVisibility(p.path, useGh).then((v) => live && setVisibility(v), () => live && setVisibility("unknown"));
    return () => { live = false; };
  }, [usageCols, p.path, useGh]);

  const load = useCallback(async () => {
    setBusy(true); setErr(null);
    try {
      setRec(await api.latestRun(p.path));
      setPrice(latestPrice(await api.priceHistory().catch(() => [])));
      await api.runnerLedger(p.path).then(
        (l) => { setRunner(l); setRunnerErr(null); },
        (e) => { setRunner(null); setRunnerErr(String((e as Error)?.message ?? e)); },
      );
      setLedger(path ? await api.readLedger(p.path, path, useGh) : null);
    } catch (e) {
      setLedger(null);
      setRunner(null);
      setErr(String((e as Error)?.message ?? e));
    } finally {
      setBusy(false);
      setLoaded(true);
    }
    // a run log that was written to is read again while it is shown
  }, [p.path, path, useGh, p.ledgerStamp]); // eslint-disable-line react-hooks/exhaustive-deps

  const setPath = (v: string) => { setTyped(v); localStorage.setItem(LEDGER_KEY + p.path, v); };
  /** After a cost switch or "delete every cost record": draw again, and read the run record again. */
  const costChanged = () => { setCostTick((n) => n + 1); load(); };
  // the runner's usage joins the ledger's in the budgets and forecast; it is priced only with cost tracking on
  const combined = mergeRunner(ledger?.parsed ? ledger.rows : [], runner?.rows ?? [], costOn ? price : null);
  const warn = exposureWarning(costCols, usageCols ? visibility ?? "unknown" : null, usageCols);

  return { rec, setRec, ledger, runner, runnerErr, price, err, path, setPath, busy, loaded, load, costOn, costChanged, combined, warn };
}

export type RunData = ReturnType<typeof useRunData>;
