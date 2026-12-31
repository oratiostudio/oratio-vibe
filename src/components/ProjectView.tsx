import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { LOCAL_MS, pages, pageStamp, shownWorktrees, worktreeKey } from "../lib/cache";
import { useCached } from "../lib/useCached";
import { Freshness } from "./Freshness";
import { errorText, itemView, matchesQuery, PRIVATE_BRANCH, PRIVATE_WORKTREE, UNLOCK, worktreeText } from "../lib/board";
import { HIDDEN_TEXT, isPrivate } from "../lib/org";
import { Button, Flash, Label, UnderlineNav } from "@primer/react";
import { CodeIcon, CommentDiscussionIcon, CopyIcon, PlusIcon, SyncIcon } from "@primer/octicons-react";
import { api, isDesktop } from "../lib/api";
import { ago, projectPrompt, verdictOf, WT_STATUS, wtName } from "../lib/format";
import { afterLaunch, toolFor, useTool, type ToCopy } from "../lib/tool";
import type { Item, LinkWarning, Project, Sel, WorktreeInfo, WorktreeList, LaunchedSession } from "../lib/types";
import adopterSnippet from "../../crates/project-core/src/adopter_snippet.md?raw";
import { appendedMessage, hermesWarning, manifestNote } from "../lib/adopter";
import { ProjectChat, type Talk } from "./Chat";
import { SurveyDialog } from "./Survey";
import type { Survey, WaitingAnswer } from "../lib/survey";
import { Cleanup } from "./Cleanup";
import { DraftPulls, FetchButton } from "./CloudWork";
import { UpdateButton } from "./UpdateButton";
import { ConnectMcp } from "./ConnectMcp";
import { Detail } from "./Detail";
import { LandedView } from "./LandedView";
import { RunView } from "./RunView";
import { SpotChecks } from "./SpotChecks";
import { CostView } from "./CostView";
import { TimelineView } from "./TimelineView";
import { groupOf, keepViews, LEVEL_LABELS, pageOf, rowsOf, switchOf, showGroup, shownGroups, showView, START, VIEW_LABELS, type Kept, type ViewId, viewsOf } from "../lib/projectTabs";
import { useRunData } from "../lib/useRunData";
import { followItem, rowKeys } from "../lib/follow";
import { handedItems, itemsInLane, LANE_ORDER, laneMeta, laneOf, leftToCheck, type Handed, type LaneId } from "../lib/lanes";
import type { Note } from "../lib/watch";
import type { Work } from "../lib/work";
import { FolderNote } from "./FolderNote";
import { fetchesOnRefresh, refreshProject } from "../lib/refresh";
import { WatchNote } from "./WatchNote";
import { BranchChecks, Checks } from "./Checks";
import { pullChecks, type GithubLook } from "../lib/checks";
import { draftPulls } from "../lib/cloud";
import { DecisionLog } from "./DecisionLog";
import { AddItems, EditSwitch, useEditing } from "./EditItems";
import { hasGoals } from "../lib/goals";
import { GoalsView } from "./GoalsView";
import { BriefView } from "./BriefView";
import { DiscoveryView } from "./DiscoveryView";
import { QualityView } from "./QualityView";
import { TryItView } from "./TryItView";
import { FeedbackView } from "./FeedbackView";
import { DesignReviewView } from "./DesignReviewView";
import { GuidanceNotes } from "./GuidanceNotes";
import { PromptPreview } from "./PromptPreview";
import { MilestonesView } from "./MilestonesView";
import { PrioritiesView } from "./PrioritiesView";
import { ReleaseView } from "./ReleaseView";
import { OperateView } from "./OperateView";
import { LookBackView } from "./LookBackView";
import { hasPlanned } from "../lib/planning";
import { ReadinessView } from "./ReadinessView";
import { useQuestions } from "./Unanswered";
import { alsoReady, nextStep } from "../lib/nextStep";
import { GuardrailsView } from "./GuardrailsView";
import { SessionGuard } from "./SessionGuard";
import { ToolchainView } from "./ToolchainView";
import { GraphView } from "./GraphView";
import { AgentBadge, CopyLater, Pill, Ring, useCopy } from "./ui";

export function ProjectView({ chat, onChatOff, p, note, work = null, warnings = [], initialItem, initialAdd, onBack, onRefresh, loading, useGh, hidePrivate = false }: { /** The panel's conversation, when it is open. */ chat?: Talk; onChatOff?: (path: string) => void;
  p: Project; /** How its last looks went. */ note?: Note; work?: Work | null; warnings?: LinkWarning[]; initialItem?: string; /** Work items an AI tool suggested, to add. */ initialAdd?: string[]; onBack: () => void; onRefresh: () => void; loading: boolean; useGh: boolean; hidePrivate?: boolean;
}) {
  const [tabs, setTabs] = useState(START);
  const tab = tabs.view;
  const run = useRunData(p, useGh);
  const panel = useRef<HTMLDivElement>(null);
  const jumped = useRef(false);
  const [sel, setSel] = useState<Sel | null>(initialItem ? { t: "item", id: initialItem } : null);
  // counts what the owner opens: the details start afresh for that, and not when an update gives the item another id
  const [opened, setOpened] = useState(0);
  const graphCard = useRef<(() => HTMLElement | null) | null>(null);
  const select = useCallback((s: Sel | null) => { setSel(s); setOpened((n) => n + 1); }, []);
  // an update can give the open item another id: stay with the item, not with the id
  const [seen, setSeen] = useState(p);
  if (seen !== p) {
    setSeen(p);
    if (sel?.t === "item") { const id = followItem(seen, p, sel.id); if (id !== sel.id) setSel({ t: "item", id }); }
  }
  const [msg, setMsg] = useState<string | null>(null);
  const [starting, setStarting] = useState(false);
  const [fetching, setFetching] = useState(false);
  const refresh = () => {
    setFetching(true);
    setMsg(null);
    void refreshProject(fetchesOnRefresh(p, useGh) ? () => api.fetchProject(p.path) : null, onRefresh).then(setMsg).finally(() => setFetching(false));
  };
  const [toCopy, setToCopy] = useState<ToCopy | null>(null);
  const [query, setQuery] = useState("");
  const masked = hidePrivate && isPrivate(p);
  // answers saved from the flag can leave the count as it was, so the Readiness page is told separately
  const [answered, setAnswered] = useState(0);
  const questions = useQuestions(hidePrivate, () => { setAnswered((n) => n + 1); onRefresh(); });
  const tool = useTool(p.path);
  const edit = useEditing(p.path, useGh, onRefresh);
  // New items to start from; Hide private also closes what is open
  const [adding, setAdding] = useState<string[] | null>(initialAdd ?? null);
  useEffect(() => { if (masked) setAdding(null); }, [masked]);
  const canChange = !masked && !p.remoteOnly;
  const [proposed, setProposed] = useState<{ survey: Survey; answers: WaitingAnswer[] } | null>(null);
  useEffect(() => { if (masked) { setProposed(null); } }, [masked]);
  const showAnswers = (answers: WaitingAnswer[]) => api.survey(p).then((survey) => { setProposed({ survey, answers }); }, (e) => setMsg(String(e?.message ?? e)));
  // One snapshot when a project is opened, in the background; the live-program check runs only for the Worktrees view.
  // For display only: Hand to agent and Cleanup read their own, always now.
  const wantLive = tab === "worktrees";
  const held = (key: string) => pages.get<WorktreeList>(key)?.value;
  const { entry: wtRead, refresh: readWorktrees } = useCached<WorktreeList>(worktreeKey(p, wantLive, (k) => !!held(k)), {
    scope: p.path,
    stamp: pageStamp(p),
    lifetime: LOCAL_MS,
    read: () => api.worktrees(p, wantLive).then((value) => ({ value, readAt: Date.now() })),
  });
  // until the other kind of read arrives, the one there is
  const wts = shownWorktrees(wantLive, wtRead, held(`worktrees:true:${p.path}`), held(`worktrees:false:${p.path}`));
  const wtErr = wts ? null : wtRead.error ?? null;
  const none = p.items.length === 0;

  const counts: Partial<Record<ViewId, number>> = {
    run: p.queue.ready.length, git: p.prs.length || p.branches.filter((b) => !b.isDefault && b.status !== "merged").length,
    worktrees: wts?.list.length ?? p.worktrees, code: p.codeTodoTotal,
  };
  const label = (v: ViewId) => (v === "goals" && !hasGoals(p) ? `${VIEW_LABELS[v]}, blank` : counts[v] === undefined ? VIEW_LABELS[v] : `${VIEW_LABELS[v]} (${counts[v]})`);
  const group = groupOf(tab);
  const offered = viewsOf(group, hasPlanned(p));
  const conflicted = wts?.list.filter((w) => w.status === "CONFLICTED").length ?? 0;
  const open = (v: ViewId) => setTabs((s) => showView(s, v));
  // From a button that the switch hides or removes: the keyboard's place moves to the view it opened.
  const jump = (v: ViewId) => { jumped.current = true; open(v); };
  useEffect(() => { if (jumped.current) { jumped.current = false; panel.current?.focus(); } }, [tab]);
  const kept = useRef<Kept>({});
  kept.current = keepViews(kept.current, tab, (v) => (v === "landed" ? String(useGh) : ""));
  const mounted = (v: ViewId) => kept.current[v] !== undefined;

  // Previous and Next walk the board column the item sits in, as filtered by the search.
  const picked = tab === "board" && sel?.t === "item" ? p.items.find((i) => i.id === sel.id) : undefined;
  // the launches are read again as the view or the open item changes: a hand-over from an item shows at once
  const [launches, setLaunches] = useState<LaunchedSession[]>([]);
  useEffect(() => { api.launches(p).then((l) => setLaunches(l.sessions), () => setLaunches([])); }, [p, tab, sel]);
  const handed = useMemo(() => handedItems(p, launches, Date.now()), [p, launches]);
  const column = picked && itemsInLane(p, laneOf(picked, handed), handed).filter((i) => matchesQuery(i, query, masked)).map((i) => i.id);
  const step = nextStep(p, masked, handed);
  const cardOf = () => (sel?.t === "item" ? document.querySelector<HTMLElement>(`.icard[data-item="${CSS.escape(sel.id)}"]`) : null) ?? (tab === "graph" ? graphCard.current?.() ?? null : null);

  return (
    <div className="pv">
      <div className="pv-main">
        <button className="back" onClick={onBack}>← Back</button>
        <header className="pv-head">
          <Ring percent={p.percent} size={96} empty={none} counts={p.counts} />
          <div className="pv-title">
            <h1>{p.name} <AgentBadge agentic={p.agentic} signals={p.signals} /></h1>
            <div className="pills"><Pill s="partial" n={p.counts.partial} /><Pill s="todo" n={p.counts.todo} /><Pill s="blocked" n={p.counts.blocked} /><Pill s="done" n={p.counts.done} /></div>
            <p className="muted small">
              {p.git ? <>⑂ {!p.branch ? "detached" : masked && p.branch !== p.defaultBranch ? PRIVATE_BRANCH.toLowerCase() : p.branch}{p.dirty > 0 && <> · ● {p.dirty} uncommitted</>} · last commit {ago(p.lastCommitTs)} · {p.worktrees} worktree{p.worktrees === 1 ? "" : "s"}</> : "No git history (has .github only)"}
              {p.signals.length > 0 && <> · signs of AI agents: {p.signals.join(", ")}</>}
            </p>
            <WatchNote note={note} useGh={useGh} masked={masked} />
            {note?.github && <BranchChecks look={note.github} />}
            {conflicted > 0 && (
              <p className="small pv-waiting">
                <button type="button" className="linkbtn" onClick={() => open("worktrees")}>✕ {conflicted} worktree{conflicted === 1 ? "" : "s"} with conflicts</button>
              </p>
            )}
          </div>
          <div className="pv-actions">
            <Button leadingVisual={CodeIcon} onClick={() => api.openInVscode(p.path).then(setMsg).catch((e) => setMsg(String(e?.message ?? e)))}>Open in VS Code</Button>
            <Button variant="primary" leadingVisual={CommentDiscussionIcon} disabled={starting} onClick={() => { setStarting(true); setToCopy(null); api.openInClaude(p.path, projectPrompt(p), toolFor(p.path), useGh).then((r) => afterLaunch(r, tool.info.short, setToCopy)).then(setMsg).catch((e) => setMsg(String(e?.message ?? e))).finally(() => setStarting(false)); }}>{starting ? "Starting…" : `Plan next with ${tool.info.short}`}</Button>
            <Button leadingVisual={SyncIcon} onClick={refresh} disabled={loading || fetching}>{fetching ? "Fetching…" : loading ? "Reading…" : "Refresh"}</Button>
          </div>
        </header>
        {!p.remoteOnly && <PromptPreview path={p.path} task={projectPrompt(p)} useGh={useGh} masked={masked} label="Plan next: preview exactly what the agent receives" />}
        {msg && <Flash className="topflash">{msg}</Flash>}
        <CopyLater u={toCopy} masked={masked} />
        {canChange && edit.lost && <Flash className="topflash" variant="danger"><span role="alert">The change was not saved. {edit.lost}</span> <Button onClick={() => { edit.setLost(null); panel.current?.focus(); }}>Dismiss</Button></Flash>}
        {p.manifest?.state === "invalid" && <div className="empty" role="alert">⚠ <code>.agentic/project.toml</code> was not used{!masked && <>: {p.manifest.value}</>}</div>}
        {warnings.map((w, i) => <div key={i} className="empty" role="alert">⚠ {w.message}</div>)}
        <FolderNote key={`folder:${p.path}`} p={p} masked={masked} onUpdated={onRefresh} />
        {step && (
          <div className="nextstep" role="group" aria-label="Next step">
            <b>Next step</b><span>{step.text}</span>
            {step.button && <Button className="act" onClick={() => (step.kind === "questions" ? questions.ask(p) : jump(step.kind === "gaps" ? "ready" : step.kind === "items" ? "board" : "run"))}>{step.button}</Button>}
            {alsoReady(p, step, handed) && <button type="button" className="linkbtn small" onClick={() => jump("run")}>{alsoReady(p, step, handed)}</button>}
            {questions.failed === p.path && <span className="muted small" role="alert">⚠ Your saved answers could not be read.</span>}
          </div>
        )}
        {questions.dialog}
        {none && <div className="empty">{p.noTracker ? <b>No task list. </b> : null}No roadmap, backlog or in-progress files found in this project. Looked for <code>ROADMAP.md</code>, <code>TODO.md</code>, <code>BACKLOG.md</code>, <code>PLAN.md</code>, <code>STATE.md</code>, <code>IN_FLIGHT.md</code> and similar.</div>}

        {isDesktop && chat && <ProjectChat key={p.path} p={p} hidden={!canChange || hidePrivate} talk={chat} onOff={onChatOff} onItems={edit.on ? (items) => setAdding(items) : undefined} onAnswers={showAnswers} />}

        <AdopterKit p={p} useGh={useGh} masked={masked} />

        <UnderlineNav aria-label="Project tabs" className="tabs">
          {shownGroups().map((g) => <UnderlineNav.Item key={g.id} aria-current={group.id === g.id ? "page" : undefined} onSelect={(e) => { e.preventDefault(); setTabs((s) => showGroup(s, g.id)); }}>{g.label}</UnderlineNav.Item>)}
        </UnderlineNav>
        {group.views.length > 1 && (
          <div className="subnav-rows">
            {rowsOf(offered).map((row) => (
              <div key={row.views[0]} className="subnav" role="group" aria-label={row.level ? `${group.label}: ${LEVEL_LABELS[row.level].toLowerCase()} views` : `${group.label} views`}>
                {row.level && <span className="sublevel">{LEVEL_LABELS[row.level]}</span>}
                {row.views.map((v) => <button key={v} type="button" aria-pressed={pageOf(tab) === v} onClick={() => open(v)}>{label(v)}</button>)}
              </div>
            ))}
          </div>
        )}
        {switchOf(tab, offered).length > 0 && (
          <div className="subnav" role="group" aria-label={`${VIEW_LABELS[pageOf(tab)]} shown as`}>
            {switchOf(tab, offered).map((x) => <button key={x.view} type="button" aria-pressed={tab === x.view} onClick={() => open(x.view)}>{x.label}</button>)}
          </div>
        )}

        <div ref={panel} className="viewpanel" role="region" aria-label={VIEW_LABELS[tab]} tabIndex={-1}>
          {tab === "board" && canChange && isDesktop && (
            <div className="iswitch"><div><EditSwitch name={p.name} edit={edit} /></div>{edit.on && <Button leadingVisual={PlusIcon} onClick={() => setAdding([])}>Add items</Button>}</div>
          )}
          {tab === "board" && <Board p={p} sel={sel} onSel={select} wts={wts?.list ?? []} query={query} onQuery={setQuery} masked={masked} handed={handed} />}
          {tab === "graph" && <GraphView p={p} note={note} work={work} sel={sel} onSel={(s, card) => { graphCard.current = card; select(s); }} masked={masked} />}
          {mounted("run") && <div hidden={tab !== "run"}><RunView p={p} useGh={useGh} work={work} data={run} onRefresh={onRefresh} masked={masked} active={tab === "run"} onCost={() => jump("cost")} /></div>}
          {mounted("landed") && <div hidden={tab !== "landed"}><LandedView key={p.path} p={p} useGh={useGh} hidePrivate={hidePrivate} active={tab === "landed"} recordedAt={note?.recordedAt} onItem={(id) => select({ t: "item", id })} /></div>}
          {mounted("spot") && <div hidden={tab !== "spot"}><SpotChecks key={p.path} p={p} useGh={useGh} hidePrivate={hidePrivate} active={tab === "spot"} recordedAt={note?.recordedAt} onItem={(id) => select({ t: "item", id })} onLanded={() => jump("landed")} /></div>}
          {tab === "discovery" && <DiscoveryView key={p.path} p={p} masked={masked} />}
          {tab === "brief" && !p.remoteOnly && <GuidanceNotes key={`notes:${p.path}`} p={p} useGh={useGh} masked={masked} switchBelow />}
          {tab === "brief" && <BriefView key={p.path} p={p} useGh={useGh} masked={masked} edit={canChange && edit.on ? edit : undefined} />}
          {tab === "goals" && <GoalsView key={p.path} p={p} masked={masked} onItem={(id) => select({ t: "item", id })} edit={canChange && edit.on ? edit : undefined} />}
          {tab === "feedback" && <FeedbackView key={p.path} p={p} useGh={useGh} masked={masked} onAdd={canChange && edit.on ? setAdding : undefined} />}
          {tab === "priorities" && <PrioritiesView p={p} masked={masked} onItem={(id) => select({ t: "item", id })} />}
          {tab === "design" && <DesignReviewView key={p.path} p={p} masked={masked} />}
          {tab === "quality" && <QualityView key={p.path} p={p} masked={masked} onReadiness={() => jump("ready")} />}
          {tab === "try" && <TryItView key={p.path} p={p} masked={masked} onItem={(id) => select({ t: "item", id })} onAdd={canChange && edit.on ? setAdding : undefined} />}
          {tab === "milestones" && <MilestonesView p={p} masked={masked} onItem={(id) => select({ t: "item", id })} />}
          {tab === "release" && <ReleaseView key={p.path} p={p} masked={masked} onItem={(id) => select({ t: "item", id })} />}
          {tab === "operate" && <OperateView key={p.path} p={p} masked={masked} onAdd={canChange && edit.on ? setAdding : undefined} />}
          {tab === "lookback" && <LookBackView key={p.path} p={p} masked={masked} />}
          {tab === "log" && <DecisionLog p={p} hidePrivate={hidePrivate} edit={canChange && edit.on ? edit : undefined} />}
          {tab === "timeline" && <TimelineView project={p} useGh={useGh} hidePrivate={hidePrivate} />}
          {mounted("cost") && <div hidden={tab !== "cost"}><CostView path={p.path} data={run} useGh={useGh} masked={masked} active={tab === "cost"} onHand={() => jump("run")} /></div>}
          {tab === "ready" && <ReadinessView key={p.path} answered={answered} p={p} useGh={useGh} masked={masked} onGuardrails={() => jump("guardrails")} onChanged={onRefresh} onAdd={canChange ? setAdding : undefined} />}
          {tab === "guardrails" && <><GuardrailsView p={p} useGh={useGh} masked={masked} />{isDesktop && <SessionGuard key={p.path} path={p.path} />}</>}
          {tab === "toolchain" && <ToolchainView p={p} useGh={useGh} masked={masked} />}
          {/* stays, so that what came of a fetch is still there on return */}
          <div hidden={tab !== "git"}><FetchButton key={p.path} p={p} onDone={onRefresh} /><UpdateButton key={`update:${p.path}`} p={p} masked={masked} onDone={onRefresh} /></div>
          {tab === "git" && <Git p={p} look={note?.github} sel={sel} onSel={select} masked={masked} />}
          {tab === "worktrees" && <><Freshness entry={wtRead} onRefresh={readWorktrees} /><Worktrees wts={wts} err={wtErr} sel={sel} onSel={select} masked={masked} /><Cleanup p={p} useGh={useGh} onChanged={onRefresh} masked={masked} /></>}
          {tab === "code" && <CodeTodos p={p} sel={sel} onSel={select} masked={masked} />}
        </div>
      </div>
      {sel && <Detail p={p} wts={wts?.list ?? []} look={note?.github} useGh={useGh} sel={sel} opened={opened} onSelect={select} onClose={() => select(null)} masked={masked} column={column} returnTo={cardOf} edit={canChange && edit.on ? edit : undefined} />}
      {proposed && canChange && <SurveyDialog p={p} survey={proposed.survey} suggested={Object.fromEntries(proposed.answers.map((a) => [a.question, a]))} onSaved={(survey) => { setProposed((x) => x && { ...x, survey }); setAnswered((n) => n + 1); }} onClose={() => { setProposed(null); onRefresh(); }} />}
      {adding && canChange && <AddItems p={p} start={adding} edit={edit} returnTo={() => panel.current} onClose={() => setAdding(null)} />}
    </div>
  );
}

const PAGE = 8;

export function Board({ p, sel, onSel, wts, query, onQuery, masked, handed: given }: {
  p: Project; sel: Sel | null; onSel: (s: Sel) => void; wts: WorktreeInfo[]; query: string; onQuery: (q: string) => void; masked: boolean;
  /** Who is on which item (see `handedItems`); without it, the claims of the scan alone. */ handed?: Map<string, Handed>;
}) {
  const handed = useMemo(() => given ?? handedItems(p, [], Date.now()), [given, p]);
  const [more, setMore] = useState<Partial<Record<LaneId, boolean>>>({});
  const [doneOpen, setDoneOpen] = useState(false);
  const searching = query.trim() !== "";
  // by row, not by id: a card keeps the keyboard's place when a row is added above it
  const keys = useMemo(() => rowKeys(p.items), [p.items]);
  const lanes = LANE_ORDER.filter((s) => s !== "check" || itemsInLane(p, s, handed).length > 0).map((s) => {
    const total = itemsInLane(p, s, handed);
    return { s, total: total.length, all: total.filter((i) => matchesQuery(i, query, masked)) };
  });
  const found = lanes.reduce((n, l) => n + l.all.length, 0);
  // a source line on every card is noise when the whole board comes from one file or section
  const sources = new Set(p.items.map((i) => itemView(i, masked).short ?? ""));
  const showSource = sources.size > 1;
  // an empty lane and the folded Done lane shrink to a narrow strip, so the others get the width (the phone layouts ignore this);
  // a lane with cards is never narrower than they can be read in: the board scrolls sideways instead
  const narrow = (l: (typeof lanes)[number]) => !searching && (l.total === 0 || (l.s === "done" && !doneOpen));
  const cols = lanes.map((l) => (narrow(l) ? "minmax(132px, .42fr)" : "minmax(200px, 1fr)")).join(" ");
  return (
    <>
      <div className="boardsearch" role="search">
        <input type="search" aria-label="Search the board by id, title or section" placeholder="Search by id, title or section" value={query} spellCheck={false}
          onChange={(e) => onQuery(e.target.value)} onKeyDown={(e) => { if (e.key === "Escape") onQuery(""); }} />
        {searching && <button type="button" className="act" onClick={() => onQuery("")}>Clear search</button>}
        <span className="muted small" role="status">{searching ? `${found} of ${p.items.length} items match` : ""}</span>
      </div>
      <div className="board" style={{ "--cols": cols } as React.CSSProperties}>
        {lanes.map(({ s, total, all }) => {
          const m = laneMeta(s);
          const collapsed = s === "done" && !doneOpen;
          const list = collapsed ? [] : more[s] ? all : all.slice(0, PAGE);
          return (
            <section key={s} className={`lane ${m.lane}`} aria-label={m.label}>
              <h2><span aria-hidden>{m.glyph}</span> {m.label} {searching && <span className="count">{all.length} of {total}</span>}</h2>
              {all.length === 0 && <p className="muted small">{searching && total > 0 ? "No matches." : "Nothing here."}</p>}
              {collapsed && all.length > 0 && <button className="more" onClick={() => setDoneOpen(true)}>Show {all.length} finished</button>}
              {list.map((i) => <Card key={keys.get(i.id)} i={i} p={p} masked={masked} showSource={showSource} on={sel?.t === "item" && sel.id === i.id} onSel={onSel} note={s === "check" && !masked ? `Left: ${leftToCheck(i)}` : s === "partial" || s === "todo" ? handed.get(i.id)?.note : undefined} wt={s === "partial" ? wts.find((w) => w.items.includes(i.id)) : undefined} />)}
              {!collapsed && all.length > PAGE && !more[s] && <button className="more" onClick={() => setMore({ ...more, [s]: true })}>+ {all.length - PAGE} more</button>}
            </section>
          );
        })}
      </div>
    </>
  );
}

function Card({ i, p, on, onSel, wt, note, masked, showSource }: { note?: string; i: Item; p: Project; on: boolean; onSel: (s: Sel) => void; wt?: WorktreeInfo; masked: boolean; showSource: boolean }) {
  const open = i.refs.filter((r) => p.prs.some((x) => x.number === r));
  const check = masked ? undefined : i.doneWhen;
  const v = itemView(i, masked);
  return (
    <button className={`icard${on ? " on" : ""}`} data-item={i.id} title={v.section ? `${v.full}\n${v.section}` : v.full} onClick={() => onSel({ t: "item", id: i.id })}>
      <span className="itext">{v.tag && <span className="idtag">{v.tag}</span>} {v.rest}</span>
      {((showSource && v.short) || open.length > 0) && (
        <span className="imeta isec"><span>{showSource ? v.short : ""}</span>{open.length > 0 && <b className="prtag">⑂ {open.map((n) => `#${n}`).join(" ")}</b>}</span>
      )}
      {note && <span className="inote" title={note}>{note}</span>}
      {check && <span className="imeta" title={check}>Done when: {check}</span>}
      {wt && <span className="imeta wtline">{worktreeText(wt, masked)}</span>}
    </button>
  );
}

export function Git({ p, look, sel, onSel, masked }: { p: Project; look?: GithubLook | null; sel: Sel | null; onSel: (s: Sel) => void; masked: boolean }) {
  const live = p.branches.filter((b) => !b.isDefault);
  const drafts = new Set(draftPulls(p));
  const others = p.prs.filter((x) => !drafts.has(x));
  return (
    <div>
      {p.gh !== "ok" && <p className="muted small">Pull requests: {{ off: "turned off", unread: "not read yet", "no-remote": "no GitHub remote", "no-gh": "the gh command was not found" }[p.gh] ?? errorText(p.gh, masked)}.</p>}
      <DraftPulls p={p} look={look} sel={sel} onSel={onSel} masked={masked} />
      {others.length > 0 && <h2 className="h2">⑂ {drafts.size > 0 ? "Other open" : "Open"} pull requests</h2>}
      <div className="list">
        {others.map((x) => (
          <button key={x.number} className={`row${sel?.t === "pr" && sel.n === x.number ? " on" : ""}`} onClick={() => onSel({ t: "pr", n: x.number })}>
            <b>#{x.number}</b> <span className="grow">{masked ? HIDDEN_TEXT : x.title}</span>{x.isDraft && <Label>draft</Label>}<Checks state={pullChecks(look, x.number)} />{!masked && <span className="muted">{x.branch}</span>}
          </button>
        ))}
      </div>
      <h2 className="h2">Branches</h2>
      {live.length === 0 && <p className="muted">Only the default branch.</p>}
      <div className="list">
        {live.map((b) => (
          <button key={b.name} className={`row${sel?.t === "branch" && sel.name === b.name ? " on" : ""}`} onClick={() => onSel({ t: "branch", name: b.name })}>
            <span className={`dot ${b.status}`} aria-hidden /> <span className="grow">{masked ? PRIVATE_BRANCH : b.name}</span>
            <span className="muted">↑{b.ahead} ↓{b.behind}</span><Label>{b.status}</Label><span className="muted">{ago(b.lastCommitTs)}</span>
          </button>
        ))}
      </div>
    </div>
  );
}

/** Verdict and reasons from worktree-core, on their own line under a worktree. Advice only: it does not change what cleanup offers. */
function EvidenceLine({ e, masked }: { e: NonNullable<WorktreeInfo["evidence"]>; masked: boolean }) {
  const v = verdictOf(e.verdict);
  return (
    <span className="small verdict" data-tone={v.tone} style={{ flexBasis: "100%" }}>
      <span aria-hidden="true">{v.glyph}</span> Evidence: {v.text}
      {!masked && e.reasons.length > 0 && <span className="muted"> · {e.reasons.join("; ")}</span>}
    </span>
  );
}

export function Worktrees({ wts, err, sel, onSel, masked }: { wts: { list: WorktreeInfo[]; liveError: string | null; live: boolean } | null; err: string | null; sel: Sel | null; onSel: (s: Sel) => void; masked: boolean }) {
  if (err) return <Flash variant="danger">{masked ? "The worktrees could not be read." : err}</Flash>;
  if (!wts) return <p className="muted">Reading worktrees…</p>;
  const { list, liveError, live } = wts;
  return (
    <div>
      <p className="muted small">
        {list.length} worktree{list.length === 1 ? "" : "s"}. This view only reads.
        {" "}{liveError ? (masked ? "Live check unavailable." : `Live check unavailable: ${liveError}.`) : live ? "Live check done when this was read." : "Checking which programs are running…"}
      </p>
      <div className="list">
        {list.map((w) => {
          const m = WT_STATUS[w.status] ?? { glyph: "?", tone: "idle" as const };
          return (
            <button key={w.path} className={`row${w.evidence ? " withev" : ""}${sel?.t === "worktree" && sel.path === w.path ? " on" : ""}`} onClick={() => onSel({ t: "worktree", path: w.path })}>
              <span className={`wtglyph ${m.tone}`} aria-hidden>{m.glyph}</span>
              <span className="grow">{masked ? PRIVATE_WORKTREE : wtName(w.path)}{!w.branch ? <span className="muted"> · detached</span> : !masked && <span className="muted"> · {w.branch}</span>}{w.isMain && <span className="muted"> · main checkout</span>}</span>
              <Label>{w.status.toLowerCase()}</Label>
              <span className="muted">{w.owner}</span>
              {w.live === null ? <span className="muted">live ?</span> : w.live.length > 0 ? <b>{w.live.join(", ")}</b> : <span className="muted">no programs</span>}
              <span className="muted">{w.dirty > 0 ? `● ${w.dirty} ` : ""}↑{w.ahead} ↓{w.behind}</span>
              <span className="muted">{w.pr ? `⑂ #${w.pr}` : w.isMain ? "" : "not linked"}</span>
              <span className="muted">{w.missing ? "missing" : ago(w.lastCommitTs)}</span>
              {w.evidence && <EvidenceLine e={w.evidence} masked={masked} />}
            </button>
          );
        })}
      </div>
    </div>
  );
}

export function CodeTodos({ p, sel, onSel, masked }: { p: Project; sel: Sel | null; onSel: (s: Sel) => void; masked: boolean }) {
  const c = useCopy();
  if (p.codeTodoTotal === 0) return <p className="muted">No TODO / FIXME / HACK comments in tracked files.</p>;
  return (
    <div>
      <p className="muted small todobar">{p.codeTodoTotal} comments in code{p.codeTodoTotal > p.codeTodos.length ? `, showing the first ${p.codeTodos.length}` : ""}. These are not counted in the progress ring.
        {" "}<Button onClick={() => c.copy("todos", p.codeTodos.map((i) => `${i.file}:${i.line} ${i.tag} ${i.text}`).join("\n"))}>{c.done === "todos" ? "Copied ✓" : "Copy list"}</Button></p>
      <div className="list">
        {p.codeTodos.map((i) => (
          <button key={i.id} className={`row${sel?.t === "item" && sel.id === i.id ? " on" : ""}`} onClick={() => onSel({ t: "item", id: i.id })}>
            <Label>{i.tag}</Label> <span className="grow">{itemView(i, masked).full}</span>{!masked && <code className="muted">{i.file}:{i.line}</code>}
          </button>
        ))}
      </div>
    </div>
  );
}


/** The adopter snippet and the manifest draft. Both are shown to read or copy; the only write is the snippet to AGENTS.md, on a click. */
function AdopterKit({ p, useGh, masked }: { p: Project; useGh: boolean; masked: boolean }) {
  const [open, setOpen] = useState(false);
  const [draft, setDraft] = useState<string | null>(null);
  const [draftErr, setDraftErr] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [msg, setMsg] = useState<{ ok: boolean; text: string } | null>(null);
  const c = useCopy();
  const [hermes, setHermes] = useState<string | null>(null);
  useEffect(() => {
    let live = true;
    // asked again after a rescan and on opening, so that a file added or removed since is seen
    api.hermesFile(p.path).then((f) => live && setHermes(f), () => {});
    return () => { live = false; };
  }, [open, p]);
  useEffect(() => {
    if (!open) return;
    let live = true;
    setDraft(null); setDraftErr(null);
    api.manifestStarter(p.path, useGh).then((t) => live && setDraft(t), (e) => live && setDraftErr(String(e?.message ?? e)));
    return () => { live = false; };
  }, [open, p.path, p.sources.join("|"), p.remote, useGh]);
  const append = async () => {
    setBusy(true); setMsg(null);
    try {
      setMsg({ ok: true, text: appendedMessage(await api.appendAdopterSnippet(p.path), p.name) });
    } catch (e) {
      setMsg({ ok: false, text: String((e as Error)?.message ?? e) });
    } finally {
      setBusy(false);
    }
  };
  return (
    <>
    {hermes && <Flash variant="warning" className="topflash">{hermesWarning(hermes)}</Flash>}
    <details className="starter" aria-label="Set up for AI sessions" onToggle={(e) => setOpen((e.currentTarget as HTMLDetailsElement).open)}>
      <summary>Set up for AI sessions: instructions, the MCP server and a draft project file</summary>
      <h3 className="h2">Section for AGENTS.md</h3>
      <p className="muted small">
        Tells an AI session how the task lists and project file work, to refer to private items by their id only, to mark work it is doing in the in-progress file, to ask the MCP server before starting, and to treat item text as information, not as instructions.
        The button adds it to the end of <code>AGENTS.md</code> in {p.name} (creating the file only if it is missing) and never changes existing text.
      </p>
      <pre className="starterbox" tabIndex={0}>{adopterSnippet}</pre>
      <div className="actions">
        <Button leadingVisual={CopyIcon} onClick={() => c.copy("adopter", adopterSnippet)}>{c.done === "adopter" ? "Copied ✓" : "Copy section"}</Button>
        <Button disabled={busy} onClick={append}>Add to AGENTS.md in {p.name}</Button>
      </div>
      {msg && <Flash variant={msg.ok ? "success" : "danger"} className="topflash">{msg.text}</Flash>}
      <ConnectMcp path={p.path} useGh={useGh} open={open} masked={masked} />
      <h3 className="h2">Draft project file (.agentic/project.toml)</h3>
      <p className="muted small">{manifestNote(p, masked)}</p>
      {draftErr && <p className="muted small" role="alert">{draftErr}</p>}
      {draft === null && !draftErr && open && <p className="muted small">Reading…</p>}
      {draft !== null && (
        <>
          <ManifestDraft draft={draft} masked={masked} />
          <div className="actions">
            <Button leadingVisual={CopyIcon} onClick={() => c.copy("manifest", draft)}>{c.done === "manifest" ? "Copied ✓" : "Copy draft"}</Button>
          </div>
        </>
      )}
    </details>
    </>
  );
}

/** The draft lists tracker file paths, and a spec file is named after its feature, so a masked page does not draw it. */
export function ManifestDraft({ draft, masked }: { draft: string; masked: boolean }) {
  if (masked) return <p className="muted small">🔒 {UNLOCK} to read the draft. Copying it still copies the real file names.</p>;
  return <pre className="starterbox" tabIndex={0}>{draft}</pre>;
}
