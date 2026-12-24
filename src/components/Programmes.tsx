import { useEffect, useMemo, useState } from "react";
import { Button, Checkbox, Flash, FormControl, Label, TextInput } from "@primer/react";
import { PlusIcon } from "@primer/octicons-react";
import { api } from "../lib/api";
import { logRows, openRisks } from "../lib/decisions";
import { loadConsent, projectCostOn } from "../lib/cost";
import { useAmounts } from "../lib/amounts";
import { fmtAge, maskLog, rollup, type LogEntry, type Rollup } from "../lib/programme";
import { latestPrice } from "../lib/runnerUsage";
import type { Ledger, LinkReport, PriceTable, Programme, Project, RunRecord } from "../lib/types";
import { useGraphs } from "../lib/useGraphs";
import type { Note } from "../lib/watch";
import type { Work } from "../lib/work";
import { DecisionRows } from "./DecisionLog";
import { StatusReport } from "./StatusReport";
import { GroupGraph } from "./GroupGraph";
import type { Slot } from "../lib/useProjects";

const KIND: Record<LogEntry["kind"], string> = { decision: "needs decision", blocked: "blocked", parked: "set aside" };
const MAX_LEDGERS = 3;
const NO_NOTES: Record<string, Note> = {};
const NO_LINKS: LinkReport = { links: [], warnings: [] };

/** The Program page: every project group with its roll-up, decision and risk log, and a small editor. */
export function Programmes({ slots, notes = NO_NOTES, work = null, links = NO_LINKS, list, error, hidePrivate = false, useGh = false, onShow, onSave, onOpen }: {
  hidePrivate?: boolean; useGh?: boolean; /** Go to the group's projects. */ onShow: (name: string) => void;
  slots: Record<string, Slot>; /** How each project's last looks went. */ notes?: Record<string, Note>; work?: Work | null; links?: LinkReport; list: Programme[]; error: string | null; onSave: (l: Programme[]) => Promise<boolean>; onOpen: (path: string) => void;
}) {
  const { usd, hidden } = useAmounts();
  const projects = useMemo(() => Object.fromEntries(Object.entries(slots).flatMap(([k, s]) => (s.data ? [[k, s.data]] : []))) as Record<string, Project>, [slots]);
  const [ledgers, setLedgers] = useState<Record<string, Ledger[]>>({});
  const [runs, setRuns] = useState<Record<string, RunRecord | null>>({});
  const [runner, setRunner] = useState<Record<string, Ledger | null>>({});
  const [price, setPrice] = useState<PriceTable | null>(null);
  const [editing, setEditing] = useState<{ at: number; draft: Programme } | null>(null);
  const [open, setOpen] = useState<string | null>(null);
  const [tick, setTick] = useState(0);

  const paths = useMemo(() => [...new Set(list.flatMap((p) => p.projects))].filter((p) => projects[p]), [list, projects]);
  const members = useMemo(() => paths.map((p) => projects[p]), [paths, projects]);
  const { graphs, error: graphError } = useGraphs(members, notes, work);
  // Read each member's ledgers (local files, no network) and, for projects with cost tracking on, the latest run record.
  useEffect(() => {
    let live = true;
    (async () => {
      const L: Record<string, Ledger[]> = {}, R: Record<string, RunRecord | null> = {}, J: Record<string, Ledger | null> = {};
      const latest = latestPrice(await api.priceHistory().catch(() => []));
      await Promise.all(paths.map(async (path) => {
        const got = await Promise.all(projects[path].ledgers.slice(0, MAX_LEDGERS).map((l) => api.readLedger(path, l, false).catch(() => null)));
        L[path] = got.filter((x): x is Ledger => !!x);
        J[path] = await api.runnerLedger(path).catch(() => null);
        if (projectCostOn(localStorage, path)) R[path] = await api.latestRun(path).catch(() => null);
      }));
      if (live) { setLedgers(L); setRuns(R); setRunner(J); setPrice(latest); }
    })();
    return () => { live = false; };
  }, [paths, projects, tick]);

  const consent = loadConsent(localStorage) !== null;
  const now = Date.now() / 1000;
  const rolls: Rollup[] = useMemo(
    () => list.map((p) => rollup(p, projects, ledgers, runs, (path) => projectCostOn(localStorage, path), consent, now, runner, price)),
    [list, projects, ledgers, runs, runner, price, consent, tick], // eslint-disable-line react-hooks/exhaustive-deps
  );

  const found = (r: Rollup) => [...new Set(r.programme.projects)].flatMap((path) => (projects[path] ? [projects[path]] : []));
  const written = (r: Rollup) => logRows(found(r), hidePrivate);
  /** Run logs and the projects' own logs: the two do not share rows. */
  const asked = (r: Rollup) => r.decisions + written(r).filter((x) => x.e.kind === "decision" && x.e.state === "open").length;
  const risks = (r: Rollup) => openRisks(found(r));
  const persist = async (next: Programme[]) => { if (await onSave(next)) { setEditing(null); setTick((n) => n + 1); } };

  return (
    <section className="home" aria-label="Project groups">
      <div className="pagehead">
        <h2 className="h2">Program</h2>
        {!editing && <Button variant="primary" leadingVisual={PlusIcon} onClick={() => setEditing({ at: -1, draft: { name: "", projects: [], budgetUsd: null } })}>New project group</Button>}
      </div>
      {error && <Flash variant="danger">{error}</Flash>}
      {editing && (
        <Editor key={editing.at} all={Object.values(projects)} value={editing.draft} canBudget={consent && !hidden}
          onCancel={() => setEditing(null)}
          onSave={(d) => persist(editing.at >= 0 ? list.map((p, i) => (i === editing.at ? d : p)) : [...list, d])}
          onDelete={editing.at >= 0 ? () => persist(list.filter((_, i) => i !== editing.at)) : undefined} />
      )}
      {list.length === 0 && !editing && <p className="muted small">No project groups yet. Group projects to see their spend, stuck work and open decisions together.</p>}
      {graphError && list.length > 0 && <p className="small" role="alert">⚠ The counts per step could not be worked out{hidePrivate ? "" : ` (${graphError})`}.</p>}
      <div className="groups">
        {rolls.map((r, ix) => (
          <div key={r.programme.name} className="card programme pickable">
            <h3><button type="button" className="pick" aria-label={`See the projects in ${r.programme.name}`} onClick={() => onShow(r.programme.name)}>{r.programme.name}</button></h3>
            <p className="small">
              {r.found} of {r.programme.projects.length} projects found
              {r.missing.length > 0 && <span className="muted"> (not in this scan: {hidePrivate ? r.missing.length : r.missing.map((m) => m.split("/").pop()).join(", ")})</span>}
            </p>
            <p className="small">
              <b>{r.stuck}</b> stuck · <b>{asked(r)}</b> {asked(r) === 1 ? "decision" : "decisions"} open · <b>{risks(r)}</b> open {risks(r) === 1 ? "risk" : "risks"}
              {r.oldestDecisionSecs !== null && <> (oldest: run log unchanged {fmtAge(r.oldestDecisionSecs)})</>}
            </p>
            {r.costProjects > 0 && consent ? (
              <p className="small">
                <Label variant="attention">Cost data on</Label> {r.costProjects} {r.costProjects === 1 ? "project" : "projects"} counted ·
                {" "}spend {r.spend === null ? "unknown" : usd(r.spend)}
                {r.budget !== null && <> of {usd(r.budget)}{r.remaining !== null && (r.remaining >= 0 ? <> · remaining <b>{usd(r.remaining)}</b></> : <> · <b className="prtag">over by {usd(-r.remaining)}</b></>)}</>}
              </p>
            ) : r.programme.budgetUsd ? <p className="muted small">The budget is hidden until cost tracking is on for a project in this group.</p> : null}
            <GroupGraph projects={found(r)} graphs={graphs} notes={notes} work={work} links={links} hidePrivate={hidePrivate} onOpen={onOpen} />
            <div className="actions">
              <Button onClick={() => setOpen(open === r.programme.name ? null : r.programme.name)}>{open === r.programme.name ? "Hide log" : `Decisions, risks and blockers (${r.log.length + written(r).length})`}</Button>
              <Button onClick={() => setEditing({ at: ix, draft: { ...r.programme, projects: [...r.programme.projects] } })}>Edit</Button>
            </div>
            <StatusReport key={r.programme.name} projects={found(r)} group={r.programme.name} missing={r.missing.length} useGh={useGh} masked={hidePrivate}
              money={r.costProjects > 0 && consent && !hidden ? { spend: r.spend, budget: r.budget, projects: r.costProjects } : null} />
            {open === r.programme.name && (r.log.length > 0 || written(r).length === 0) && <Log entries={maskLog(r.log, projects, hidePrivate)} onOpen={onOpen} />}
            {open === r.programme.name && written(r).length > 0 && <><h4>Written down in the projects</h4><DecisionRows rows={written(r)} onOpen={onOpen} /></>}
          </div>
        ))}
      </div>
    </section>
  );
}

function Log({ entries, onOpen }: { entries: LogEntry[]; onOpen: (path: string) => void }) {
  if (!entries.length) return <p className="muted small">Nothing is waiting on a decision or stuck.</p>;
  return (
    <>
      <ul className="proglog">
        {entries.map((e, i) => (
          <li key={i}>
            <Label variant={e.kind === "decision" ? "attention" : e.kind === "blocked" ? "danger" : "secondary"}>{KIND[e.kind]}</Label>{" "}
            <button className="linkbtn" onClick={() => onOpen(e.path)}>{e.project}</button>: {e.text}
            <span className="muted small"> · {e.source === "ledger" ? `run log unchanged ${fmtAge(e.ageSecs)}` : e.source === "runner" ? "background runner" : "roadmap"}</span>
          </li>
        ))}
      </ul>
      <p className="muted small">Rows carry no date, so the age is how long their run log file has been unchanged: a row can be older than that, never younger.</p>
    </>
  );
}

function Editor({ all, value, canBudget, onSave, onCancel, onDelete }: {
  all: Project[]; value: Programme; canBudget: boolean; onSave: (p: Programme) => void; onCancel: () => void; onDelete?: () => void;
}) {
  const [name, setName] = useState(value.name);
  const [sel, setSel] = useState<Set<string>>(new Set(value.projects));
  const [budget, setBudget] = useState(value.budgetUsd ? String(value.budgetUsd) : "");
  const [err, setErr] = useState<string | null>(null);
  const submit = () => {
    const raw = budget.trim().replace(/[,$\s]/g, "");
    const b = raw === "" ? null : Number(raw);
    if (b !== null && (!Number.isFinite(b) || b < 0)) { setErr("The budget must be a number, zero or more."); return; }
    if (!name.trim()) { setErr("Give the group a name."); return; }
    // keep members that are not in this scan, so a smaller scan does not silently drop them
    const unseen = value.projects.filter((p) => !all.some((a) => a.path === p));
    onSave({ name: name.trim(), projects: [...all.filter((a) => sel.has(a.path)).map((a) => a.path), ...unseen], budgetUsd: canBudget ? b : value.budgetUsd ?? null });
  };
  return (
    <div className="box costbox" role="group" aria-label="Edit project group">
      <FormControl><FormControl.Label>Name</FormControl.Label><TextInput autoFocus value={name} onChange={(e) => setName(e.target.value)} /></FormControl>
      <fieldset className="costswitches">
        <legend className="small">Projects</legend>
        <div className="progpick">
          {all.map((p) => (
            <FormControl key={p.path}>
              <Checkbox checked={sel.has(p.path)} onChange={(e) => { const n = new Set(sel); if (e.target.checked) n.add(p.path); else n.delete(p.path); setSel(n); }} />
              <FormControl.Label>{p.name}</FormControl.Label>
            </FormControl>
          ))}
        </div>
      </fieldset>
      <FormControl disabled={!canBudget}>
        <FormControl.Label>Shared budget in dollars (optional)</FormControl.Label>
        <TextInput value={canBudget ? budget : ""} disabled={!canBudget} onChange={(e) => setBudget(e.target.value)} />
        {!canBudget && <FormControl.Caption>The budget is cost data: it needs the cost notice confirmed, and it is not shown or editable while amounts are hidden.</FormControl.Caption>}
      </FormControl>
      {err && <p className="muted small">{err}</p>}
      <div className="actions">
        <Button variant="primary" onClick={submit}>Save group</Button>
        <Button onClick={onCancel}>Cancel</Button>
        {onDelete && <Button variant="danger" onClick={onDelete}>Delete group</Button>}
      </div>
    </div>
  );
}
