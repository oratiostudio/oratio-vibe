import { useEffect, useState } from "react";
import { Button, Checkbox, Flash, FormControl, Label, Select, TextInput } from "@primer/react";
import { api } from "../lib/api";
import { actualFromLedger, actualFromUsage, budgetSummary, computeCost, figureFromInputs, fmtUsage } from "../lib/run";
import type { CostFigure, Ledger, PriceTable, Provenance, RunRecord } from "../lib/types";
import { confirmConsent, getBudget, setBudget, setUsageLogs, usageLogsOn, USAGE_TOOL, EXPOSURE_PATHS, forgetCostData, loadConsent, NO_SWITCHES, setProjectCost, type Forgotten, type SwitchId } from "../lib/cost";

const NOTICE = "Cost tracking records and displays budget and spend figures. These are sensitive. This app keeps them on this computer only and sends them nowhere. They can still leave your computer if you commit them to a repository, give them to an AI session, return them through the MCP server, or export a file. Choose below what is allowed.";

function Paths({ allow }: { allow: Record<SwitchId, boolean> | null }) {
  return (
    <ul className="costpaths">
      {EXPOSURE_PATHS.map((x) => (
        <li key={x.id}>
          <b>{x.title}</b>{x.switch && allow && <> · <Label variant={allow[x.switch] ? "attention" : "secondary"}>{allow[x.switch] ? "allowed" : "off"}</Label></>}
          <div className="muted small">{x.detail}</div>
        </li>
      ))}
    </ul>
  );
}

/** The marker every screen that shows an amount carries, with a way to see what leaves the machine and to turn cost off. */
export function CostMarker({ projectPath, onChange }: { projectPath: string; onChange: () => void }) {
  const [open, setOpen] = useState(false);
  const c = loadConsent(localStorage);
  return (
    <span className="costmarker">
      <Label variant="attention">Cost data on</Label>{" "}
      <button className="linkbtn" aria-expanded={open} onClick={() => setOpen(!open)}>{open ? "Hide" : "What leaves this machine?"}</button>
      {open && (
        <div className="box costbox">
          <p className="small">{NOTICE}</p>
          <Paths allow={c?.allow ?? NO_SWITCHES} />
          <Button size="small" onClick={() => { setProjectCost(localStorage, projectPath, false); onChange(); }}>Turn cost data off for this project</Button>
        </div>
      )}
    </span>
  );
}

/** Off by default. Turning it on first shows the notice, with every switch off, and needs an explicit confirm. */
export function CostSetup({ projectPath, onChange }: { projectPath: string; onChange: () => void }) {
  const [step, setStep] = useState<"idle" | "notice">("idle");
  const [allow, setAllow] = useState<Record<SwitchId, boolean>>({ ...NO_SWITCHES });
  const [gone, setGone] = useState<Forgotten | null>(null);
  const [sure, setSure] = useState(false);
  const consent = loadConsent(localStorage);

  const enable = () => {
    if (!consent) { setStep("notice"); return; }
    setProjectCost(localStorage, projectPath, true); onChange();
  };
  const confirm = () => { confirmConsent(localStorage, allow); setProjectCost(localStorage, projectPath, true); setStep("idle"); onChange(); };
  const forget = async () => {
    const f = forgetCostData(localStorage);
    let runs = 0, versions = 0, budgets = 0;
    let err = "";
    try { const r = await api.clearCostRecords(); runs = r.records; versions = r.priceVersions; budgets = r.programmeBudgets; } catch (e) { err = String((e as Error)?.message ?? e); }
    const lines = [...f.lines];
    if (runs) lines.push(`planned and actual cost on ${runs} run ${runs === 1 ? "record" : "records"}`);
    if (versions) lines.push(`${versions} price-table ${versions === 1 ? "version" : "versions"}`);
    if (budgets) lines.push(`${budgets} programme ${budgets === 1 ? "budget" : "budgets"}`);
    if (err) lines.push(`NOT deleted: run record costs and prices (${err})`);
    setGone({ lines, keys: f.keys + runs + versions + budgets + (err ? 1 : 0) });
    setSure(false); onChange();
  };

  return (
    <div className="costsetup">
      <p className="muted small">
        Cost tracking is <b>off</b> for this project. Ledger figures are hidden. <Button size="small" onClick={enable}>Turn on cost tracking…</Button>
      </p>
      {step === "notice" && (
        <div className="box costbox" role="dialog" aria-label="Before you turn on cost tracking">
          <h3 className="h2">Before you turn on cost tracking</h3>
          <p>{NOTICE}</p>
          <Paths allow={null} />
          <fieldset className="costswitches">
            <legend className="small">Allowed paths (all off until you choose)</legend>
            {EXPOSURE_PATHS.filter((x) => x.switch).map((x) => (
              <FormControl key={x.id}>
                <Checkbox checked={allow[x.switch!]} onChange={(e) => setAllow({ ...allow, [x.switch!]: e.target.checked })} />
                <FormControl.Label>{x.title}</FormControl.Label>
              </FormControl>
            ))}
          </fieldset>
          <div className="actions">
            <Button variant="primary" size="small" onClick={confirm}>I understand: turn on for this project</Button>
            <Button size="small" onClick={() => setStep("idle")}>Cancel</Button>
          </div>
        </div>
      )}
      <p className="muted small">
          {!sure
            ? <button className="linkbtn" onClick={() => setSure(true)}>Delete every cost record this app holds…</button>
            : <>This removes the confirmed notice, cost tracking for all projects, and planned and actual cost on run records, the price table and programme budgets. Ledger files in your projects are not touched. <Button size="small" variant="danger" onClick={forget}>Delete</Button> <Button size="small" onClick={() => setSure(false)}>Cancel</Button></>}
      </p>
      {gone && <Flash variant={gone.keys ? "success" : "default"}>{gone.keys ? `Deleted: ${gone.lines.join("; ")}.` : "Nothing to delete: the app holds no cost records."}</Flash>}
    </div>
  );
}


const fig = (f: CostFigure | null | undefined) => (f ? <>{fmtUsage(f)} <Label variant="secondary">{f.provenance}</Label></> : <span className="muted">not set</span>);

/** Planned and actual cost for the latest run, each labelled measured, reported or estimated. Shown only while cost tracking is on. */
export function RunCost({ rec, ledger, onSaved }: { rec: RunRecord; ledger: Ledger | null; onSaved: (r: RunRecord) => void }) {
  const [t, setT] = useState(""), [m, setM] = useState(""), [c, setC] = useState("");
  const [prov, setProv] = useState<Provenance>("estimated");
  const [msg, setMsg] = useState<string | null>(null);
  const save = async (planned: CostFigure | null, actual: CostFigure | null) => {
    try { onSaved(await api.setRunCost(rec.id, planned, actual)); setMsg(null); } catch (e) { setMsg(String((e as Error)?.message ?? e)); }
  };
  const savePlanned = () => {
    const f = figureFromInputs(t, m, c, prov);
    if (f === "invalid") setMsg("Tokens, minutes and cost must be numbers, zero or more.");
    else if (!f) setMsg("Enter at least one figure.");
    else save(f, null);
  };
  const [prices, setPrices] = useState<PriceTable[]>([]);
  useEffect(() => { api.priceHistory().then(setPrices, () => setPrices([])); }, []);
  const price = prices.length ? prices.reduce((a, b) => (b.version > a.version ? b : a)) : null;
  const priceIt = () => {
    if (!price) return;
    const f = figureFromInputs(t, m, "", "estimated");
    if (f === "invalid" || !f || (f.tokens === null && f.minutes === null)) { setMsg("Enter tokens and/or minutes first."); return; }
    setC(computeCost(f.tokens, f.minutes, price).toFixed(2)); setProv("estimated"); setMsg(null);
  };
  const fromLedger = ledger?.parsed ? actualFromLedger(ledger.rows) : null;
  return (
    <div className="runcost">
      <p className="small">Planned: {fig(rec.planned)} · Actual: {fig(rec.actual)}</p>
      <div className="qtools">
        <TextInput size="small" aria-label="Planned tokens" placeholder="tokens" value={t} onChange={(e) => setT(e.target.value)} />
        <TextInput size="small" aria-label="Planned minutes" placeholder="minutes" value={m} onChange={(e) => setM(e.target.value)} />
        <TextInput size="small" aria-label="Planned cost" placeholder="cost" value={c} onChange={(e) => setC(e.target.value)} />
        <Select size="small" aria-label="Where the planned figure comes from" value={prov} onChange={(e) => setProv(e.target.value as Provenance)}>
          <Select.Option value="estimated">estimated</Select.Option>
          <Select.Option value="reported">reported</Select.Option>
          <Select.Option value="measured">measured</Select.Option>
        </Select>
        <Button size="small" disabled={!price} onClick={priceIt}>Price it</Button>
        <Button size="small" onClick={savePlanned}>Save planned</Button>
        <Button size="small" disabled={!fromLedger} onClick={() => fromLedger && save(null, fromLedger)}>Record actual from ledger (reported)</Button>
      </div>
      {msg && <p className="muted small">{msg}</p>}
      <UsageReader rec={rec} price={price} onSaved={onSaved} />
      <PriceEditor prices={prices} onSaved={(t) => setPrices([...prices, t])} />
      {rec.priceTable && <p className="muted small">This run's amounts use price table v{rec.priceTable.version} ({rec.priceTable.updated.slice(0, 10)}).</p>}
    </div>
  );
}

/** Unit prices for tokens and hours. Editing adds a version; earlier versions stay, and each run record keeps the one it was saved under. */
function PriceEditor({ prices, onSaved }: { prices: PriceTable[]; onSaved: (t: PriceTable) => void }) {
  const cur = prices.length ? prices.reduce((a, b) => (b.version > a.version ? b : a)) : null;
  const [open, setOpen] = useState(false);
  const [pm, setPm] = useState(""), [ph, setPh] = useState("");
  const [err, setErr] = useState<string | null>(null);
  const save = async () => {
    const a = Number(pm.replace(/[,$\s]/g, "")), b = Number(ph.replace(/[,$\s]/g, ""));
    if (!pm.trim() || !ph.trim() || !Number.isFinite(a) || !Number.isFinite(b) || a < 0 || b < 0) { setErr("Both prices must be numbers, zero or more."); return; }
    try { onSaved(await api.addPriceVersion(a, b)); setOpen(false); setErr(null); } catch (e) { setErr(String((e as Error)?.message ?? e)); }
  };
  return (
    <p className="muted small">
      Prices (approximate): {cur ? <>v{cur.version}: ${cur.perMillionTokens} per million tokens, ${cur.perHour} per hour</> : "not set"}.{" "}
      <button className="linkbtn" onClick={() => { setOpen(!open); setPm(cur ? String(cur.perMillionTokens) : ""); setPh(cur ? String(cur.perHour) : ""); }}>{open ? "Cancel" : cur ? "Edit prices" : "Set prices"}</button>
      {open && (
        <span className="qtools">
          <TextInput size="small" aria-label="Dollars per million tokens" placeholder="$ per million tokens" value={pm} onChange={(e) => setPm(e.target.value)} />
          <TextInput size="small" aria-label="Dollars per hour" placeholder="$ per hour" value={ph} onChange={(e) => setPh(e.target.value)} />
          <Button size="small" onClick={save}>Save as new version</Button>
        </span>
      )}
      {err && <> {err}</>}
    </p>
  );
}

const usd = (n: number) => `$${n.toFixed(2)}`;

/** Budget, spend and remaining for the project, with cost per merged item. Spend is what the ledger or run record reports. */
export function BudgetLine({ projectPath, ledger, rec }: { projectPath: string; ledger: Ledger | null; rec: RunRecord | null }) {
  const [budget, setB] = useState<number | null>(() => getBudget(localStorage, projectPath));
  const [edit, setEdit] = useState(false);
  const [text, setText] = useState("");
  const [err, setErr] = useState<string | null>(null);
  const sum = budgetSummary(budget, ledger?.parsed ? ledger.rows : [], rec?.actual);
  const save = () => {
    const raw = text.trim().replace(/[,$\s]/g, "");
    const v = raw === "" ? null : Number(raw);
    if (v !== null && (!Number.isFinite(v) || v < 0)) { setErr("The budget must be a number, zero or more."); return; }
    setBudget(localStorage, projectPath, v); setB(getBudget(localStorage, projectPath)); setEdit(false); setErr(null);
  };
  return (
    <p className="small">
      Budget: <b>{budget === null ? "not set" : usd(budget)}</b>
      {" · "}Spend (reported): <b>{sum.spend === null ? "unknown" : usd(sum.spend)}</b>
      {sum.remaining !== null && <>{" · "}{sum.remaining >= 0 ? <>Remaining: <b>{usd(sum.remaining)}</b></> : <b className="prtag">Over budget by {usd(-sum.remaining)}</b>}</>}
      {sum.perMerged !== null && <>{" · "}Per merged item: <b>{usd(sum.perMerged)}</b> ({sum.merged} merged)</>}
      {" "}<button className="linkbtn" onClick={() => { setEdit(!edit); setText(budget === null ? "" : String(budget)); }}>{edit ? "Cancel" : "Set budget"}</button>
      {edit && <span className="qtools"><TextInput size="small" aria-label="Budget in dollars" placeholder="$ budget (empty clears)" value={text} onChange={(e) => setText(e.target.value)} /><Button size="small" onClick={save}>Save budget</Button></span>}
      {err && <> {err}</>}
    </p>
  );
}

/** Optional: total the tokens Claude Code recorded for this project since the run was approved. Its own opt-in, naming the folder it reads. */
function UsageReader({ rec, price, onSaved }: { rec: RunRecord; price: PriceTable | null; onSaved: (r: RunRecord) => void }) {
  const [on, setOn] = useState(() => usageLogsOn(localStorage, rec.project));
  const [folders, setFolders] = useState<string[] | null>(null);
  const [msg, setMsg] = useState<string | null>(null);
  const review = async () => {
    try { setFolders((await api.usageFolders(rec.project, USAGE_TOOL)).folders); setMsg(null); } catch (e) { setMsg(String((e as Error)?.message ?? e)); }
  };
  const allow = () => { setUsageLogs(localStorage, rec.project, true); setOn(true); setFolders(null); };
  const off = () => { setUsageLogs(localStorage, rec.project, false); setOn(false); setMsg(null); };
  const read = async () => {
    try {
      const u = await api.readUsage(rec.project, USAGE_TOOL, rec.created);
      const f = actualFromUsage(u, price);
      if (!f) { setMsg(`No Claude Code usage found for this project since ${rec.created.slice(0, 16).replace("T", " ")} UTC.`); return; }
      onSaved(await api.setRunCost(rec.id, null, f));
      setMsg(`Read ${u.messages} messages in ${u.sessions} ${u.sessions === 1 ? "session" : "sessions"}: ${f.tokens?.toLocaleString()} tokens, plus ${u.cacheRead.toLocaleString()} cache reads not counted.${u.filesSkipped ? ` ${u.filesSkipped} files skipped (too large or too many).` : ""}`);
    } catch (e) { setMsg(String((e as Error)?.message ?? e)); }
  };
  return (
    <div className="muted small">
      {!on && !folders && <>Measured usage: the app can total the tokens Claude Code recorded for this project. <button className="linkbtn" onClick={review}>Review and allow…</button></>}
      {!on && folders && (
        <div className="box costbox">
          <p>This reads files <b>outside the project</b>, in this folder only:</p>
          <ul>{folders.map((f) => <li key={f}><code>{f}</code></li>)}</ul>
          <p>It reads only the token counts, times and message ids, never your conversations, and it never changes or copies those files. Nothing leaves this computer. You can turn it off again here.</p>
          <div className="actions"><Button variant="primary" size="small" onClick={allow}>Allow reading this folder</Button><Button size="small" onClick={() => setFolders(null)}>Cancel</Button></div>
        </div>
      )}
      {on && <>Claude Code usage logs: allowed. <Button size="small" onClick={read}>Read usage since this run was approved</Button> <button className="linkbtn" onClick={off}>Turn off</button></>}
      {msg && <p>{msg}</p>}
    </div>
  );
}
