import { useEffect, useState } from "react";
import { Button } from "@primer/react";
import { api } from "../lib/api";
import { useAmounts } from "../lib/amounts";
import { errorText, UNLOCK } from "../lib/board";
import { usageLogsOn, USAGE_TOOL } from "../lib/cost";
import { pieceView, signLine, type Graph, type Piece } from "../lib/graph";
import { ONLY_WHILE_RUN, placeText, runnerFacts, sessionFacts, stepOf, tiedBy, workersOf, type Fact, type Reports, type SessionModels, type StepId } from "../lib/step";
import type { Project, Sel } from "../lib/types";
import { Modal } from "./Modal";
import { Waiting } from "./Waiting";

export type Panel = { t: "step"; id: StepId } | { t: "piece"; key: string };

const OPEN: Record<Sel["t"], string> = { item: "Open the item", pr: "Open the pull request", branch: "Open the branch", worktree: "Open the worktree" };

/** The panel of a step or of a piece of work. It follows the graph while it is open. */
export function StepPanel({ panel, onClose, returnTo, ...rest }: {
  panel: Panel; onClose: () => void; returnTo: () => HTMLElement | null;
} & Omit<Parameters<typeof PanelBody>[0], "panel" | "live" | "models">) {
  const x = panel.t === "piece" ? rest.graph.pieces.find((y) => y.key === panel.key) : undefined;
  const jobs = (x?.signs ?? []).flatMap((s) => (s.from === "job" ? [`${s.id} ${s.state}`] : [])).join();
  const [live, setLive] = useState<Reports>(undefined);
  // asked once for what is open, and again when its job goes on
  useEffect(() => {
    if (!jobs) return;
    let current = true;
    api.runnerLive().then((r) => { if (current) setLive(r); }, () => { if (current) setLive(null); });
    return () => { current = false; };
  }, [jobs]);
  const pids = (x?.signs ?? []).flatMap((s) => (s.from === "session" ? [s.pid] : [])).join();
  const [models, setModels] = useState<SessionModels>({});
  const path = rest.p.path;
  useEffect(() => {
    if (!usageLogsOn(localStorage, path)) { setModels("off"); return; }
    setModels({});
    let current = true;
    for (const pid of pids ? pids.split(",").map(Number) : []) {
      const got = (m: string | null) => { if (current) setModels((had) => (had === "off" ? had : { ...had, [pid]: m })); };
      api.sessionModel(path, USAGE_TOOL, pid).then(got, () => got(null));
    }
    return () => { current = false; };
  }, [pids, path]);
  return (
    <Modal label={panel.t === "step" ? `The step ${stepOf(panel.id).label}` : "A piece of work"} contentKey={JSON.stringify(panel)} onClose={onClose} returnTo={returnTo}>
      <PanelBody panel={panel} live={live} models={models} {...rest} />
    </Modal>
  );
}

export function PanelBody({ panel, p, graph, live, models, masked, onOpen }: {
  panel: Panel; /** The scan the graph was made from. */ p: Project; graph: Graph; live: Reports; models?: SessionModels; masked: boolean; onOpen: (s: Sel) => void;
}) {
  if (panel.t === "step") return <StepBody id={panel.id} p={p} count={graph.pieces.filter((x) => x.place === panel.id).length} masked={masked} />;
  const x = graph.pieces.find((y) => y.key === panel.key);
  return x ? <PieceBody x={x} p={p} live={live} models={models} masked={masked} onOpen={onOpen} /> : <p className="muted">This work is not on the graph any more, or stands on it under another name.</p>;
}

function StepBody({ id, p, count, masked }: { id: StepId; p: Project; count: number; masked: boolean }) {
  const { hidden } = useAmounts();
  const s = stepOf(id);
  return (
    <div>
      <h2 className="dtitle">{s.label}</h2>
      <p>{s.what}. {count === 0 ? "Nothing stands here now." : `${count} here now.`}</p>
      <h3 className="h3">When the lead runner does it</h3>
      <Facts f={runnerFacts(id, hidden)} />
      {id !== "approve" && <p className="muted small">{ONLY_WHILE_RUN}</p>}
      <h3 className="h3">In a session you started</h3>
      <Facts f={sessionFacts(id, !!p.leadPrompt)} />
      {id !== "approve" && <PromptLink p={p} masked={masked} />}
    </div>
  );
}

function PieceBody({ x, p, live, models, masked, onOpen }: { x: Piece; p: Project; live: Reports; models?: SessionModels; masked: boolean; onOpen: (s: Sel) => void }) {
  const { hidden } = useAmounts();
  const v = pieceView(p, x, masked);
  const workers = workersOf(x, p, live, masked, hidden, models);
  const session = x.signs.some((s) => s.from === "session");
  return (
    <div>
      <h2 className="dtitle">{v.tag && <span className="idtag">{v.tag}</span>} {v.title}</h2>
      {masked && <p className="muted small">🔒 {UNLOCK} to read this.</p>}
      <p>{placeText(x.place)}</p>
      <h3 className="h3">How that is known</h3>
      <ul className="reasons">
        {x.signs.map((s, i) => { const l = signLine(s, x.place, masked); return <li key={i}>{l.what}: {l.word}</li>; })}
      </ul>
      {x.itemId !== null && <Waiting p={p} id={x.itemId} masked={masked} onSelect={onOpen} />}
      {tiedBy(x).map((t) => <p key={t} className="muted small">{t}</p>)}
      {workers.map((w) => <div key={w.key}><h3 className="h3">{w.title}</h3><Facts f={w.facts} tokens={w.tokens} /></div>)}
      {workers.length === 0 && <><h3 className="h3">Who works on it</h3><Facts f={{ loop: "Not known: no session and no runner job is tied to it.", tool: "Not known.", model: "Not known." }} /></>}
      {session && <PromptLink p={p} masked={masked} />}
      {v.sel && <div className="actions"><Button onClick={() => onOpen(v.sel!)}>{OPEN[v.sel.t]}</Button></div>}
    </div>
  );
}

function Facts({ f, tokens }: { f: Fact; tokens?: string | null }) {
  return (
    <dl className="facts">
      <dt>Loop</dt><dd>{f.loop}</dd>
      <dt>Tool</dt><dd>{f.tool}</dd>
      <dt>Model</dt><dd>{f.model}</dd>
      {tokens && <><dt>Tokens</dt><dd>{tokens}</dd></>}
    </dl>
  );
}

function PromptLink({ p, masked }: { p: Project; masked: boolean }) {
  const [msg, setMsg] = useState<string | null>(null);
  if (!p.leadPrompt) return null;
  const path = p.leadPrompt;
  return (
    <p className="small">
      <button type="button" className="linkbtn" onClick={() => api.openInVscode(p.path, path).then(() => setMsg(null), (e) => setMsg(errorText(String(e?.message ?? e), masked)))}>Open the dev-lead prompt in VS Code</button>
      <span role="status">{msg && ` ⚠ ${msg}`}</span>
    </p>
  );
}
