import { useCallback, useEffect, useMemo, useState } from "react";
import { Button, Checkbox, Flash, FormControl, IconButton, Label, TextInput } from "@primer/react";
import { ArrowDownIcon, ArrowUpIcon, CopyIcon, PlayIcon, SyncIcon } from "@primer/octicons-react";
import { api, isDesktop } from "../lib/api";
import { useAmounts } from "../lib/amounts";
import { itemView, UNLOCK } from "../lib/board";
import { HIDDEN_TEXT, visibilityOf } from "../lib/org";
import { sessionState, buildApproval, changedSince, hasCostColumns, hasCostFigures, visibleUsage, ledgerBehind, LEDGER_META, ledgerTotals, mergeQueue, moveId, queueItems, resumePrompt, topN } from "../lib/run";
import type { Item, Ledger, Limits, OnHold, Project, Queue as QueueData, RunRecord, Session, LedgerRow, PriceTable } from "../lib/types";
import { ago } from "../lib/format";
import { exportKinds, exposureWarning, loadConsent, projectCostOn } from "../lib/cost";
import { parseTokenInput, TOKEN_LIMIT_ERROR } from "../lib/tokenBudget";
import { latestPrice, mergeRunner, priceRunnerRows } from "../lib/runnerUsage";
import { BudgetLine, TokenBudgetLine, CostMarker, CostSetup, ExportPanel, RunCost, RunUsage, UsageReader } from "./CostPanel";
import { setGlobalTool, setProjectTool, TOOLS, toolFor, toolInfo, useTool, type ToolId } from "../lib/tool";
import { Tag, useCopy } from "./ui";
import { SharePrivateSwitch } from "./SharePrivate";
import starterLead from "../../crates/project-core/src/starter_lead.md?raw";

const ON_KEY = "pe.run.on";
const LEDGER_KEY = "pe.run.ledger.";
const WORKTREE_EXPLORER = "https://github.com/oratiostudio/worktree-explorer";
const SHOWN = 40;

const loadOn = (): string[] => { try { return JSON.parse(localStorage.getItem(ON_KEY) ?? "[]"); } catch { return []; } };

export function RunView({ p, useGh, onRefresh, masked }: { p: Project; useGh: boolean; onRefresh: () => void; masked: boolean }) {
  const [on, setOn] = useState<boolean>(() => loadOn().includes(p.path));
  const toggle = (v: boolean) => {
    const rest = loadOn().filter((x) => x !== p.path);
    localStorage.setItem(ON_KEY, JSON.stringify(v ? [...rest, p.path] : rest));
    setOn(v);
  };

  if (!on) {
    return (
      <div className="box runoff">
        <h2 className="h2" style={{ marginTop: 8 }}>Run</h2>
        <p>
          Approve a queue of the unfinished work in <b>{p.name}</b> once, then hand it to an AI coding session that follows the project's own lead prompt.
          Nothing here changes the project: the queue is written to this app's data folder, and the session starts only when you click.
        </p>
        <p className="muted small">It is off for every project until you turn it on. {p.queue.ready.length} items are ready and {p.queue.onHold.length} are on hold.</p>
        <Button variant="primary" onClick={() => toggle(true)}>Turn on Run for this project</Button>
      </div>
    );
  }
  return (
    <div className="run">
      <div className="runbar">
        <span className="muted small">Run is on for this project.</span>
        <button className="linkbtn small" onClick={() => toggle(false)}>Turn off</button>
      </div>
      <ToolPicker path={p.path} />
      <Sessions path={p.path} masked={masked} />
      <Queue p={p} onRefresh={onRefresh} masked={masked} />
      <Progress p={p} useGh={useGh} onRefresh={onRefresh} masked={masked} />
    </div>
  );
}

/** Live Claude Code sessions in this folder, from `claude agents --json`: state and process id only, nothing from the sessions themselves. */
function Sessions({ path, masked }: { path: string; masked: boolean }) {
  const [list, setList] = useState<{ installed: boolean; sessions: Session[] } | null>(null);
  const [err, setErr] = useState<string | null>(null);
  const load = useCallback(() => {
    api.listSessions(path).then((r) => { setList(r); setErr(null); }).catch((e) => setErr(String((e as Error)?.message ?? e)));
  }, [path]);
  useEffect(() => {
    load();
    const t = setInterval(() => { if (!document.hidden) load(); }, 10000);
    return () => clearInterval(t);
  }, [load]);
  return (
    <div className="sessions box">
      <div className="sessionsbar">
        <b className="small">Sessions in this folder</b>
        <button className="linkbtn small" onClick={load}>Refresh</button>
      </div>
      {err && <p className="muted small">Could not read the sessions{!masked && `: ${err}`}</p>}
      {list && !list.installed && <p className="muted small">Claude Code was not found on your PATH, so its sessions cannot be listed.</p>}
      {list?.installed && list.sessions.length === 0 && <p className="muted small">No Claude Code sessions are running in this folder.</p>}
      {list && <SessionList sessions={list.sessions} masked={masked} />}
      <p className="muted small">Only each session's state and process id are read: no output or transcript. Sessions from other tools are not listed yet.</p>
    </div>
  );
}

/** A session is often named after its task, and what it waits for can quote one, so neither is shown when masked. */
export function SessionList({ sessions, masked }: { sessions: Session[]; masked: boolean }) {
  return (
    <>
      {sessions.map((s) => {
        const st = sessionState(masked ? { status: s.status, waitingFor: null } : s);
        return (
          <div key={s.pid} className={`session ${st.tone}`}>
            <span className="sdot" aria-hidden="true" />
            <span className="sname">{masked ? "Private session" : s.name || "(unnamed session)"}</span>
            <span className="sstate">{st.label}</span>
            <span className="muted small">started {ago(s.startedAtMs / 1000)} · pid {s.pid}</span>
          </div>
        );
      })}
    </>
  );
}

/** Which AI tool launches use: one choice for every project, and an optional different one for this project. */
function ToolPicker({ path }: { path: string }) {
  const t = useTool(path);
  return (
    <div className="toolpick small">
      <label>AI tool for this project{" "}
        <select aria-label="AI tool for this project" value={t.own ?? ""} onChange={(e) => setProjectTool(path, e.target.value === "" ? null : (e.target.value as ToolId))}>
          <option value="">Same as the default ({toolInfo(t.global).name})</option>
          {TOOLS.map((x) => <option key={x.id} value={x.id}>{x.name}</option>)}
        </select>
      </label>
      <label>Default for every project{" "}
        <select aria-label="Default AI tool for every project" value={t.global} onChange={(e) => setGlobalTool(e.target.value as ToolId)}>
          {TOOLS.map((x) => <option key={x.id} value={x.id}>{x.name}</option>)}
        </select>
      </label>
      <span className="muted">The tool must be installed and on your PATH. The prompt is the same for every tool.</span>
    </div>
  );
}

function numOrNull(v: string): number | null {
  const n = Number(v);
  return v.trim() !== "" && Number.isFinite(n) && n > 0 ? n : null;
}

function tokenLimit(v: string): number | null {
  const n = parseTokenInput(v);
  return typeof n === "number" && n > 0 ? n : null;
}

export function Queue({ p: scanned, onRefresh, masked }: { p: Project; onRefresh: () => void; masked: boolean }) {
  // Stale branch claims need a worktree snapshot with the live check, so it is read here, in the Run tab, and only on the desktop.
  const [snap, setSnap] = useState<QueueData | null>(null);
  useEffect(() => {
    if (!isDesktop || !scanned.git) return;
    let live = true;
    api.worktrees(scanned, true).then((r) => live && setSnap(r.queue)).catch(() => live && setSnap(null));
    return () => { live = false; };
  }, [scanned]);
  const p = useMemo(() => (snap ? { ...scanned, queue: mergeQueue(scanned.queue, snap) } : scanned), [scanned, snap]);
  const initial = useMemo(() => p.queue.ready.map((e) => e.id), [p.queue]);
  const tool = useTool(p.path);
  const [order, setOrder] = useState<string[]>(initial);
  const [included, setIncluded] = useState<Set<string>>(new Set(initial));
  const [topInput, setTopInput] = useState("5");
  const [all, setAll] = useState(false);
  const [held, setHeld] = useState(false);
  const [lim, setLim] = useState({ perItemMinutes: "", perItemUsd: "", runMinutes: "", runUsd: "", perItemTokens: "", runTokens: "" });
  const [msg, setMsg] = useState<{ ok: boolean; text: string } | null>(null);
  // the approval stands even when it could not be added to the permanent record
  const [unsaved, setUnsaved] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [shareMoney, setShareMoney] = useState(false);
  const [previewOpen, setPreviewOpen] = useState(false);
  const [preview, setPreview] = useState<{ handoff: string; prompt: string } | string | null>(null);
  const c = useCopy();

  // a new scan replaces the queue
  useEffect(() => { setOrder(initial); setIncluded(new Set(initial)); }, [initial]);

  const items = queueItems(p, order);
  const shown = all ? items : items.slice(0, SHOWN);
  const chosen = items.filter((i) => included.has(i.id)).length;
  const moneySet = numOrNull(lim.perItemUsd) !== null || numOrNull(lim.runUsd) !== null;
  const mayShareMoney = !!loadConsent(localStorage)?.allow.handoff;
  // dollar limits go to the session only when the owner allowed that path in the cost notice and ticked the box here
  const sendMoney = shareMoney && mayShareMoney && moneySet;
  const limits = (): Limits => ({ perItemMinutes: numOrNull(lim.perItemMinutes), perItemUsd: numOrNull(lim.perItemUsd), runMinutes: numOrNull(lim.runMinutes), runUsd: numOrNull(lim.runUsd), perItemTokens: tokenLimit(lim.perItemTokens), runTokens: tokenLimit(lim.runTokens) });
  const tokenBad = parseTokenInput(lim.perItemTokens) === "bad" || parseTokenInput(lim.runTokens) === "bad";

  const approve = async (start: boolean) => {
    const { items: a, onHold } = buildApproval(p, order, included);
    if (tokenBad) { setMsg({ ok: false, text: TOKEN_LIMIT_ERROR }); return; }
    setBusy(true); setMsg(null); setUnsaved(null);
    try {
      const r = await api.approveRun(p.path, a, onHold, limits(), p.leadPrompt, start, sendMoney, toolFor(p.path));
      setUnsaved(r.recordWarning ?? null);
      if (start) {
        if (r.pastePrompt) { await navigator.clipboard.writeText(r.prompt); setMsg({ ok: true, text: `Approved ${a.length} items and opened ${toolInfo(toolFor(p.path)).short} on the project. The prompt is copied: paste it in the new session.` }); }
        else if (!r.launched) { await navigator.clipboard.writeText(r.command); setMsg({ ok: true, text: "No terminal could be started here: the command is copied. Paste it in a terminal." }); }
        else setMsg({ ok: true, text: `Approved ${a.length} items and started ${toolInfo(toolFor(p.path)).short} in ${r.terminal ?? "a terminal"}.` });
      } else {
        await navigator.clipboard.writeText(r.prompt);
        setMsg({ ok: true, text: `Approved ${a.length} items. The prompt is copied: paste it into your AI tool in ${p.name}.` });
      }
      window.dispatchEvent(new Event("pe-run-approved"));
    } catch (e) {
      setMsg({ ok: false, text: String((e as Error)?.message ?? e) });
    } finally {
      setBusy(false);
    }
  };

  useEffect(() => {
    if (!previewOpen || masked) return;
    let live = true;
    const { items: a, onHold } = buildApproval(p, order, included);
    if (a.length === 0) { setPreview("Select at least one item to see what the session would receive."); return; }
    api.previewHandoff(p.path, a, onHold, limits(), p.leadPrompt, sendMoney).then((r) => live && setPreview(r), (e) => live && setPreview(String((e as Error)?.message ?? e)));
    return () => { live = false; };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [previewOpen, masked, order, included, lim, sendMoney, p]);

  if (items.length === 0 && p.queue.onHold.length === 0) {
    return <div className="empty">Nothing to queue: no unfinished roadmap or backlog items were found in {p.name}.</div>;
  }

  // A stale claim is never ticked by default; ticking one puts it at the end of the queue, unticking removes it again.
  const takeBack = (id: string, on: boolean) => {
    setOrder(on ? [...order.filter((x) => x !== id), id] : order.filter((x) => x !== id));
    const s = new Set(included);
    if (on) s.add(id); else s.delete(id);
    setIncluded(s);
  };
  const stale = p.queue.onHold.filter((h) => h.stale).length;

  const noLead = !p.leadPrompt;
  const createStarter = async () => {
    setBusy(true); setMsg(null);
    try {
      const rel = await api.createStarterLead(p.path);
      setMsg({ ok: true, text: `Created ${rel} in ${p.name}. Edit it to match how the project works, then commit it.` });
      onRefresh();
    } catch (e) {
      setMsg({ ok: false, text: String((e as Error)?.message ?? e) });
    } finally {
      setBusy(false);
    }
  };
  return (
    <section aria-label="Queue">
      <h2 className="h2">Ready to run · {items.length}</h2>
      <p className="muted small">
        {noLead
          ? <>No lead prompt was found in this project (a file such as <code>prompts/dev-lead.md</code>). The session will get only the approved queue and a plain "one item at a time, ask before anything outward-facing" instruction. A lead prompt gives it your project's own rules.</>
          : <>Lead prompt: <code>{p.leadPrompt}</code>. The session follows it from the repository.</>}
      </p>
      {noLead && (
        <details className="starter">
          <summary>View the starter lead prompt</summary>
          <p className="muted small">
            A generic prompt that works with any AI coding tool: it reads the approved queue, works one item at a time to a reviewed pull request, keeps a run log this tab can read, and stops to ask when a decision is yours.
            It does not merge unless you change that line. Nothing is written to the project unless you click the button.
          </p>
          <pre className="starterbox" tabIndex={0}>{starterLead}</pre>
          <div className="actions">
            <Button size="small" leadingVisual={CopyIcon} onClick={() => c.copy("starter", starterLead)}>{c.done === "starter" ? "Copied ✓" : "Copy starter prompt"}</Button>
            <Button size="small" disabled={busy} onClick={createStarter}>Create prompts/dev-lead.md in {p.name}</Button>
          </div>
        </details>
      )}
      <div className="qtools">
        <Button size="small" onClick={() => setIncluded(new Set(items.map((i) => i.id)))}>Select all</Button>
        <Button size="small" onClick={() => setIncluded(new Set())}>Select none</Button>
        <span className="topn">
          <TextInput aria-label="How many from the top" size="small" type="number" min={1} value={topInput} onChange={(e) => setTopInput(e.target.value)} style={{ width: 70 }} />
          <Button size="small" onClick={() => setIncluded(new Set(topN(order, Number(topInput) || 0).filter((id) => items.some((i) => i.id === id))))}>Select top {Number(topInput) || 0}</Button>
        </span>
        <span className="muted small">{chosen} of {items.length} selected</span>
      </div>
      <ol className="qlist">
        {shown.map((i, n) => (
          <li key={i.id} className={included.has(i.id) ? "" : "off"}>
            <Checkbox aria-label={`Include: ${masked ? `item ${n + 1}, ` : ""}${itemView(i, masked).full}`} checked={included.has(i.id)} onChange={(e) => { const s = new Set(included); if (e.target.checked) s.add(i.id); else s.delete(i.id); setIncluded(s); }} />
            <span className="qn" aria-hidden>{n + 1}</span>
            <span className="qtext">
              <span className="itext">{itemView(i, masked).full}</span>
              <span className="imeta">{!masked && <>{i.section || i.file} · <code>{i.file}:{i.line}</code></>}{i.state === "partial" && <>{!masked && " · "}{LEDGER_META.building.glyph} part-built</>}</span>
            </span>
            <IconButton size="small" variant="invisible" icon={ArrowUpIcon} aria-label="Move up" disabled={order[0] === i.id} onClick={() => setOrder(moveId(order, i.id, -1))} />
            <IconButton size="small" variant="invisible" icon={ArrowDownIcon} aria-label="Move down" disabled={order[order.length - 1] === i.id} onClick={() => setOrder(moveId(order, i.id, 1))} />
          </li>
        ))}
      </ol>
      {!all && items.length > SHOWN && <button className="more" onClick={() => setAll(true)}>+ {items.length - SHOWN} more</button>}

      <h3 className="h3">Limits you want the session to respect (optional)</h3>
      <div className="limits">
        <FormControl><FormControl.Label>Minutes per item</FormControl.Label><TextInput type="number" min={1} value={lim.perItemMinutes} onChange={(e) => setLim({ ...lim, perItemMinutes: e.target.value })} /></FormControl>
        <FormControl><FormControl.Label>Dollars per item</FormControl.Label><TextInput type="number" min={1} value={lim.perItemUsd} onChange={(e) => setLim({ ...lim, perItemUsd: e.target.value })} /></FormControl>
        <FormControl><FormControl.Label>Minutes for the run</FormControl.Label><TextInput type="number" min={1} value={lim.runMinutes} onChange={(e) => setLim({ ...lim, runMinutes: e.target.value })} /></FormControl>
        <FormControl><FormControl.Label>Dollars for the run</FormControl.Label><TextInput type="number" min={1} value={lim.runUsd} onChange={(e) => setLim({ ...lim, runUsd: e.target.value })} /></FormControl>
        <FormControl><FormControl.Label>Tokens per item</FormControl.Label><TextInput type="number" min={1} step={1} value={lim.perItemTokens} onChange={(e) => setLim({ ...lim, perItemTokens: e.target.value })} /></FormControl>
        <FormControl><FormControl.Label>Tokens for the run</FormControl.Label><TextInput type="number" min={1} step={1} value={lim.runTokens} onChange={(e) => setLim({ ...lim, runTokens: e.target.value })} /></FormControl>
      </div>
      <p className="muted small">These go into the session instructions as a request. This app cannot enforce them on a session you run yourself. Token limits are usage figures, not money, so they are always included.{tokenBad && <> <b>{TOKEN_LIMIT_ERROR}</b></>}</p>
      {moneySet && (
        <FormControl disabled={!mayShareMoney}>
          <Checkbox checked={sendMoney} disabled={!mayShareMoney} onChange={(e) => setShareMoney(e.target.checked)} />
          <FormControl.Label>Share my dollar limits with the session</FormControl.Label>
          <FormControl.Caption>{mayShareMoney ? "Off by default: money figures go to the AI tool and its provider." : "Not shared: that path was left off in the cost notice, so only the time limits are sent to the session."}</FormControl.Caption>
        </FormControl>
      )}
      <details className="starter" onToggle={(e) => setPreviewOpen((e.currentTarget as HTMLDetailsElement).open)}>
        <summary>Preview exactly what the session receives</summary>
        {masked && <p className="muted small">🔒 {UNLOCK} to see what the session receives. Approving still sends the real item text.</p>}
        {!masked && typeof preview === "string" && <p className="muted small">{preview}</p>}
        {!masked && preview && typeof preview !== "string" && (
          <>
            <p className="muted small">The prompt it starts with:</p>
            <pre className="starterbox" tabIndex={0}>{preview.prompt}</pre>
            <p className="muted small">The instructions file it reads (written to this app's data folder when you approve):</p>
            <pre className="starterbox" tabIndex={0}>{preview.handoff}</pre>
          </>
        )}
      </details>

      <div className="actions">
        <Button variant="primary" leadingVisual={PlayIcon} disabled={busy || chosen === 0} onClick={() => approve(true)}>Approve {chosen} and open in {tool.info.short}</Button>
        <Button leadingVisual={CopyIcon} disabled={busy || chosen === 0} onClick={() => approve(false)}>Approve and copy prompt</Button>
      </div>
      {msg && <Flash variant={msg.ok ? "success" : "danger"} className="topflash">{masked && !msg.ok ? "That did not work." : msg.text}</Flash>}
      {unsaved && <Flash variant="warning" className="topflash">The approval stands. {masked ? "It could not be saved to the record." : unsaved}</Flash>}

      {p.queue.onHold.length > 0 && (
        <>
          <h2 className="h2"><button className="linkbtn" onClick={() => setHeld(!held)} aria-expanded={held}>{held ? "▾" : "▸"} On hold · {p.queue.onHold.length}{stale > 0 && ` (${stale} old claim${stale === 1 ? "" : "s"} you can take back)`}</button></h2>
          {held && <HoldList p={p} included={included} onTake={takeBack} masked={masked} />}
        </>
      )}
    </section>
  );
}

/** Held items. A hold's reason names a branch or another project's row, so a masked list gives only the state. */
export function HoldList({ p, included, onTake, masked }: { p: Project; included: Set<string>; onTake: (id: string, on: boolean) => void; masked: boolean }) {
  const meta = (i: Item, h: OnHold) => (masked ? null : <span className="imeta">{h.reason} · <code>{i.file}:{i.line}</code></span>);
  return (
    <ul className="holdlist">
      {p.queue.onHold.map((h, n) => {
        const i = p.items.find((x) => x.id === h.id);
        if (!i) return null;
        const text = itemView(i, masked).full;
        const row = <span className="ltext"><span className="itext">{text}</span>{meta(i, h)}</span>;
        if (h.stale) {
          return (
            <li key={h.id}>
              <Tag lane="next">○ Old claim</Tag>
              {row}
              <Checkbox aria-label={`Take back into the queue: ${masked ? `held item ${n + 1}, ` : ""}${text}`} checked={included.has(h.id)} onChange={(e) => onTake(h.id, e.target.checked)} />
            </li>
          );
        }
        return <li key={h.id}><Tag lane="blocked">■ On hold</Tag>{row}</li>;
      })}
    </ul>
  );
}

/** The lead runner's jobs for this repository. Their tokens and minutes also count in the budgets and the forecast above. */
export function RunnerJobs({ rows, price, masked }: { rows: LedgerRow[]; price: PriceTable | null; masked: boolean }) {
  const A = useAmounts();
  const totals = A.usage(ledgerTotals(rows));
  return (
    <section aria-label="Background runner jobs">
      <p className="small">
        Background runner jobs: <b>{rows.length}</b>
        {totals && <> · recorded: {totals}</>}
        {price && !A.hidden && <span className="muted"> · amounts are estimates from tokens at price table v{price.version}</span>}
      </p>
      <ul className="ledger">
        {rows.map((r, n) => {
          const m = LEDGER_META[r.status];
          return (
            <li key={n}>
              <Tag lane={m.lane}>{m.glyph} {m.label}</Tag>
              <span className="ltext">
                <span className="itext">{masked ? HIDDEN_TEXT : r.item}</span>
                <span className="imeta">{!masked && r.note}{r.pr !== null && <> · #{r.pr}</>}{A.usage(r) && <> · {A.usage(r)}</>}</span>
              </span>
            </li>
          );
        })}
      </ul>
    </section>
  );
}

function Progress({ p, useGh, onRefresh, masked }: { p: Project; useGh: boolean; onRefresh: () => void; masked: boolean }) {
  const [rec, setRec] = useState<RunRecord | null>(null);
  const [ledger, setLedger] = useState<Ledger | null>(null);
  const [runner, setRunner] = useState<Ledger | null>(null);
  const [runnerErr, setRunnerErr] = useState<string | null>(null);
  const [price, setPrice] = useState<PriceTable | null>(null);
  const [err, setErr] = useState<string | null>(null);
  const [path, setPath] = useState<string>(() => localStorage.getItem(LEDGER_KEY + p.path) ?? p.ledgers[0] ?? "");
  const [busy, setBusy] = useState(false);
  const [costTick, setCostTick] = useState(0);
  const [visibility, setVisibility] = useState<string | null>(null);
  const c = useCopy();
  const costOn = useMemo(() => projectCostOn(localStorage, p.path), [p.path, costTick]); // eslint-disable-line react-hooks/exhaustive-deps
  const costCols = ledger?.parsed ? hasCostFigures(ledger.rows) : false;
  const usageCols = ledger?.parsed ? hasCostColumns(ledger.rows) : false;

  useEffect(() => {
    if (!usageCols) { setVisibility(null); return; }
    let live = true;
    api.remoteVisibility(p.path, useGh).then((v) => live && setVisibility(v), () => live && setVisibility("unknown"));
    return () => { live = false; };
  }, [usageCols, p.path, useGh]);
  const warn = exposureWarning(costCols, usageCols ? visibility ?? "unknown" : null, usageCols);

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
    }
  }, [p.path, path, useGh]);

  useEffect(() => { load(); }, [load]);
  useEffect(() => { const f = () => load(); window.addEventListener("pe-run-approved", f); return () => window.removeEventListener("pe-run-approved", f); }, [load]);

  const changed = rec ? changedSince(p, rec) : [];
  const prUrl = (n: number) => p.prs.find((x) => x.number === n)?.url ?? (p.remote ? `${p.remote.replace(/\.git$/, "")}/pull/${n}` : null);
  const A = useAmounts();
  // tokens and minutes show without cost tracking; the dollar amount only with it
  const totals = ledger ? A.usage(visibleUsage(ledgerTotals(ledger.rows), costOn)) : "";
  // the runner's usage joins the ledger's in the budgets and forecast; it is priced only with cost tracking on
  const combined = mergeRunner(ledger?.parsed ? ledger.rows : [], runner?.rows ?? [], costOn ? price : null);
  const anyMerged = ledger?.rows.some((r) => r.status === "merged" || r.prState === "merged");

  return (
    <section aria-label="Run progress">
      <h2 className="h2">Run progress</h2>
      <div className="qtools">
        {masked ? <span className="muted small">🔒 Run log file hidden. {UNLOCK} to change it.</span> : <>
        <label className="ledgerpath">
          <span className="small">Run log file</span>
          <TextInput size="small" block value={path} placeholder="path to the run log, inside the project" spellCheck={false} list="ledger-files"
            onChange={(e) => { setPath(e.target.value); localStorage.setItem(LEDGER_KEY + p.path, e.target.value); }} />
        </label>
        <datalist id="ledger-files">{p.ledgers.map((l) => <option key={l} value={l} />)}</datalist>
        </>}
        <Button size="small" leadingVisual={SyncIcon} onClick={() => { load(); onRefresh(); }} disabled={busy}>{busy ? "Reading…" : "Refresh"}</Button>
      </div>
      {rec && (
        <p className="muted small">
          Last approved {new Date(rec.created).toLocaleString()}: {rec.items.length} items{rec.leadPrompt ? <>, lead prompt <code>{rec.leadPrompt}</code></> : null}.
          {" "}<button className="linkbtn" onClick={() => c.copy("hand", rec.handoffFile)}>{c.done === "hand" ? "Path copied ✓" : "Copy instructions file path"}</button>
        </p>
      )}
      <ChangedNote changed={changed} masked={masked} />
      {!path && !rec && <p className="muted">No run yet. Approve a queue above, and point this at the run log the session keeps.</p>}
      {err && path && <p className="muted small">Could not read the run log{!masked && `: ${err}`}</p>}
      {ledger && !ledger.parsed && (
        <p>No queue table was found in {masked ? "the run log" : <><code>{ledger.path}</code>{ledger.status ? <> (status: {ledger.status})</> : null}</>}. <button className="linkbtn" onClick={() => api.openInVscode(p.path, ledger.path).catch(() => {})}>Open it in VS Code</button>.</p>
      )}
      <SharePrivateSwitch projectPath={p.path} visibility={visibilityOf(p)} />
      {costOn ? <p className="small"><CostMarker projectPath={p.path} onChange={() => setCostTick((n) => n + 1)} /></p> : <CostSetup projectPath={p.path} onChange={() => setCostTick((n) => n + 1)} />}
      {!costOn && rec && (rec.planned || rec.actual) && <RunUsage rec={rec} />}
      {/* the reader has its own opt-in and works without cost tracking: it saves measured tokens only, with no price table and no amount */}
      {!costOn && rec && <UsageReader rec={rec} price={null} onSaved={setRec} masked={masked} />}
      {costOn && <BudgetLine projectPath={p.path} ledger={ledger} rec={rec} combined={combined} masked={masked} />}
      <TokenBudgetLine projectPath={p.path} ledger={ledger} rec={rec} combined={combined} />
      {ledger?.parsed && <ExportPanel projectPath={p.path} ledgerPath={ledger.path} full={exportKinds(costOn, loadConsent(localStorage)?.allow.exports === true).full} masked={masked} useGh={useGh} />}
      {costOn && rec && <RunCost rec={rec} ledger={ledger} onSaved={setRec} masked={masked} />}
      {warn && <Flash variant="warning" className="topflash">{warn}</Flash>}
      {runnerErr && <p className="muted small">Could not read the background runner's figures{!masked && `: ${runnerErr}`}</p>}
      {runner?.parsed && <RunnerJobs rows={priceRunnerRows(runner.rows, costOn ? price : null)} price={costOn ? price : null} masked={masked} />}
      {ledger && ledger.parsed && (
        <>
          {!costOn && hasCostFigures(ledger.rows) && <p className="muted small">This run log records cost (dollar) figures. They stay hidden while cost tracking is off. Tokens and minutes are shown.</p>}
          <p className="small">
            Run status: <Label>{ledger.status === null ? "not stated" : masked ? "hidden" : ledger.status}</Label>
            {ledger.before !== null && ledger.after !== null && <> · progress {ledger.before}% → {ledger.after}%</>}
            {totals && <> · recorded: {totals}</>}
          </p>
          <LedgerRows rows={ledger.rows} costOn={costOn} prUrl={prUrl} masked={masked} />
          <div className="actions">
            <Button size="small" leadingVisual={CopyIcon} onClick={() => c.copy("resume", resumePrompt(p.leadPrompt, ledger.path))}>{c.done === "resume" ? "Copied ✓" : "Copy resume prompt"}</Button>
          </div>
          {anyMerged && (
            <p className="muted small">
              Merged work leaves branches and worktrees behind. Clean them up in <button className="linkbtn" onClick={() => api.openUrl(WORKTREE_EXPLORER)}>worktree-explorer</button>: this app never deletes anything.
            </p>
          )}
        </>
      )}
    </section>
  );
}

/** Approved rows that have since changed. Their text is left out when masked; the count stays. */
export function ChangedNote({ changed, masked }: { changed: { text: string }[]; masked: boolean }) {
  if (changed.length === 0) return null;
  return (
    <Flash variant="warning" className="topflash">
      {changed.length} approved {changed.length === 1 ? "row has" : "rows have"} changed or finished since approval{!masked && <>: {changed.slice(0, 3).map((i) => `"${i.text.slice(0, 50)}"`).join(", ")}{changed.length > 3 ? "…" : ""}</>}.
    </Flash>
  );
}

/** The rows of the run log. Its item, note and free-text status are item text; the state and pull request are not. */
export function LedgerRows({ rows, costOn, prUrl, masked }: { rows: LedgerRow[]; costOn: boolean; prUrl: (n: number) => string | null; masked: boolean }) {
  const A = useAmounts();
  return (
    <ul className="ledger">
      {rows.map((r, n) => {
        const m = LEDGER_META[r.status];
        const behind = ledgerBehind(r.status, r.prState);
        const url = r.pr ? prUrl(r.pr) : null;
        return (
          <li key={n}>
            <Tag lane={m.lane}>{m.glyph} {m.label}</Tag>
            <span className="ltext">
              <span className="itext">{masked ? HIDDEN_TEXT : r.item}</span>
              <span className="imeta">
                {!masked && r.status === "unknown" && r.rawStatus && <>“{r.rawStatus.length > 90 ? `${r.rawStatus.slice(0, 89)}…` : r.rawStatus}” · </>}
                {r.pr !== null && (url ? <button className="linkbtn" onClick={() => api.openUrl(url)}>#{r.pr}</button> : <>#{r.pr}</>)}
                {r.prState && <> {r.prState}</>}
                {A.usage(visibleUsage(r, costOn)) && <> · {A.usage(visibleUsage(r, costOn))}</>}
                {!masked && r.note && <> · {r.note}</>}
                {behind && <b className="prtag"> · run log is out of date: {behind}</b>}
              </span>
            </span>
          </li>
        );
      })}
    </ul>
  );
}
