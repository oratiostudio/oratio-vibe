import { useState } from "react";
import { Button, Flash } from "@primer/react";
import { CodeIcon, CopyIcon, MarkGithubIcon, TerminalIcon } from "@primer/octicons-react";
import { api } from "../lib/api";
import { ago, itemsIn, projectPrompt, STATE_META, taskPrompt, verdictOf, wtName } from "../lib/format";
import type { Item, Project, Sel, State, WorktreeInfo } from "../lib/types";
import { afterLaunch, toolFor, toolInfo, useTool } from "../lib/tool";
import { Tag, useCopy } from "./ui";
import { Modal } from "./Modal";
import { itemView, neighbours, worktreeText } from "../lib/board";
import { HIDDEN_TEXT } from "../lib/org";

type Common = { p: Project; onSelect: (s: Sel) => void; masked: boolean };

const prLabel = (x: { number: number; title: string }, masked: boolean) => `#${x.number} ${masked ? HIDDEN_TEXT : x.title}`;
const itemTitle = (i: Item, masked: boolean) => itemView(i, masked).full;

/** The details of whatever is selected, in a modal. `column` is the list an item was opened from, for Previous and Next. */
export function Detail({ p, wts, sel, onSelect, onClose, masked = false, column, returnTo }: {
  p: Project; wts: WorktreeInfo[]; sel: Sel; onSelect: (s: Sel) => void; onClose: () => void; masked?: boolean; column?: string[]; returnTo?: () => HTMLElement | null;
}) {
  const near = sel.t === "item" && column ? neighbours(column, sel.id) : null;
  const key = JSON.stringify(sel);
  const common = { p, onSelect, masked };
  const tools = near && near.at >= 0 && (
    <>
      <button type="button" className="act" disabled={!near.prev} onClick={() => onSelect({ t: "item", id: near.prev! })}>← Previous</button>
      <button type="button" className="act" disabled={!near.next} onClick={() => onSelect({ t: "item", id: near.next! })}>Next →</button>
      <span className="muted small" aria-live="polite">{near.at + 1} of {column!.length}</span>
    </>
  );
  return (
    <Modal label="Details" onClose={onClose} returnTo={returnTo} contentKey={key} tools={tools}>
      <div key={key}>
        {sel.t === "item" && <ItemDetail {...common} id={sel.id} />}
        {sel.t === "pr" && <PrDetail {...common} n={sel.n} />}
        {sel.t === "branch" && <BranchDetail {...common} name={sel.name} />}
        {sel.t === "worktree" && <WorktreeDetail {...common} w={wts.find((x) => x.path === sel.path)} />}
        {sel.t === "lane" && <LaneDetail {...common} s={sel.s} />}
      </div>
    </Modal>
  );
}

const Hidden = () => <p className="muted small">🔒 Turn off “Hide private” to read this.</p>;

function useAction() {
  const [msg, setMsg] = useState<{ ok: boolean; text: string } | null>(null);
  return {
    msg,
    run: async (f: () => Promise<string | void>) => {
      try { setMsg({ ok: true, text: (await f()) || "Done" }); } catch (e) { setMsg({ ok: false, text: String((e as Error)?.message ?? e) }); }
    },
  };
}

export function Actions({ p, file, line, prompt }: { p: Project; file?: string; line?: number; prompt: string }) {
  const a = useAction();
  const c = useCopy();
  const tool = useTool(p.path);
  return (
    <div className="actions">
      <Button leadingVisual={CodeIcon} onClick={() => a.run(() => api.openInVscode(p.path, file, line))}>Open in VS Code</Button>
      <Button variant="primary" leadingVisual={TerminalIcon} onClick={() => a.run(async () => {
        const r = await api.openInClaude(p.path, prompt, toolFor(p.path));
        return afterLaunch(r, prompt, toolInfo(toolFor(p.path)).short);
      })}>Open in {tool.info.short}</Button>
      <Button leadingVisual={CopyIcon} onClick={() => c.copy("prompt", prompt)}>{c.done === "prompt" ? "Copied ✓" : "Copy prompt"}</Button>
      {a.msg && <Flash variant={a.msg.ok ? "success" : "danger"} className="actionflash">{a.msg.text}</Flash>}
    </div>
  );
}

function WorktreeDetail({ p, w, onSelect, masked }: Common & { w?: WorktreeInfo }) {
  const a = useAction();
  const tool = useTool(p.path);
  if (!w) return <p className="muted">That worktree is gone after the last read.</p>;
  const items = w.items.map((id) => p.items.find((i) => i.id === id)).filter(Boolean) as Item[];
  const prompt = items[0] ? taskPrompt(p, items[0]) : projectPrompt(p);
  return (
    <div>
      <Tag lane="now">⑂ Worktree · {w.status.toLowerCase()}</Tag>
      <h2 className="dtitle">{masked ? "Private worktree" : wtName(w.path)}</h2>
      {masked && <Hidden />}
      <dl className="facts">
        {!masked && <><dt>Folder</dt><dd><code>{w.path}</code></dd>
        <dt>Branch</dt><dd>{w.branch ? <code>{w.branch}</code> : "detached"}{w.isMain && " (main checkout)"}</dd></>}
        <dt>Owner</dt><dd>{w.owner}</dd>
        <dt>State</dt><dd>{w.missing ? "folder missing" : `${w.dirty} uncommitted, ahead ${w.ahead}, behind ${w.behind}, last commit ${ago(w.lastCommitTs)}`}</dd>
        <dt>Programs</dt><dd>{w.live === null ? "not checked (open the Worktrees tab)" : w.live.length ? w.live.join(", ") : "none running"}</dd>
        {w.ignoredFiles.length > 0 && <><dt>Ignored files</dt><dd>{w.ignoredFiles.length} that removing it would delete</dd></>}
      </dl>
      {w.evidence && (
        <>
          <h3 className="h3">Evidence: {verdictOf(w.evidence.verdict).text}</h3>
          {!masked && <ul className="reasons">{w.evidence.reasons.map((r) => <li key={r}>{r}</li>)}</ul>}
          <p className="muted small">Evidence is advice from worktree-core. It never changes what cleanup offers.</p>
        </>
      )}
      {!masked && w.reasons.length > 0 && <><h3 className="h3">Why {w.status.toLowerCase()}</h3><ul className="reasons">{w.reasons.map((r) => <li key={r}>{r}</li>)}</ul></>}
      {w.pr && <div className="linkrow"><button className="linkbtn" onClick={() => onSelect({ t: "pr", n: w.pr! })}>⑂ #{w.pr} ({w.prState})</button></div>}
      {items.length > 0 && <h3 className="h3">Items it belongs to</h3>}
      {items.map((i) => <div key={i.id} className="linkrow"><button className="linkbtn" onClick={() => onSelect({ t: "item", id: i.id })}>{itemTitle(i, masked)}</button></div>)}
      {!masked && w.ledgerRow && <p className="muted small">Run log entry: {w.ledgerRow}</p>}
      {!w.pr && !w.isMain && items.length === 0 && <p className="muted small">Not linked: no pull request or item points here.</p>}
      {!w.missing && (
        <div className="actions">
          <Button leadingVisual={CodeIcon} onClick={() => a.run(() => api.openWorktreeInVscode(p.path, w.path))}>Open in VS Code</Button>
          <Button variant="primary" leadingVisual={TerminalIcon} onClick={() => a.run(async () => {
            const r = await api.openWorktreeInClaude(p.path, w.path, prompt, toolFor(p.path));
            return afterLaunch(r, prompt, toolInfo(toolFor(p.path)).short);
          })}>Open in {tool.info.short}</Button>
          {a.msg && <Flash variant={a.msg.ok ? "success" : "danger"} className="actionflash">{a.msg.text}</Flash>}
        </div>
      )}
      <p className="muted small">{worktreeText(w, masked)}</p>
    </div>
  );
}

function ItemDetail({ p, id, onSelect, masked }: Common & { id: string }) {
  const it: Item | undefined = p.items.find((i) => i.id === id) ?? p.codeTodos.find((i) => i.id === id);
  if (!it) return <p className="muted">That item is gone after the last scan.</p>;
  const m = it.kind === "codeTodo" ? { label: it.tag ?? "TODO", lane: "next", glyph: "○" } : STATE_META[it.state];
  const prs = it.refs.map((r) => p.prs.find((x) => x.number === r)).filter(Boolean) as Project["prs"];
  const cited = it.refs.filter((r) => !p.prs.some((x) => x.number === r));
  const v = itemView(it, masked);
  return (
    <div>
      <div className="dtags"><Tag lane={m.lane as "now"}>{m.glyph} {m.label}</Tag>{v.tag && <span className="idtag">{v.tag}</span>}</div>
      <h2 className="dtitle">{v.rest}</h2>
      {masked && <Hidden />}
      <dl className="facts">
        {!masked && it.section && <><dt>Under</dt><dd>{it.section}</dd></>}
        {!masked && <><dt>{it.kind === "issue" ? "Source" : "File"}</dt><dd><code>{it.kind === "issue" ? it.file : `${it.file}:${it.line}`}</code></dd></>}
        {it.kind !== "codeTodo" && <><dt>Found as</dt><dd>{{ checkbox: "a checkbox", table: "a status table row", bullet: "a backlog bullet", codeTodo: "", issue: "a GitHub issue (read-only, not in run queues)", spec: "the Status line of a spec file" }[it.kind]}</dd></>}
      </dl>
      {prs.length > 0 && <h3 className="h3">Open pull requests it mentions</h3>}
      {prs.map((x) => (
        <div key={x.number} className="linkrow">
          <button className="linkbtn" onClick={() => onSelect({ t: "pr", n: x.number })}>{prLabel(x, masked)}</button>
        </div>
      ))}
      {cited.length > 0 && <p className="muted small">Also cites {cited.map((n) => `#${n}`).join(", ")} (not open, so merged, closed or elsewhere).</p>}
      <Actions p={p} file={it.kind === "issue" ? undefined : it.file} line={it.kind === "issue" ? undefined : it.line} prompt={taskPrompt(p, it)} />
    </div>
  );
}

function PrDetail({ p, n, onSelect, masked }: Common & { n: number }) {
  const pr = p.prs.find((x) => x.number === n);
  const a = useAction();
  if (!pr) return <p className="muted">That pull request is no longer open.</p>;
  const items = p.items.filter((i) => i.refs.includes(n));
  return (
    <div>
      <Tag lane="now">⑂ PR #{pr.number}{pr.isDraft ? " · draft" : ""}</Tag>
      <h2 className="dtitle">{masked ? HIDDEN_TEXT : pr.title}</h2>
      {masked && <Hidden />}
      <dl className="facts">
        {!masked && <><dt>Branch</dt><dd><code>{pr.branch}</code></dd></>}
        <dt>Author</dt><dd>{pr.author || "—"}</dd>
        <dt>Updated</dt><dd>{pr.updatedAt ? ago(Date.parse(pr.updatedAt) / 1000) : "—"}</dd>
      </dl>
      {items.length > 0 && <h3 className="h3">Roadmap items that cite it</h3>}
      {items.slice(0, 8).map((i) => <div key={i.id} className="linkrow"><button className="linkbtn" onClick={() => onSelect({ t: "item", id: i.id })}>{itemTitle(i, masked)}</button></div>)}
      <div className="actions">
        <Button variant="primary" leadingVisual={MarkGithubIcon} onClick={() => a.run(async () => { await api.openUrl(pr.url); return "Opened in browser"; })}>Open on GitHub</Button>
        {a.msg && <Flash variant={a.msg.ok ? "success" : "danger"} className="actionflash">{a.msg.text}</Flash>}
      </div>
    </div>
  );
}

function BranchDetail({ p, name, onSelect, masked }: Common & { name: string }) {
  const b = p.branches.find((x) => x.name === name);
  if (!b) return <p className="muted">That branch is gone after the last scan.</p>;
  return (
    <div>
      <Tag lane="next">⑂ {b.status}</Tag>
      <h2 className="dtitle">{masked ? "Private branch" : b.name}</h2>
      {masked && <Hidden />}
      <dl className="facts">
        <dt>Ahead / behind</dt><dd>↑{b.ahead} ↓{b.behind} vs {p.defaultBranch}</dd>
        <dt>Last commit</dt><dd>{!masked && b.lastSubject} <span className="muted">({ago(b.lastCommitTs)})</span></dd>
        {!masked && b.worktree && <><dt>Worktree</dt><dd><code>{b.worktree}</code></dd></>}
        {b.pr !== null && <><dt>Pull request</dt><dd><button className="linkbtn" onClick={() => onSelect({ t: "pr", n: b.pr as number })}>#{b.pr}</button></dd></>}
      </dl>
      <Actions p={p} prompt={`In ${p.name}, review branch ${b.name} (${b.ahead} commits ahead of ${p.defaultBranch}). Tell me what it does, whether it is safe to merge, and what is left. Do not change anything yet.`} />
    </div>
  );
}

function LaneDetail({ p, s, onSelect, masked }: Common & { s: State | "git" }) {
  if (s === "git") {
    return (
      <div>
        <h2 className="dtitle">Branches & pull requests</h2>
        {p.prs.map((x) => <div key={x.number} className="linkrow"><button className="linkbtn" onClick={() => onSelect({ t: "pr", n: x.number })}>⑂ {prLabel(x, masked)}</button></div>)}
        {p.branches.filter((b) => !b.isDefault && b.status !== "merged").map((b) => <div key={b.name} className="linkrow"><button className="linkbtn" onClick={() => onSelect({ t: "branch", name: b.name })}>{masked ? "Private branch" : b.name} <span className="muted">↑{b.ahead} · {b.status}</span></button></div>)}
        <Actions p={p} prompt={projectPrompt(p)} />
      </div>
    );
  }
  const items = itemsIn(p, s);
  const m = STATE_META[s];
  return (
    <div>
      <Tag lane={m.lane as "now"}>{m.glyph} {m.label} · {items.length}</Tag>
      <ul className="plain">
        {items.slice(0, 60).map((i) => <li key={i.id}><button className="linkbtn" onClick={() => onSelect({ t: "item", id: i.id })}>{itemTitle(i, masked)}</button></li>)}
      </ul>
      {items.length > 60 && <p className="muted small">+{items.length - 60} more in the Board tab.</p>}
    </div>
  );
}
