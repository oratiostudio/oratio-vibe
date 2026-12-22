import { useState } from "react";
import { Button, Flash, IconButton } from "@primer/react";
import { CodeIcon, CopyIcon, MarkGithubIcon, TerminalIcon, XIcon } from "@primer/octicons-react";
import { api } from "../lib/api";
import { ago, itemsIn, projectPrompt, STATE_META, taskPrompt, verdictOf, worktreeLine, wtName } from "../lib/format";
import type { Item, Project, Sel, State, WorktreeInfo } from "../lib/types";
import { afterLaunch, toolFor, toolInfo, useTool } from "../lib/tool";
import { Tag, useCopy } from "./ui";

export function Detail({ p, wts, sel, onSelect, onClose }: { p: Project; wts: WorktreeInfo[]; sel: Sel; onSelect: (s: Sel) => void; onClose: () => void }) {
  return (
    <aside className="detail" aria-label="Details">
      <IconButton className="close" icon={XIcon} variant="invisible" size="small" onClick={onClose} aria-label="Close details" />
      {sel.t === "item" && <ItemDetail p={p} id={sel.id} onSelect={onSelect} />}
      {sel.t === "pr" && <PrDetail p={p} n={sel.n} onSelect={onSelect} />}
      {sel.t === "branch" && <BranchDetail p={p} name={sel.name} onSelect={onSelect} />}
      {sel.t === "worktree" && <WorktreeDetail p={p} w={wts.find((x) => x.path === sel.path)} onSelect={onSelect} />}
      {sel.t === "lane" && <LaneDetail p={p} s={sel.s} onSelect={onSelect} />}
    </aside>
  );
}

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

function WorktreeDetail({ p, w, onSelect }: { p: Project; w?: WorktreeInfo; onSelect: (s: Sel) => void }) {
  const a = useAction();
  const tool = useTool(p.path);
  if (!w) return <p className="muted">That worktree is gone after the last read.</p>;
  const items = w.items.map((id) => p.items.find((i) => i.id === id)).filter(Boolean) as Item[];
  const prompt = items[0] ? taskPrompt(p, items[0]) : projectPrompt(p);
  return (
    <div>
      <Tag lane="now">⑂ Worktree · {w.status.toLowerCase()}</Tag>
      <h2 className="dtitle">{wtName(w.path)}</h2>
      <dl className="facts">
        <dt>Folder</dt><dd><code>{w.path}</code></dd>
        <dt>Branch</dt><dd>{w.branch ? <code>{w.branch}</code> : "detached"}{w.isMain && " (main checkout)"}</dd>
        <dt>Owner</dt><dd>{w.owner}</dd>
        <dt>State</dt><dd>{w.missing ? "folder missing" : `${w.dirty} uncommitted, ahead ${w.ahead}, behind ${w.behind}, last commit ${ago(w.lastCommitTs)}`}</dd>
        <dt>Programs</dt><dd>{w.live === null ? "not checked (open the Worktrees tab)" : w.live.length ? w.live.join(", ") : "none running"}</dd>
        {w.ignoredFiles.length > 0 && <><dt>Ignored files</dt><dd>{w.ignoredFiles.length} that removing it would delete</dd></>}
      </dl>
      {w.evidence && (
        <>
          <h3 className="h3">Evidence: {verdictOf(w.evidence.verdict).text}</h3>
          <ul className="reasons">{w.evidence.reasons.map((r) => <li key={r}>{r}</li>)}</ul>
          <p className="muted small">Evidence is advice from worktree-core. It never changes what cleanup offers.</p>
        </>
      )}
      {w.reasons.length > 0 && <><h3 className="h3">Why {w.status.toLowerCase()}</h3><ul className="reasons">{w.reasons.map((r) => <li key={r}>{r}</li>)}</ul></>}
      {w.pr && <div className="linkrow"><button className="linkbtn" onClick={() => onSelect({ t: "pr", n: w.pr! })}>⑂ #{w.pr} ({w.prState})</button></div>}
      {items.length > 0 && <h3 className="h3">Items it belongs to</h3>}
      {items.map((i) => <div key={i.id} className="linkrow"><button className="linkbtn" onClick={() => onSelect({ t: "item", id: i.id })}>{i.text}</button></div>)}
      {w.ledgerRow && <p className="muted small">Run log entry: {w.ledgerRow}</p>}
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
      <p className="muted small">{worktreeLine(w)}</p>
    </div>
  );
}

function ItemDetail({ p, id, onSelect }: { p: Project; id: string; onSelect: (s: Sel) => void }) {
  const it: Item | undefined = p.items.find((i) => i.id === id) ?? p.codeTodos.find((i) => i.id === id);
  if (!it) return <p className="muted">That item is gone after the last scan.</p>;
  const m = it.kind === "codeTodo" ? { label: it.tag ?? "TODO", lane: "next", glyph: "○" } : STATE_META[it.state];
  const prs = it.refs.map((r) => p.prs.find((x) => x.number === r)).filter(Boolean) as Project["prs"];
  const cited = it.refs.filter((r) => !p.prs.some((x) => x.number === r));
  return (
    <div>
      <Tag lane={m.lane as "now"}>{m.glyph} {m.label}</Tag>
      <h2 className="dtitle">{it.text}</h2>
      <dl className="facts">
        {it.section && <><dt>Under</dt><dd>{it.section}</dd></>}
        <dt>{it.kind === "issue" ? "Source" : "File"}</dt><dd><code>{it.kind === "issue" ? it.file : `${it.file}:${it.line}`}</code></dd>
        {it.kind !== "codeTodo" && <><dt>Found as</dt><dd>{{ checkbox: "a checkbox", table: "a status table row", bullet: "a backlog bullet", codeTodo: "", issue: "a GitHub issue (read-only, not in run queues)", spec: "the Status line of a spec file" }[it.kind]}</dd></>}
      </dl>
      {prs.length > 0 && <h3 className="h3">Open pull requests it mentions</h3>}
      {prs.map((x) => (
        <div key={x.number} className="linkrow">
          <button className="linkbtn" onClick={() => onSelect({ t: "pr", n: x.number })}>#{x.number} {x.title}</button>
        </div>
      ))}
      {cited.length > 0 && <p className="muted small">Also cites {cited.map((n) => `#${n}`).join(", ")} (not open, so merged, closed or elsewhere).</p>}
      <Actions p={p} file={it.kind === "issue" ? undefined : it.file} line={it.kind === "issue" ? undefined : it.line} prompt={taskPrompt(p, it)} />
    </div>
  );
}

function PrDetail({ p, n, onSelect }: { p: Project; n: number; onSelect: (s: Sel) => void }) {
  const pr = p.prs.find((x) => x.number === n);
  const a = useAction();
  if (!pr) return <p className="muted">That pull request is no longer open.</p>;
  const items = p.items.filter((i) => i.refs.includes(n));
  return (
    <div>
      <Tag lane="now">⑂ PR #{pr.number}{pr.isDraft ? " · draft" : ""}</Tag>
      <h2 className="dtitle">{pr.title}</h2>
      <dl className="facts">
        <dt>Branch</dt><dd><code>{pr.branch}</code></dd>
        <dt>Author</dt><dd>{pr.author || "—"}</dd>
        <dt>Updated</dt><dd>{pr.updatedAt ? ago(Date.parse(pr.updatedAt) / 1000) : "—"}</dd>
      </dl>
      {items.length > 0 && <h3 className="h3">Roadmap items that cite it</h3>}
      {items.slice(0, 8).map((i) => <div key={i.id} className="linkrow"><button className="linkbtn" onClick={() => onSelect({ t: "item", id: i.id })}>{i.text}</button></div>)}
      <div className="actions">
        <Button variant="primary" leadingVisual={MarkGithubIcon} onClick={() => a.run(async () => { await api.openUrl(pr.url); return "Opened in browser"; })}>Open on GitHub</Button>
        {a.msg && <Flash variant={a.msg.ok ? "success" : "danger"} className="actionflash">{a.msg.text}</Flash>}
      </div>
    </div>
  );
}

function BranchDetail({ p, name, onSelect }: { p: Project; name: string; onSelect: (s: Sel) => void }) {
  const b = p.branches.find((x) => x.name === name);
  if (!b) return <p className="muted">That branch is gone after the last scan.</p>;
  return (
    <div>
      <Tag lane="next">⑂ {b.status}</Tag>
      <h2 className="dtitle">{b.name}</h2>
      <dl className="facts">
        <dt>Ahead / behind</dt><dd>↑{b.ahead} ↓{b.behind} vs {p.defaultBranch}</dd>
        <dt>Last commit</dt><dd>{b.lastSubject} <span className="muted">({ago(b.lastCommitTs)})</span></dd>
        {b.worktree && <><dt>Worktree</dt><dd><code>{b.worktree}</code></dd></>}
        {b.pr !== null && <><dt>Pull request</dt><dd><button className="linkbtn" onClick={() => onSelect({ t: "pr", n: b.pr as number })}>#{b.pr}</button></dd></>}
      </dl>
      <Actions p={p} prompt={`In ${p.name}, review branch ${b.name} (${b.ahead} commits ahead of ${p.defaultBranch}). Tell me what it does, whether it is safe to merge, and what is left. Do not change anything yet.`} />
    </div>
  );
}

function LaneDetail({ p, s, onSelect }: { p: Project; s: State | "git"; onSelect: (s: Sel) => void }) {
  if (s === "git") {
    return (
      <div>
        <h2 className="dtitle">Branches & pull requests</h2>
        {p.prs.map((x) => <div key={x.number} className="linkrow"><button className="linkbtn" onClick={() => onSelect({ t: "pr", n: x.number })}>⑂ #{x.number} {x.title}</button></div>)}
        {p.branches.filter((b) => !b.isDefault && b.status !== "merged").map((b) => <div key={b.name} className="linkrow"><button className="linkbtn" onClick={() => onSelect({ t: "branch", name: b.name })}>{b.name} <span className="muted">↑{b.ahead} · {b.status}</span></button></div>)}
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
        {items.slice(0, 60).map((i) => <li key={i.id}><button className="linkbtn" onClick={() => onSelect({ t: "item", id: i.id })}>{i.text}</button></li>)}
      </ul>
      {items.length > 60 && <p className="muted small">+{items.length - 60} more in the Board tab.</p>}
    </div>
  );
}
