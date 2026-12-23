import { useEffect, useState } from "react";
import { Button, Checkbox, Flash, FormControl, Label, Select, TextInput } from "@primer/react";
import { api } from "../lib/api";
import { UNLOCK } from "../lib/board";
import { HIDDEN_TEXT } from "../lib/org";
import { actualFromLedger, actualFromUsage, budgetSummary, computeCost, figureFromInputs, newerPriceNote, priceForRecord, visibleUsage } from "../lib/run";
import { priceUsedText, pricesText, usageReadText, useAmounts } from "../lib/amounts";
import { alerts, forecast, outliers } from "../lib/forecast";
import { getTokenBudget, parseTokenInput, setTokenBudget, tokenAlert, tokenSummary, TOKEN_LIMIT_ERROR } from "../lib/tokenBudget";
import type { CostFigure, Ledger, LedgerRow, PriceTable, Provenance, RunRecord, UsageTotals } from "../lib/types";
import { confirmConsent, getAlertShare, setAlertShare, getBudget, setBudget, setUsageLogs, usageLogsOn, USAGE_TOOL, EXPOSURE_PATHS, forgetCostData, loadConsent, NO_SWITCHES, setProjectCost, type Forgotten, type SwitchId } from "../lib/cost";

const NOTICE = "Cost tracking records and displays cost, budget and dollar-limit figures. These are sensitive. Token and minute counts are usage figures: they are shown without this notice, but they travel by the same paths below. This app keeps all of them on this computer only and sends them nowhere. They can still leave your computer if you commit them to a repository, give them to an AI session, return them through the MCP server, or export a file. Choose below what is allowed.";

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
  const [exposed, setExposed] = useState(false);
  const [exposeErr, setExposeErr] = useState<string | null>(null);
  const c = loadConsent(localStorage);
  useEffect(() => { api.costExposure().then((l) => setExposed(l.includes(projectPath)), () => setExposed(false)); }, [projectPath]);
  const setExposure = async (on: boolean) => {
    try { await api.setCostExposure(projectPath, on); setExposed(on); setExposeErr(null); } catch (e) { setExposeErr(String((e as Error)?.message ?? e)); }
  };
  return (
    <span className="costmarker">
      <Label variant="attention">Cost data on</Label>{" "}
      <button className="linkbtn" aria-expanded={open} onClick={() => setOpen(!open)}>{open ? "Hide" : "What leaves this machine?"}</button>
      {open && (
        <div className="box costbox">
          <p className="small">{NOTICE}</p>
          <Paths allow={c?.allow ?? NO_SWITCHES} />
          <FormControl disabled={!c?.allow.mcpCli}>
            <Checkbox checked={exposed} disabled={!c?.allow.mcpCli} onChange={(e) => setExposure(e.target.checked)} />
            <FormControl.Label>Include cost figures in MCP and command-line output for this project</FormControl.Label>
            <FormControl.Caption>{c?.allow.mcpCli ? "Off by default. The calling program, and so its model provider, would receive the figures." : "Not allowed: that path was left off in the cost notice."}</FormControl.Caption>
          </FormControl>
          {exposeErr && <p className="muted small">{exposeErr}</p>}
          <Button size="small" onClick={() => { api.setCostExposure(projectPath, false).catch(() => {}); setProjectCost(localStorage, projectPath, false); onChange(); }}>Turn cost data off for this project</Button>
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
    let runs = 0, versions = 0, budgets = 0, exposed = 0, exported = 0;
    let err = "";
    try { const r = await api.clearCostRecords(); runs = r.records; versions = r.priceVersions; budgets = r.programmeBudgets; exposed = r.exposureProjects; exported = r.exports; } catch (e) { err = String((e as Error)?.message ?? e); }
    const lines = [...f.lines];
    if (runs) lines.push(`planned and actual cost, and dollar limits, on ${runs} run ${runs === 1 ? "record" : "records"}`);
    if (versions) lines.push(`${versions} price-table ${versions === 1 ? "version" : "versions"}`);
    if (budgets) lines.push(`${budgets} project group ${budgets === 1 ? "budget" : "budgets"}`);
    if (exposed) lines.push(`permission to show cost in MCP and CLI output for ${exposed} ${exposed === 1 ? "project" : "projects"}`);
    if (exported) lines.push(`${exported} exported ${exported === 1 ? "report" : "reports"}`);
    if (err) lines.push(`NOT deleted: run record costs and prices (${err})`);
    setGone({ lines, keys: f.keys + runs + versions + budgets + exposed + exported + (err ? 1 : 0) });
    setSure(false); onChange();
  };

  return (
    <div className="costsetup">
      <p className="muted small">
        Cost tracking is <b>off</b> for this project. Run log figures are hidden. <Button size="small" onClick={enable}>Turn on cost tracking…</Button>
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
            : <>This removes the confirmed notice, cost tracking for all projects, and planned and actual cost and dollar limits on run records and their instructions files, the price table, project group budgets, MCP and CLI permissions and exported reports. Run log files in your projects are not touched. <Button size="small" variant="danger" onClick={forget}>Delete</Button> <Button size="small" onClick={() => setSure(false)}>Cancel</Button></>}
      </p>
      {gone && <Flash variant={gone.keys ? "success" : "default"}>{gone.keys ? `Deleted: ${gone.lines.join("; ")}.` : "Nothing to delete: the app holds no cost records."}</Flash>}
    </div>
  );
}


function Fig({ f, costOn = true }: { f: CostFigure | null | undefined; costOn?: boolean }) {
  const A = useAmounts();
  const text = f ? A.usage(visibleUsage(f, costOn)) : "";
  return f && text ? <>{text} <Label variant="secondary">{f.provenance}</Label></> : <span className="muted">not set</span>;
}

/** The latest run's planned and actual tokens and minutes, read-only. Shown while cost tracking is off: the dollar amount stays hidden and
 *  nothing here can be edited, because setting figures is part of cost tracking. */
export function RunUsage({ rec }: { rec: RunRecord }) {
  return <p className="small">Planned: <Fig f={rec.planned} costOn={false} /> · Actual: <Fig f={rec.actual} costOn={false} /></p>;
}

/** Planned and actual cost for the latest run, each labelled measured, reported or estimated. Shown only while cost tracking is on. */
export function RunCost({ rec, ledger, onSaved, masked }: { rec: RunRecord; ledger: Ledger | null; onSaved: (r: RunRecord) => void; masked: boolean }) {
  const A = useAmounts();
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
  const latest = prices.length ? prices.reduce((a, b) => (b.version > a.version ? b : a)) : null;
  const price = priceForRecord(rec.priceTable, latest);
  const priceIt = () => {
    if (!price) return;
    const f = figureFromInputs(t, m, "", "estimated");
    if (f === "invalid" || !f || (f.tokens === null && f.minutes === null)) { setMsg("Enter tokens and/or minutes first."); return; }
    setC(computeCost(f.tokens, f.minutes, price).toFixed(2)); setProv("estimated"); setMsg(null);
  };
  const fromLedger = ledger?.parsed ? actualFromLedger(ledger.rows) : null;
  return (
    <div className="runcost">
      <p className="small">Planned: <Fig f={rec.planned} /> · Actual: <Fig f={rec.actual} /></p>
      <div className="qtools">
        <TextInput size="small" aria-label="Planned tokens" placeholder="tokens" value={t} onChange={(e) => setT(e.target.value)} />
        <TextInput size="small" aria-label="Planned minutes" placeholder="minutes" value={m} onChange={(e) => setM(e.target.value)} />
        <TextInput size="small" aria-label="Planned cost" placeholder="cost" value={c} onChange={(e) => setC(e.target.value)} />
        <Select size="small" aria-label="Where the planned figure comes from" value={prov} onChange={(e) => setProv(e.target.value as Provenance)}>
          <Select.Option value="estimated">estimated</Select.Option>
          <Select.Option value="reported">reported</Select.Option>
        </Select>
        <Button size="small" disabled={!price} onClick={priceIt}>Price it</Button>
        <Button size="small" onClick={savePlanned}>Save planned</Button>
        <Button size="small" disabled={!fromLedger} onClick={() => fromLedger && save(null, fromLedger)}>Record actual from run log (reported)</Button>
      </div>
      {msg && <p className="muted small">{msg}</p>}
      <UsageReader rec={rec} price={price} onSaved={onSaved} masked={masked} />
      <PriceEditor hidden={A.hidden} prices={prices} onSaved={(t) => setPrices([...prices, t])} />
      {rec.priceTable && <p className="muted small">{priceUsedText(rec.priceTable, A.hidden)}{newerPriceNote(rec.priceTable, latest, A.hidden) && <> {newerPriceNote(rec.priceTable, latest, A.hidden)}</>}</p>}
    </div>
  );
}

/** Unit prices for tokens and hours. Editing adds a version; earlier versions stay, and each run record keeps the one it was saved under. */
function PriceEditor({ hidden, prices, onSaved }: { hidden: boolean; prices: PriceTable[]; onSaved: (t: PriceTable) => void }) {
  const cur = prices.length ? prices.reduce((a, b) => (b.version > a.version ? b : a)) : null;
  const [open, setOpen] = useState(false);
  const [pm, setPm] = useState(""), [ph, setPh] = useState("");
  const [cl, setCl] = useState<string[]>(["", "", "", ""]);
  const [err, setErr] = useState<string | null>(null);
  const save = async () => {
    const cn = cl.map((t) => t.trim().replace(/[,$\s]/g, ""));
    const cv = cn.map((t) => (t === "" ? null : Number(t)));
    if (cv.some((v) => v !== null && (!Number.isFinite(v) || v < 0))) { setErr("Per-class prices must be numbers, zero or more, or left empty."); return; }
    const a = Number(pm.replace(/[,$\s]/g, "")), b = Number(ph.replace(/[,$\s]/g, ""));
    if (!pm.trim() || !ph.trim() || !Number.isFinite(a) || !Number.isFinite(b) || a < 0 || b < 0) { setErr("Both prices must be numbers, zero or more."); return; }
    try { onSaved(await api.addPriceVersion(a, b, { perMillionInput: cv[0], perMillionOutput: cv[1], perMillionCacheCreation: cv[2], perMillionCacheRead: cv[3] })); setOpen(false); setErr(null); } catch (e) { setErr(String((e as Error)?.message ?? e)); }
  };
  return (
    <p className="muted small">
      Prices (approximate): {pricesText(cur, hidden)}.{" "}
      {!hidden && <button className="linkbtn" onClick={() => { setOpen(!open); setPm(cur ? String(cur.perMillionTokens) : ""); setPh(cur ? String(cur.perHour) : ""); setCl([cur?.perMillionInput, cur?.perMillionOutput, cur?.perMillionCacheCreation, cur?.perMillionCacheRead].map((v) => (v == null ? "" : String(v)))); }}>{open ? "Cancel" : cur ? "Edit prices" : "Set prices"}</button>}
      {open && !hidden && (
        <span className="qtools">
          <TextInput size="small" aria-label="Dollars per million tokens" placeholder="$ per million tokens" value={pm} onChange={(e) => setPm(e.target.value)} />
          <TextInput size="small" aria-label="Dollars per hour" placeholder="$ per hour" value={ph} onChange={(e) => setPh(e.target.value)} />
          {["input", "output", "cache creation", "cache read"].map((n, i) => (
            <TextInput key={n} size="small" aria-label={`Dollars per million ${n} tokens (optional)`} placeholder={`$ per million ${n} (optional)`} value={cl[i]} onChange={(e) => setCl(cl.map((x, j) => (j === i ? e.target.value : x)))} />
          ))}
          <Button size="small" onClick={save}>Save as new version</Button>
        </span>
      )}
      {err && <> {err}</>}
    </p>
  );
}

/** A pointer to Cost when a budget alert is active, for the run it concerns. The alert itself is written out there. */
export function CostAlertNote({ projectPath, ledger, rec, combined, costOn, onCost }: { projectPath: string; ledger: Ledger | null; rec: RunRecord | null; combined: LedgerRow[]; costOn: boolean; onCost: () => void }) {
  const rows = ledger?.parsed ? ledger.rows : [];
  const share = getAlertShare(localStorage);
  const budget = costOn ? getBudget(localStorage, projectPath) : null;
  const money = costOn && alerts({ budget, spend: budgetSummary(budget, rows, rec?.actual, combined).spend, runCap: rec?.limits.runUsd ?? null, remaining: forecast(combined, rows.length ? rows : combined).remaining, medianCost: outliers(combined).median, sharePct: share }).length > 0;
  const tokenCap = getTokenBudget(localStorage, projectPath);
  const tokens = !!tokenAlert(tokenCap, tokenSummary(tokenCap, rows, rec?.actual, combined).spent, share);
  if (!money && !tokens) return null;
  return (
    <Flash variant="warning" className="topflash">
      A {money && tokens ? "cost and a token" : money ? "cost" : "token"} alert is active. <button type="button" className="linkbtn" onClick={onCost}>Open Cost</button>
    </Flash>
  );
}

/** Budget, spend and remaining for the project, with cost per merged item, a forecast range, costly items and soft alerts.
 *  Spend is what the ledger or run record reports. Every figure honours the hide-amounts switch. */
/** `combined` is the ledger's rows with the lead runner's added (see `mergeRunner`). */
export function BudgetLine({ projectPath, ledger, rec, combined, masked }: { projectPath: string; ledger: Ledger | null; rec: RunRecord | null; combined: LedgerRow[]; masked: boolean }) {
  const A = useAmounts();
  const [budget, setB] = useState<number | null>(() => getBudget(localStorage, projectPath));
  const [share, setShare] = useState<number>(() => getAlertShare(localStorage));
  const [edit, setEdit] = useState(false);
  const [text, setText] = useState("");
  const [shareText, setShareText] = useState("");
  const [err, setErr] = useState<string | null>(null);
  const rows = ledger?.parsed ? ledger.rows : [];
  const sum = budgetSummary(budget, rows, rec?.actual, combined);
  // the session ledger's queue says what remains; the runner's jobs may be the same items
  const fc = forecast(combined, rows.length ? rows : combined);
  const out = outliers(combined);
  const warn = alerts({ budget, spend: sum.spend, runCap: rec?.limits.runUsd ?? null, remaining: fc.remaining, medianCost: out.median, sharePct: share });
  const save = () => {
    const raw = text.trim().replace(/[,$\s]/g, "");
    const v = raw === "" ? null : Number(raw);
    if (v !== null && (!Number.isFinite(v) || v < 0)) { setErr("The budget must be a number, zero or more."); return; }
    const pct = Number(shareText.trim());
    if (!setAlertShare(localStorage, pct)) { setErr("The alert level must be a whole percent from 1 to 100."); return; }
    setBudget(localStorage, projectPath, v); setB(getBudget(localStorage, projectPath)); setShare(getAlertShare(localStorage)); setEdit(false); setErr(null);
  };
  const range = (r: { low: number; high: number }, fmt: (n: number) => string) => `${fmt(r.low)} to ${fmt(r.high)}`;
  const tok = (n: number) => A.usage({ tokens: Math.round(n) });
  return (
    <>
      {warn.map((a) => <Flash key={a.kind} variant="warning" className="topflash">{A.hidden ? "A cost alert is active (amounts hidden)." : a.text} The app cannot stop a session you run yourself.</Flash>)}
      <p className="small">
        Budget: <b>{budget === null ? "not set" : A.usd(budget)}</b>
        {" · "}Spend (reported): <b>{sum.spend === null ? "unknown" : A.usd(sum.spend)}</b>
        {sum.remaining !== null && <>{" · "}{sum.remaining >= 0 ? <>Remaining: <b>{A.usd(sum.remaining)}</b></> : <b className="prtag">Over budget by {A.usd(-sum.remaining)}</b>}</>}
        {sum.perMerged !== null && <>{" · "}Per merged item: <b>{A.usd(sum.perMerged)}</b> ({sum.merged} merged)</>}
        {!A.hidden && <>{" "}<button className="linkbtn" onClick={() => { setEdit(!edit); setText(budget === null ? "" : String(budget)); setShareText(String(share)); }}>{edit ? "Cancel" : "Set budget"}</button></>}
        {edit && !A.hidden && (
          <span className="qtools">
            <TextInput size="small" aria-label="Budget in dollars" placeholder="$ budget (empty clears)" value={text} onChange={(e) => setText(e.target.value)} />
            <TextInput size="small" aria-label="Alert at percent of budget" placeholder="alert at %" value={shareText} onChange={(e) => setShareText(e.target.value)} />
            <Button size="small" onClick={save}>Save</Button>
          </span>
        )}
        {err && <> {err}</>}
      </p>
      {fc.remaining > 0 && (
        <p className="small">
          Forecast for the {fc.remaining} remaining {fc.remaining === 1 ? "item" : "items"} <Label variant="secondary">estimated</Label>{" "}
          {fc.cost || fc.tokens
            ? <>{fc.tokens && <>{range(fc.tokens, tok)}</>}{fc.tokens && fc.cost && " · "}{fc.cost && <>{range(fc.cost, A.usd)}</>} <span className="muted">(middle half of {fc.basedOn} merged items, median {fc.cost ? A.usd(fc.cost.mid) : tok(fc.tokens!.mid)})</span></>
            : <span className="muted">needs cost or token figures on at least 3 merged items.</span>}
        </p>
      )}
      {(out.items.length > 0 || out.reworkCost !== null) && (
        <p className="small">
          {out.items.length > 0 && <>Costly items (over {2}× the {A.usd(out.median ?? 0)} median): {out.items.slice(0, 5).map((i) => `${masked ? HIDDEN_TEXT : i.item.length > 40 ? `${i.item.slice(0, 39)}…` : i.item} (${A.hidden ? "hidden" : `${i.times.toFixed(1)}×`})`).join(", ")}. </>}
          {out.reworkCost !== null && <>Rework: {out.reworkItems} {out.reworkItems === 1 ? "row" : "rows"} marked retried or reworked cost {A.usd(out.reworkCost)} <span className="muted">(read from the status and note text)</span>.</>}
        </p>
      )}
    </>
  );
}

/** Optional: total the tokens Claude Code recorded for this project since the run was approved. Its own opt-in, naming the folder it reads. */
export function UsageReader({ rec, price, onSaved, masked }: { rec: RunRecord; price: PriceTable | null; onSaved: (r: RunRecord) => void; masked: boolean }) {
  const A = useAmounts();
  const [read_, setRead] = useState<{ u: UsageTotals; tokens: number | null } | null>(null);
  // read on each draw: "delete every cost record" takes the permission away while this stays mounted
  const on = usageLogsOn(localStorage, rec.project);
  const [, redraw] = useState(0);
  const [folders, setFolders] = useState<string[] | null>(null);
  const [capNote, setCapNote] = useState("");
  const [msg, setMsg] = useState<string | null>(null);
  const review = async () => {
    try { const r = await api.usageFolders(rec.project, USAGE_TOOL); setFolders(r.folders); setCapNote(r.capped ? `Only the first ${r.folders.length} of ${r.total} folders are read.` : ""); setMsg(null); } catch (e) { setMsg(String((e as Error)?.message ?? e)); }
  };
  const allow = () => { setUsageLogs(localStorage, rec.project, true); redraw((n) => n + 1); setFolders(null); };
  const off = () => { setUsageLogs(localStorage, rec.project, false); redraw((n) => n + 1); setMsg(null); setRead(null); };
  const read = async () => {
    try {
      const u = await api.readUsage(rec.project, USAGE_TOOL, rec.created, new Date().toISOString());
      const f = actualFromUsage(u, price);
      if (!f) { setMsg(`No Claude Code usage found for this project since ${rec.created.slice(0, 16).replace("T", " ")} UTC.`); return; }
      onSaved(await api.setRunCost(rec.id, null, f));
      setMsg(null); setRead({ u, tokens: f.tokens });
    } catch (e) { setMsg(String((e as Error)?.message ?? e)); }
  };
  return (
    <div className="muted small">
      {!on && !folders && <>Measured usage: the app can total the tokens Claude Code recorded for this project. <button className="linkbtn" onClick={review}>Review and allow…</button></>}
      {!on && folders && masked && <p>🔒 {UNLOCK} to review the folders before allowing this.</p>}
      {!on && folders && !masked && (
        <div className="box costbox">
          <p>This reads files <b>outside the project</b>, in {folders.length === 1 ? "this folder" : "these folders (this project and its git worktrees)"} only:</p>
          <ul>{folders.map((f) => <li key={f}><code>{f}</code></li>)}</ul>
          {capNote && <p>{capNote}</p>}
          <p>It reads only the token counts, times and message ids, never your conversations, and it never changes or copies those files. Nothing leaves this computer. You can turn it off again here.</p>
          <div className="actions"><Button variant="primary" size="small" onClick={allow}>Allow reading {folders.length === 1 ? "this folder" : "these folders"}</Button><Button size="small" onClick={() => setFolders(null)}>Cancel</Button></div>
        </div>
      )}
      {on && <>Claude Code usage logs: allowed. <Button size="small" onClick={read}>Read usage since this run was approved</Button> <button className="linkbtn" onClick={off}>Turn off</button></>}
      {msg && <p>{masked ? "The usage could not be read, or none was found." : msg}</p>}
      {!msg && read_ && <p>{usageReadText(read_.u, read_.tokens, A.hidden)}</p>}
    </div>
  );
}

/** Write an unencrypted CSV or Markdown report of the ledger. The usage-only report (tokens and minutes) is always offered; the full report with
 *  cost only when `full` (cost tracking on and the notice allowed exports). Never while amounts are hidden. */
export function ExportPanel({ projectPath, ledgerPath, full, masked, useGh }: { projectPath: string; ledgerPath: string; full: boolean; masked: boolean; useGh: boolean }) {
  const A = useAmounts();
  const [dir, setDir] = useState<string | null>(null);
  const [open, setOpen] = useState(false);
  const [done, setDone] = useState<string | null>(null);
  const [err, setErr] = useState<string | null>(null);
  useEffect(() => { if (open) api.exportsDir().then(setDir, (e) => setErr(String((e as Error)?.message ?? e))); }, [open]);
  const go = async (format: "csv" | "markdown", includeCost: boolean) => {
    try { setDone(await api.exportReport(projectPath, ledgerPath, format, includeCost ? getBudget(localStorage, projectPath) : null, includeCost, useGh)); setErr(null); } catch (e) { setErr(String((e as Error)?.message ?? e)); }
  };
  if (A.hidden) return <p className="muted small">Exporting is off while amounts are hidden.</p>;
  return (
    <p className="small">
      <button className="linkbtn" aria-expanded={open} onClick={() => setOpen(!open)}>{open ? "Close export" : full ? "Export report…" : "Export usage report…"}</button>
      {open && (
        <span className="box costbox" style={{ display: "block" }}>
          <b>The file is not encrypted.</b> It will be written to <code>{dir ?? "…"}</code>, as a new file named after the project and the time, and the full path is shown here when it is done. Anyone who can read that folder, or who you send the file to, can read the figures. {full ? "A usage report has tokens and minutes only; a cost report also has the cost column, the spend and the budget. " : "This report has tokens and minutes only, no cost figures. "}Nothing is exported automatically, and "Delete every cost record" removes these files.
          <span className="actions">
            <Button size="small" onClick={() => go("csv", false)}>Export usage CSV</Button>
            <Button size="small" onClick={() => go("markdown", false)}>Export usage Markdown</Button>
            {full && <Button size="small" onClick={() => go("csv", true)}>Export cost CSV</Button>}
            {full && <Button size="small" onClick={() => go("markdown", true)}>Export cost Markdown</Button>}
          </span>
          {done && <span style={{ display: "block" }}>Saved: <code>{done}</code></span>}
          {err && <span style={{ display: "block" }}>{masked ? "The report could not be written." : err}</span>}
        </span>
      )}
    </p>
  );
}

/** Token budget for the project. Tokens are usage, not money, so this shows with cost tracking off. A request with a soft alert: nothing is enforced. */
export function TokenBudgetLine({ projectPath, ledger, rec, combined }: { projectPath: string; ledger: Ledger | null; rec: RunRecord | null; combined: LedgerRow[] }) {
  const A = useAmounts();
  const [budget, setB] = useState<number | null>(() => getTokenBudget(localStorage, projectPath));
  const [edit, setEdit] = useState(false);
  const [text, setText] = useState("");
  const [err, setErr] = useState<string | null>(null);
  useEffect(() => { setB(getTokenBudget(localStorage, projectPath)); setEdit(false); setErr(null); }, [projectPath]);
  const sum = tokenSummary(budget, ledger?.parsed ? ledger.rows : [], rec?.actual, combined);
  const warn = tokenAlert(budget, sum.spent, getAlertShare(localStorage));
  const save = () => {
    const v = parseTokenInput(text);
    if (v === "bad" || !setTokenBudget(localStorage, projectPath, v)) { setErr(TOKEN_LIMIT_ERROR.replace("limit", "budget")); return; }
    setB(getTokenBudget(localStorage, projectPath)); setEdit(false); setErr(null);
  };
  if (budget === null && sum.spent === null && !edit) {
    return <p className="small">Token budget: <b>not set</b>{!A.hidden && <>{" "}<button className="linkbtn" onClick={() => { setEdit(true); setText(""); }}>Set token budget</button></>}</p>;
  }
  return (
    <>
      {warn && <Flash variant="warning" className="topflash">{A.hidden ? "A token alert is active (amounts hidden)." : warn} This is only a warning: nothing is enforced and the app cannot stop a session you run yourself.</Flash>}
      <p className="small">
        Token budget: <b>{budget === null ? "not set" : A.usage({ tokens: budget })}</b>
        {" · "}Tokens used: <b>{sum.spent === null ? "unknown" : A.usage({ tokens: sum.spent })}</b>
        {sum.remaining !== null && <>{" · "}{sum.remaining >= 0 ? <>Remaining: <b>{A.usage({ tokens: sum.remaining })}</b></> : <b className="prtag">Over by {A.usage({ tokens: -sum.remaining })}</b>}</>}
        {!A.hidden && <>{" "}<button className="linkbtn" onClick={() => { setEdit(!edit); setText(budget === null ? "" : String(budget)); }}>{edit ? "Cancel" : "Set token budget"}</button></>}
        {edit && !A.hidden && (
          <span className="qtools">
            <TextInput size="small" aria-label="Token budget" placeholder="tokens (empty clears)" value={text} onChange={(e) => setText(e.target.value)} />
            <Button size="small" onClick={save}>Save</Button>
          </span>
        )}
        {err && <> {err}</>}
      </p>
    </>
  );
}
