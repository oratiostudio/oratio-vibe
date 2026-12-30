import { useState, type ReactNode } from "react";
import { Button, Flash } from "@primer/react";
import { CheckIcon, ChevronLeftIcon, ChevronRightIcon, CodeIcon, CopyIcon, MarkGithubIcon, TerminalIcon } from "@primer/octicons-react";
import { api, isDesktop } from "../lib/api";
import { recordId } from "../lib/launches";
import { ago, projectPrompt, STATE_META, taskPrompt, titleOf, verdictOf, wtName } from "../lib/format";
import type { Item, Project, Sel, WorktreeInfo } from "../lib/types";
import { afterLaunch, copyOrOffer, toolFor, toolInfo, useTool, type ToCopy } from "../lib/tool";
import { CopyLater, Tag, useCopy } from "./ui";
import { Modal } from "./Modal";
import { Checks } from "./Checks";
import { PromptPreview } from "./PromptPreview";
import { ItemPriority } from "./PrioritiesView";
import { GuidanceNotes } from "./GuidanceNotes";
import { Waiting } from "./Waiting";
import { ItemEdit, type Editing } from "./EditItems";
import { canEdit, earlyText } from "../lib/editItems";
import { pullChecks, type GithubLook } from "../lib/checks";
import { actionText, itemView, neighbours, PRIVATE_BRANCH, PRIVATE_WORKTREE, UNLOCK, worktreeText } from "../lib/board";
import { HIDDEN_TEXT } from "../lib/org";
import { headline, inline, mentions, paragraphs, wasCut, withoutId, type Inline } from "../lib/prose";

type Common = { p: Project; useGh: boolean; onSelect: (s: Sel) => void; masked: boolean };

const prLabel = (x: { number: number; title: string }, masked: boolean) => `#${x.number} ${masked ? HIDDEN_TEXT : x.title}`;
const itemTitle = (i: Item, masked: boolean) => itemView(i, masked).full;

/** The details of whatever is selected, in a modal. `column` is the list an item was opened from, for Previous and Next. */
export function Detail({ p, useGh, wts, look, sel, opened, onSelect, onClose, masked = false, column, returnTo, edit }: {
  p: Project; useGh: boolean; wts: WorktreeInfo[]; look?: GithubLook | null; sel: Sel; /** Another number when the owner opens something. */ opened?: number; onSelect: (s: Sel) => void; onClose: () => void; masked?: boolean; column?: string[]; returnTo?: () => HTMLElement | null; /** Set while the owner may change items of this project here. */ edit?: Editing;
}) {
  const near = sel.t === "item" && column ? neighbours(column, sel.id) : null;
  const key = opened === undefined ? JSON.stringify(sel) : String(opened);
  const common = { p, useGh, onSelect, masked };
  const it = sel.t === "item" ? p.items.find((i) => i.id === sel.id) ?? p.codeTodos.find((i) => i.id === sel.id) : undefined;
  const stepping = near && near.at >= 0 ? near : null;
  const step = (by: -1 | 1) => { const id = by < 0 ? stepping?.prev : stepping?.next; if (id) onSelect({ t: "item", id }); };
  const nav = stepping && (
    <div className="dnav">
      <button type="button" className="iconbtn" aria-label="Previous item" title="Previous (Left arrow)" disabled={!stepping.prev} onClick={() => step(-1)}><ChevronLeftIcon aria-hidden /></button>
      <span className="muted dcount" aria-live="polite">{stepping.at + 1} of {column!.length}</span>
      <button type="button" className="iconbtn" aria-label="Next item" title="Next (Right arrow)" disabled={!stepping.next} onClick={() => step(1)}><ChevronRightIcon aria-hidden /></button>
    </div>
  );
  return (
    <Modal
      label="Details" onClose={onClose} returnTo={returnTo} contentKey={key} nav={nav} onStep={stepping ? step : undefined}
      lead={it && <ItemLead it={it} masked={masked} />}
      footer={it && <Actions key={key} masked={masked} p={p} useGh={useGh} file={it.kind === "issue" ? undefined : it.file} line={it.kind === "issue" ? undefined : it.line} prompt={taskPrompt(p, it)} item={it} />}
    >
      <div key={key}>
        {sel.t === "item" && (it ? <ItemDetail {...common} it={it} edit={edit} opened={key} /> : <p className="muted">That item is gone after the last scan.</p>)}
        {sel.t === "pr" && <PrDetail {...common} look={look} n={sel.n} />}
        {sel.t === "branch" && <BranchDetail {...common} name={sel.name} />}
        {sel.t === "worktree" && <WorktreeDetail {...common} w={wts.find((x) => x.path === sel.path)} />}
      </div>
    </Modal>
  );
}

const Hidden = () => <p className="muted small">🔒 {UNLOCK} to read this.</p>;

function useAction() {
  const [msg, setMsg] = useState<{ ok: boolean; text: string } | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  const [toCopy, setToCopy] = useState<ToCopy | null>(null);
  return {
    msg, busy, toCopy, setToCopy,
    /** `name`: for what can take a while. Until it is done, the buttons that look at `busy` wait. */
    run: async (f: () => Promise<string | void>, name?: string) => {
      if (name) { setBusy(name); setMsg(null); setToCopy(null); }
      try { setMsg({ ok: true, text: (await f()) || "Done" }); } catch (e) { setMsg({ ok: false, text: String((e as Error)?.message ?? e) }); } finally { if (name) setBusy(null); }
    },
  };
}

export function Actions({ p, useGh, file, line, prompt, item, masked }: { p: Project; useGh: boolean; file?: string; line?: number; prompt: string; /** The row the prompt is about. */ item?: Item; masked: boolean }) {
  const a = useAction();
  const c = useCopy();
  const tool = useTool(p.path);
  return (
    <div className="actions">
      <Button leadingVisual={CodeIcon} onClick={() => a.run(() => api.openInVscode(p.path, file, line))}>Open in VS Code</Button>
      <Button variant="primary" leadingVisual={TerminalIcon} disabled={a.busy !== null} onClick={() => a.run(async () => {
        const r = await api.openInClaude(p.path, prompt, toolFor(p.path), useGh, item && recordId(item), item?.doneWhen);
        return afterLaunch(r, toolInfo(toolFor(p.path)).short, a.setToCopy);
      }, "start")}>{a.busy === "start" ? "Starting…" : `Open in ${tool.info.short}`}</Button>
      <Button leadingVisual={CopyIcon} disabled={a.busy !== null} onClick={() => a.run(async () => {
        // the text a start would send, with the project brief; a browser, or a project that is not checked out, has only the task
        let brief = true;
        // then nothing says whether the check may leave, only where it is
        const bare = item?.doneWhen ? `${prompt} The item has an acceptance check: read it in the tracker, at the file and line above.` : prompt;
        const text = isDesktop && !p.remoteOnly ? api.previewPrompt(p.path, prompt, useGh, item?.doneWhen).then((r) => r.copied, () => { brief = false; return bare; }) : bare;
        const copied = await copyOrOffer("prompt", text, a.setToCopy, (t) => c.copy("prompt", t));
        return `The prompt is ${copied ? "copied" : "not copied yet"}${brief ? "" : ", without your open notes and the project brief, which could not be read"}.`;
      }, "copy")}>{a.busy === "copy" ? "Copying…" : c.done === "prompt" ? "Copied ✓" : "Copy prompt"}</Button>
      <CopyLater u={a.toCopy} masked={masked} />
      {a.msg && <Flash variant={a.msg.ok ? "success" : "danger"} className="actionflash">{actionText(a.msg, masked)}</Flash>}
      {!p.remoteOnly && <PromptPreview path={p.path} task={prompt} check={item?.doneWhen} useGh={useGh} masked={masked} />}
    </div>
  );
}

function WorktreeDetail({ p, useGh, w, onSelect, masked }: Common & { w?: WorktreeInfo }) {
  const a = useAction();
  const tool = useTool(p.path);
  if (!w) return <p className="muted">That worktree is gone after the last read.</p>;
  const items = w.items.map((id) => p.items.find((i) => i.id === id)).filter(Boolean) as Item[];
  const prompt = items[0] ? taskPrompt(p, items[0]) : projectPrompt(p);
  return (
    <div>
      <Tag lane="now">⑂ Worktree · {w.status.toLowerCase()}</Tag>
      <h2 className="dtitle">{masked ? PRIVATE_WORKTREE : wtName(w.path)}</h2>
      {masked && <Hidden />}
      <dl className="facts">
        {!masked && <><dt>Folder</dt><dd><code>{w.path}</code></dd>
        <dt>Branch</dt><dd>{w.branch ? <code>{w.branch}</code> : "detached"}{w.isMain && " (main checkout)"}</dd></>}
        <dt>Owner</dt><dd>{w.owner}</dd>
        <dt>State</dt><dd>{w.missing ? "folder missing" : `${w.dirty} uncommitted, ahead ${w.ahead}, behind ${w.behind}, last commit ${ago(w.lastCommitTs)}`}</dd>
        <dt>Programs</dt><dd>{w.live === null ? "not checked (open Advanced, then Worktrees)" : w.live.length ? w.live.join(", ") : "none running"}</dd>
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
          <Button variant="primary" leadingVisual={TerminalIcon} disabled={a.busy !== null} onClick={() => a.run(async () => {
            const r = await api.openWorktreeInClaude(p.path, w.path, prompt, toolFor(p.path), useGh, items[0] && recordId(items[0]), items[0]?.doneWhen);
            return afterLaunch(r, toolInfo(toolFor(p.path)).short, a.setToCopy);
          }, "start")}>{a.busy === "start" ? "Starting…" : `Open in ${tool.info.short}`}</Button>
          <CopyLater u={a.toCopy} masked={masked} />
          {a.msg && <Flash variant={a.msg.ok ? "success" : "danger"} className="actionflash">{actionText(a.msg, masked)}</Flash>}
          <PromptPreview path={p.path} task={prompt} check={items[0]?.doneWhen} useGh={useGh} masked={masked} />
        </div>
      )}
      <p className="muted small">{worktreeText(w, masked)}</p>
    </div>
  );
}

function ItemLead({ it, masked }: { it: Item; masked: boolean }) {
  const m = it.kind === "codeTodo" ? { label: it.tag ?? "TODO", lane: "next", glyph: "○" } : STATE_META[it.state];
  const { tag } = itemView(it, masked);
  return <div className="dtags"><Tag lane={m.lane as "now"}>{m.glyph} {m.label}</Tag>{tag && <span className="idtag">{tag}</span>}</div>;
}

/** Code and bold as elements. The text itself is never read as HTML. */
const rich = (parts: Inline[]): ReactNode =>
  parts.map((x, n) => (x.t === "bold" ? <strong key={n}>{rich(x.v)}</strong> : x.t === "code" ? <code key={n}>{x.v}</code> : x.v));

const FOUND_AS: Record<Item["kind"], string> = {
  checkbox: "A checkbox", table: "A status table row", bullet: "A backlog bullet", codeTodo: "A comment in the code",
  issue: "A GitHub issue (read-only, not in run queues)", spec: "The Status line of a spec file",
};

function ItemDetail({ p, useGh, it, onSelect, masked, edit, opened }: Common & { it: Item; edit?: Editing; /** Another one when the owner opens something. */ opened: string }) {
  const c = useCopy();
  const check = masked ? undefined : it.doneWhen;
  const v = itemView(it, masked);
  // A masked item is drawn from its masked view alone: never from the text, the long form, the section or the file.
  const long = masked ? null : it.fullText;
  const { head, body } = headline(long ? withoutId(long, v.tag) : v.rest);
  const prs = it.refs.map((r) => p.prs.find((x) => x.number === r)).filter(Boolean) as Project["prs"];
  const rows = masked ? [] : p.items.filter((i) => i.id !== it.id && i.rowId);
  const chips = mentions(masked ? "" : long ?? titleOf(it), it.refs, new Set(rows.map((i) => i.rowId!)), masked ? null : it.rowId ?? v.tag)
    .filter((x) => !(x.kind === "pr" && prs.some((y) => y.number === x.n)));
  const early = masked ? "" : earlyText(it, p.readiness);
  const where = it.kind === "issue" ? it.file : `${it.file}:${it.line}`;
  return (
    <div className="dgrid">
      <div className="dmain">
        {head && <h2 className="dhead">{rich(inline(head))}</h2>}
        {masked && <Hidden />}
        <div className="prose">{paragraphs(body).map((t, n) => <p key={n}>{rich(inline(t))}</p>)}</div>
        {long && wasCut(long) && <p className="dnote">This text is shortened at 8,000 characters. Read the rest in the {it.kind === "issue" ? "issue" : "file"}.</p>}
        {check && <p className="dnote">Done when: {check}</p>}
        {!check && !masked && canEdit(it) && <p className="muted small">No acceptance check is written down.</p>}
        {early && <p className="dnote" role="note">⚠ {early} Define, Readiness says what.</p>}
        {edit && !masked && canEdit(it) && <ItemEdit key={opened} p={p} it={it} edit={edit} />}
        {!p.remoteOnly && <GuidanceNotes p={p} useGh={useGh} masked={masked} item={it} />}
      </div>
      <aside className="dside" aria-label="About this item">
        {!masked && it.section && (
          <section>
            <h3>Section</h3>
            <ol className="crumbs">{it.section.split(" › ").map((s, n) => <li key={n}>{s}</li>)}</ol>
          </section>
        )}
        {!masked && (
          <section>
            <h3>{it.kind === "issue" ? "Source" : "File and line"}</h3>
            <div className="dfile">
              <code>{where}</code>
              <button type="button" className="iconbtn" aria-label={it.kind === "issue" ? "Copy source" : "Copy file and line"} title="Copy" onClick={() => c.copy("where", where)}>
                {c.done === "where" ? <CheckIcon aria-hidden /> : <CopyIcon aria-hidden />}
              </button>
            </div>
            <span className="muted small" role="status">{c.done === "where" ? "Copied" : ""}</span>
          </section>
        )}
        <section>
          <h3>Found as</h3>
          <p>{FOUND_AS[it.kind]}</p>
        </section>
        <ItemPriority p={p} it={it} />
        <Waiting p={p} id={it.id} masked={masked} onSelect={onSelect} />
        {prs.length > 0 && (
          <section>
            <h3>Open pull requests</h3>
            {prs.map((x) => <div key={x.number} className="linkrow"><button className="linkbtn" onClick={() => onSelect({ t: "pr", n: x.number })}>{prLabel(x, masked)}</button></div>)}
          </section>
        )}
        {chips.length > 0 && (
          <section>
            <h3>Also mentions</h3>
            <ul className="chips">
              {chips.map((x) => {
                const to = x.kind === "id" ? rows.find((i) => i.rowId === x.label) : undefined;
                return (
                  <li key={x.label}>
                    {to
                      ? <button type="button" className="chip" title={itemTitle(to, masked)} onClick={() => onSelect({ t: "item", id: to.id })}>{x.label}</button>
                      : <span className="chip" title={x.kind === "pr" ? "Not an open pull request: merged, closed or elsewhere" : undefined}>{x.label}</span>}
                  </li>
                );
              })}
            </ul>
          </section>
        )}
      </aside>
    </div>
  );
}

function PrDetail({ p, n, look, onSelect, masked }: Common & { n: number; look?: GithubLook | null }) {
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
        <dt>Checks</dt><dd><Checks state={pullChecks(look, n)} /></dd>
        {!masked && <><dt>Author</dt><dd>{pr.author || "—"}</dd></>}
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

function BranchDetail({ p, useGh, name, onSelect, masked }: Common & { name: string }) {
  const b = p.branches.find((x) => x.name === name);
  if (!b) return <p className="muted">That branch is gone after the last scan.</p>;
  return (
    <div>
      <Tag lane="next">⑂ {b.status}</Tag>
      <h2 className="dtitle">{masked ? PRIVATE_BRANCH : b.name}</h2>
      {masked && <Hidden />}
      <dl className="facts">
        <dt>Ahead / behind</dt><dd>↑{b.ahead} ↓{b.behind} vs {p.defaultBranch}</dd>
        <dt>Last commit</dt><dd>{!masked && b.lastSubject} <span className="muted">({ago(b.lastCommitTs)})</span></dd>
        {!masked && b.worktree && <><dt>Worktree</dt><dd><code>{b.worktree}</code></dd></>}
        {b.pr !== null && <><dt>Pull request</dt><dd><button className="linkbtn" onClick={() => onSelect({ t: "pr", n: b.pr as number })}>#{b.pr}</button></dd></>}
      </dl>
      <Actions p={p} useGh={useGh} masked={masked} prompt={`In ${p.name}, review branch ${b.name} (${b.ahead} commits ahead of ${p.defaultBranch}). Tell me what it does, whether it is safe to merge, and what is left. Do not change anything yet.`} />
    </div>
  );
}
