import type { Need } from "./readiness";

export type State = "done" | "partial" | "todo" | "blocked";
export type Kind = "checkbox" | "table" | "bullet" | "codeTodo" | "issue" | "spec";

export interface Item {
  id: string; text: string; state: State; kind: Kind; file: string; line: number;
  section: string; refs: number[]; tag: string | null; hash: string; rowId?: string | null;
  /** The whole row without its acceptance check, only when that was shortened. Never shown for a masked item. */
  fullText?: string | null;
  /** `text` without its acceptance check, only where it holds one. Show an item by `titleOf`: `text` is what its hash and an approval go by. */
  bare?: string;
  /** The acceptance check. As private as `text`. */
  doneWhen?: string;
}
export type TrackerKind = "roadmap" | "owner" | "decisions" | "in-flight" | "procedure";
export interface TrackedItem { kind: TrackerKind; item: Item }
export type Visibility = "public" | "private" | "internal" | "unknown";
export type ManifestState =
  | { state: "absent" }
  | { state: "valid"; value: { schema: number; org?: string | null; role?: string | null; visibility: Visibility; trackers: { path: string; kind: TrackerKind }[]; links: { to: string; type: string; what: string; docs: string[] }[] } }
  | { state: "invalid"; value: string };
export interface Branch {
  name: string; isDefault: boolean; current: boolean; ahead: number; behind: number;
  lastCommitTs: number; lastSubject: string; status: "default" | "merged" | "active" | "idle" | "stale";
  pr: number | null; worktree: string | null;
}
export interface Pr {
  number: number; title: string; branch: string; /** From another repository. */ fork?: boolean; isDraft: boolean; url: string; updatedAt: string; author: string;
}
export interface Counts { done: number; partial: number; todo: number; blocked: number }
/** Compared with the default branch as this computer last fetched it. */
export interface Folder { behind: number; /** Files with items that are newer there. */ newer: string[]; /** Files with items that this branch changed and that are not merged yet. */ unmerged: string[]; /** git could not compare the files. */ unknown?: boolean }
export interface Project {
  path: string; name: string; git: boolean; githubDir: boolean; agentic: boolean; signals: string[];
  branch: string | null;
  head?: string | null; defaultBranch: string | null; dirty: number; remote: string | null; lastCommitTs: number;
  /** How the folder differs from the default branch, where that can make its items out of date; absent or null when it does not. */ folder?: Folder | null;
  worktrees: number; items: Item[]; counts: Counts; percent: number; codeTodos: Item[]; codeTodoTotal: number;
  sources: string[]; branches: Branch[]; prs: Pr[]; gh: string;
  queue: Queue; leadPrompt: string | null; ledgers: string[];
  /** Changes when one of the run logs does. */
  ledgerStamp?: string;
  worktreeDetail?: WorktreeInfo[];
  manifest?: ManifestState; tracked?: TrackedItem[]; /** Decisions and risks written down in the project, closed ones included. */ log?: DecisionEntry[]; goals?: Goals; /** `file:line` of a row that can wait for the owner to when that line was last committed, in seconds. */ changed?: Record<string, number>; /** Item id to what its row says of owner, date, milestone, goal, value and effort. */ planned?: Record<string, Planned>; /** Tracker file to the line of its cut line for the first release. */ cuts?: Record<string, number>; /** What it should have before new work starts, as far as its files say. */ readiness?: Need[]; noTracker?: boolean;
  /** Survey questions asked and not answered; 0 where none can be asked. */
  unanswered?: number;
  /** Read through gh for a repository that is not checked out: items and links only. `path` is `remote:owner/name`. */
  remoteOnly?: boolean; remoteVisibility?: Visibility;
  /** What GitHub said about a checked-out repository; "unknown" when it was not asked or could not confirm. */
  githubVisibility?: Visibility;
}
/** What the work is for. Texts are as private as an item's. */
export interface Goal { id: string; text: string; /** null: not written down. */ check: string | null; file: string; line: number }
export interface Planned { owner?: string; /** YYYY-MM-DD */ due?: string; milestone?: string; badDue?: string; /** Ids with a comma between them; those that exist are in `Goals`. */ goal?: string; value?: string; effort?: string }
export interface Goals { list: Goal[]; /** Item id to the goals its text names. */ cited: Record<string, string[]>; unknown: { item: string; goal: string }[] }
/** A row of the project's own decision or risk log. Its texts are as private as an item's. */
export interface DecisionEntry {
  kind: "decision" | "risk"; state: "open" | "closed" | "withdrawn"; /** YYYY-MM-DD */ date: string | null;
  text: string; /** Or the mitigation. */ answer: string | null; by: string | null; rowId: string | null; items: string[]; file: string; line: number;
}
export interface RemoteRead { projects: Project[]; skipped: string[]; unreadable: string[] }
export interface WorktreeInfo {
  path: string; branch: string | null; isMain: boolean; status: string; reasons: string[]; owner: string;
  dirty: number; ahead: number; behind: number; lastCommitTs: number; missing: boolean; ignoredFiles: string[];
  /** Programs running inside it; null when the live check did not run or could not. */
  live: string[] | null; pr: number | null; prState: string | null; items: string[]; ledgerRow: string | null;
  /** worktree-core's verdict and reasons, for display only; absent until read, and never set for the main checkout. */
  evidence?: EvidenceInfo | null;
}
export type Verdict = "superseded" | "superseded-but-dirty" | "partly-on-default" | "unique-work" | "unknown";
export interface EvidenceInfo { verdict: Verdict; reasons: string[] }
export interface WorktreeEvidenceRow { path: string; branch: string | null; evidence: EvidenceInfo }
export type CleanupKind = "removeWorktree" | "deleteBranch" | "deleteGoneBranch" | "deleteMergedByPr" | "prune";
export interface CleanupCandidate { kind: CleanupKind; target: string; label: string; reason: string; command: string; undo: string | null; warning: string | null; processAck: boolean; mergedPr?: number | null }
export interface CleanupPlan { candidates: CleanupCandidate[]; notOffered: { label: string; why: string }[] }
export interface CleanupView { enabled: boolean; plan: CleanupPlan; liveError: string | null }
export interface CleanupRequest { kind: CleanupKind; target: string; ack: boolean }
export interface CleanupOutcome { kind: CleanupKind; target: string; label: string; command: string; ok: boolean; message: string; undo: string | null }
export interface WorktreeList { worktrees: WorktreeInfo[]; liveError: string | null; queue: Queue }
export interface Found { path: string; name: string; git: boolean; githubDir: boolean; viaWorktree: boolean }
export interface Launched { launched: boolean; command: string; terminal: string | null; pastePrompt: boolean; /** As given to the tool, to paste. */ prompt: string; /** Why this start was not added to the permanent record. */ recordWarning?: string | null }
/** A Claude Code session, with the project and branch of the innermost worktree it is in. */
export interface Session { path: string; branch: string | null; pid: number; name: string; startedAtMs: number; sessionId?: string; status: "busy" | "idle" | "waiting" | "unknown"; waitingFor: string | null }

export interface QueueEntry { id: string; hash: string }
/** `stale`: a claim by an agent-named branch that looks abandoned. Still held until the owner takes the item back. */
export interface OnHold { id: string; reason: string; stale?: boolean }
/** `waits`: the ids of the unfinished items that each item waits for. */
export interface Queue { ready: QueueEntry[]; onHold: OnHold[]; waits?: Record<string, string[]> }
export interface ApprovedItem { id: string; text: string; hash: string; file: string; line: number; section: string; bare?: string; /** The check that the owner saw. An approval is refused when the tracker says another. */ doneWhen?: string }
export interface HeldItem { id: string; text: string; reason: string }
export interface Limits { perItemMinutes: number | null; perItemUsd: number | null; runMinutes: number | null; runUsd: number | null; perItemTokens?: number | null; runTokens?: number | null }
/** Where a figure came from: measured by the app, reported by a session or the owner, or estimated. */
export type Provenance = "measured" | "reported" | "estimated";
export interface CostFigure { tokens: number | null; minutes: number | null; cost: number | null; provenance: Provenance; input?: number | null; output?: number | null; cacheCreation?: number | null; cacheRead?: number | null }
/** Unit prices in force for a record; a new version is added on every edit and old ones are kept. */
export interface PriceTable { version: number; perMillionTokens: number; perHour: number; updated: string; perMillionInput?: number | null; perMillionOutput?: number | null; perMillionCacheCreation?: number | null; perMillionCacheRead?: number | null }
export interface RunRecord {
  id: string; project: string; projectName: string; created: string; items: ApprovedItem[]; onHold: HeldItem[];
  limits: Limits; leadPrompt: string | null; handoffFile: string; planned?: CostFigure | null; actual?: CostFigure | null; priceTable?: PriceTable | null;
}
export interface Approved { id: string; handoffFile: string; prompt: string; launched: boolean; command: string; terminal: string | null; pastePrompt: boolean; /** Why the approval was not added to the permanent record. */ recordWarning?: string | null }
export type LedgerStatus = "queued" | "building" | "inReview" | "merged" | "parked" | "blocked" | "needsDecision" | "unknown";
export interface LedgerRow { item: string; status: LedgerStatus; rawStatus: string; pr: number | null; prState: string | null; note: string; cost?: number | null; tokens?: number | null; minutes?: number | null }
export interface Ledger { path: string; status: string | null; rows: LedgerRow[]; before: number | null; after: number | null; parsed: boolean; modified?: number }

/** What is selected on the project page. */
export type Sel =
  | { t: "item"; id: string }
  | { t: "pr"; n: number }
  | { t: "branch"; name: string }
  | { t: "worktree"; path: string };

export interface UsageTotals { input: number; output: number; cacheCreation: number; cacheRead: number; messages: number; sessions: number; filesSkipped: number; /** Null: the log names no model. */ byModel?: ModelUse[] }
export interface ModelUse { model: string | null; input: number; output: number; cacheCreation: number; cacheRead: number; messages: number }
export interface UsageFolders { tool: string; folders: string[]; total?: number; capped?: boolean }

/** A named set of projects with an optional shared budget (dollars). The budget is cost data. */
export interface Programme { name: string; projects: string[]; budgetUsd?: number | null }

export interface LinkEvidence { project: string; file: string; line: number; note: string }
export interface RepoLink {
  from: string; to: string; fromPath: string | null; toPath: string | null;
  type: "depends-on" | "informs" | "shares" | null; what: string; inferred: boolean; evidence: LinkEvidence[];
}
export interface LinkWarning { project: string; kind: "privateTarget" | "docsOutside"; message: string }
export interface LinkReport { links: RepoLink[]; warnings: LinkWarning[] }

export type AgentName = "aider" | "antigravity" | "claude" | "codex" | "copilot" | "cursor" | "devin" | "gemini" | "grok";
export type AgentRole = "involved" | "authored";
export type AgentConfidence = "low" | "medium" | "high";
export interface Attribution { agent: AgentName; role: AgentRole; confidence: AgentConfidence }
export interface AgentPull {
  number: number; title: string; branch: string; url: string; state: "open" | "merged" | "abandoned";
  commits: number; commitsRead: boolean; mergedAt: number | null; leadTimeSecs: number | null; agents: Attribution[]; conflict: boolean;
}
export interface AgentSummary {
  agent: AgentName; role: AgentRole; confidence: AgentConfidence;
  pullsOpened: number; pullsOpen: number; pullsMerged: number; pullsAbandoned: number; pullsInvolved: number;
  commits: number; branches: number; leadTimeSecs: number | null; itemsDelivered: number;
}
/** `github` is ok | partial | off | no-remote | no-gh | remote-only | error: ... */
export interface RepoActivity {
  github: string; agents: AgentSummary[]; pulls: AgentPull[];
  unknown: { pulls: number; commits: number; branches: number }; conflicts: number; limited: boolean;
}

/** The tracker after the last change of one day (UTC). `ts` is in seconds. */
export interface TimelinePoint { ts: number; sha: string; counts: Counts; percent: number }
/** A finished roadmap row. `source` says where its agents were read from; empty agents means unknown. */
export interface TimelineItem {
  text: string; rowId: string | null; file: string; line: number; doneAt: number | null; openSecs: number | null;
  leadTimeSecs: number | null; pulls: number[]; source: "pulls" | "commit" | "none"; agents: Attribution[];
  conflict: boolean; commitsUnread: boolean;
}
/** `status` is ok | no-history | no-tracker | remote-only | partial-clone | error: ... ; `github` is as in RepoActivity. */
/** A merged pull request. `mergedSince` set means the list was cut, and earlier merges can be missing. */
export interface TimelineMerge { number: number; mergedAt: number; leadTimeSecs: number | null }
export interface Timeline {
  status: string; points: TimelinePoint[]; done: TimelineItem[]; limited: boolean; incomplete: boolean; github: string; pullsLimited: boolean;
  merged: TimelineMerge[]; mergedSince: number | null;
}

/** What the lead runner answers over its local socket (`crates/runner-link`). */
export interface LiveTokens { input: number; output: number; cacheCreation: number; cacheRead: number }
export interface LiveStep { at: number; tool: string; path: string | null }
export interface LiveFeed {
  startedAt: number; updatedAt: number; sessionId: string | null; model: string | null; outcome: string | null; tokens: LiveTokens;
  estimatedUsdMicros: number | null; estimateIncomplete: boolean; notContained: string | null; stepCount: number; steps: LiveStep[];
}
export interface LiveJob {
  job: { id: number; repository: string; itemId: string; state: string; pr: number | null; updatedAt: number; stoppedAt?: string | null };
  createdAt: number; feed: LiveFeed | null;
  /** Of the job's last turn. A runner from before it kept these leaves them out. */
  tool?: string | null; model?: string | null;
  used?: { attempts: number; furtherTurns: number; tokens: number; turns: number; seconds: number } | null;
}
/** What every job may use, over all its attempts and further turns. Tokens without cache reads. */
export interface JobLimits { attempts: number; furtherTurns: number; tokens: number; turns: number; minutes: number }
export type RunnerRefused = { type: "refused"; reason: "off" | "invalid" | "notEnabled" | "unsupported" | "unavailable" | "notPossible" | "noToken" | "unreadable" | "changed" | "duplicate" };
export type RunnerLive =
  | { type: "live"; jobs: LiveJob[]; running: number; truncated: boolean; stopped: boolean; repositories: string[]; paused: string[]; limits?: JobLimits | null }
  | RunnerRefused;
/** One unfinished tracker row: `text` is all of it, with its acceptance check on a second line. `digest` is null when it cannot be shown in full, so it cannot be approved. */
export interface RunnerCandidate { itemId: string; text: string; line: number; section: string; digest: string | null }
export type RunnerCandidates =
  | { type: "candidates"; repository: string; file: string; branch: string; prompt: string; items: RunnerCandidate[]; truncated: boolean }
  | RunnerRefused;
/** `start` queues a stopped job again, `approve` queues an item. None of these starts an agent. */
export type RunnerControl =
  | { type: "approve"; repository: string; file: string; itemId: string; digest: string }
  | { type: "start"; job: number }
  | { type: "stop"; job: number }
  | { type: "pause"; repository: string }
  | { type: "resume"; repository: string }
  | { type: "stopAll" }
  | { type: "resumeAll" };
export type RunnerControlReply = { type: "done" } | RunnerRefused;
export interface AuditRecord { id: number; at: number; action: string; job: number | null; repository: string | null; state: string | null; reason: string | null }
export type RunnerAudit = { type: "audit"; entries: AuditRecord[]; truncated: boolean } | RunnerRefused;

export type PullCheckState = "passed" | "failed" | "pending" | "skipped";
export type PullFlagKind = "check-file" | "removed-test-file" | "removed-test" | "skipped-test";
export interface PullView {
  state: "open" | "draft" | "merged" | "closed" | "unknown";
  checks: { name: string; state: PullCheckState }[]; checksNote: string | null;
  flags: { kind: PullFlagKind; path: string }[]; filesNote: string | null;
}

/** The Toolchain tab's report. The window alone gets it; no other output carries it. */
export interface ToolchainTool { name: string; kind: "mcp" | "app" | "language"; status: "found" | "missing" | "unknown"; detected: boolean; declared: boolean; language: string | null; file: string | null; makes: string | null; folder: number | null; branches: string[] }
export interface ToolchainWork { who: number; commits: number; involvedOnly: boolean; folders: number[]; other: boolean }
export interface ToolchainTarget { branch: string; pr: number | null; title: string | null; url: string | null; state: "open" | "merged" | "branch"; work: ToolchainWork[]; folders: number[]; needs: number[] }
export interface ToolchainReport {
  tools: ToolchainTool[]; folders: { path: string; makes: string | null; files: number | null }[];
  who: { agent: AgentName | null; author: number | null; commits: number }[]; targets: ToolchainTarget[];
  more: number; warnings: string[]; github: string;
}

/** The Landed tab: what reached the default branch. The window alone gets it; no other output carries it. */
export type LandedGithub = "ok" | "partial" | "off" | "noRemote" | "noGh" | "notSignedIn" | "rateLimited" | "unreadable";
/** `direct`: straight to the default branch. `otherBranch`: a pull request merged into `base`, which reached the default branch without one. */
export interface LandedHow { kind: "pull" | "direct" | "otherBranch" | "unknown"; number: number | null; /** Repository text. */ base: string | null }
export type LandedReviewState = "approved" | "changesRequested" | "commented" | "none" | "unknown";
export interface LandedReview { people: LandedReviewState; bots: LandedReviewState; peopleEarlier?: boolean; botsEarlier?: boolean; }
export interface LandedItem { itemId: string; rowId: string | null; /** Repository text. */ text: string; state: State; by: "id" | "pull" }
/** `flags[].path` is repository text. Only `checked` with no flags means nothing risky was seen. */
export interface LandedFiles { state: "checked" | "partial" | "notChecked"; flags: { kind: PullFlagKind; path: string }[]; note: string | null }
export type LandedAttention = "straight" | "checksFailed" | "checksCancelled" | "failedAfterMerge" | "noChecks" | "riskyFiles";
export type LandedChecks = "passed" | "failed" | "cancelled" | "pending" | "none" | "unknown";
export interface LandedRow {
  sha: string; url: string | null; /** Repository text. */ title: string; /** Seconds since the Unix epoch. */ when: number | null;
  commits: number; how: LandedHow; /** Empty means unknown, never "a person". */ agents: Attribution[];
  bot: "dependabot" | "renovate" | "other" | null;
  mergedBy: "same" | "another" | "unknown" | "notApplicable";
  /** For a pull request, at the head that was merged. `cancelled`: nothing failed, but not passed either. */ checks: LandedChecks;
  /** A check failed on the commit that reached the default branch, though not on the pull request. */ failedAfterMerge: boolean;
  /** Checks on that commit were only cancelled. A fact, not a fault. */ cancelledAfterMerge: boolean;
  review: LandedReview; items: LandedItem[]; files: LandedFiles; attention: LandedAttention[];
}
export interface Landed {
  github: LandedGithub; /** Fixed words from the app, safe to show. */ notes: string[]; /** Repository text. */ defaultBranch: string | null;
  visibility: Visibility; rows: LandedRow[]; /** Pass as `from` for the next, older page; null when there is none. */ older: string | null;
  /** Set in the window only: older pages were added under the newest one. */ olderKept?: boolean;
  /** Set in the window only: why the last "Load older changes" added nothing. */ olderNotes?: string[];
  /** False when the project has no work items to match, so no row counts as "without a linked item". */ itemsChecked: boolean;
  /** How saving this page to the permanent record went. Desktop app and mock data only. */ record?: RecordStatus | null;
}
/** The row's files, and why they were not added to the record. */
export interface LandedRowFiles extends LandedFiles { recordWarning?: string | null }

/** The permanent record on this computer: append-only, one file per project, not tamper-proof. The app never deletes it. */
export interface RecordStatus {
  /** Where it is kept. */ file: string; changes: number; approvals: number; /** Sessions started from the app. */ launches?: number;
  /** When the first line was written, ISO 8601 UTC. */ since: string | null;
  damaged: number; /** The first 20 damaged line numbers. */ damagedLines: number[];
  unknownKinds: number; truncated: boolean; /** Why something was not saved or read. */ warning: string | null;
}
/** Where `id` is a row id (`Q54`) or `#` and the hash of the row's text. */
export interface RecordItem { id: string; by: "id" | "pull" }
export interface RecordCorrection { at: string; /** By field name of RecordChange. Titles in it are repository text. */ changes: Record<string, { old: unknown; new: unknown }> }
export interface RecordChange {
  kind: "change"; recordedAt: string; sha: string; also: string[];
  /** Repository text. */ title: string; /** Seconds since the Unix epoch. */ when: number | null; commits: number;
  how: LandedHow; agents: { agent: AgentName; role: string; confidence: string }[]; bot: LandedRow["bot"];
  mergedBy: LandedRow["mergedBy"]; checks: LandedChecks;
  /** null: could not be told. */ failedAfterMerge: boolean | null; cancelledAfterMerge: boolean | null;
  /** The merged commit's checks while their result is open. */ afterOpen?: "pending" | "unknown" | null;
  reviewPeople: LandedReviewState; reviewBots: LandedReviewState; items: RecordItem[];
  /** Flag kinds and how many files have each; no file names. null: not checked. */
  files: { state: "checked" | "partial"; flags: Partial<Record<PullFlagKind, number>> } | null;
  /** Sessions of the app that its pull request names. Anyone can type them. */ runs?: string[];
  /** Later seen as part of the change with this commit id. */ partOf: string | null;
  attention: LandedAttention[]; corrections: RecordCorrection[];
  /** Spot checks, oldest first; the last one stands. */ verdicts?: SpotVerdict[];
}
/** What the owner said about a change. The note is private text. */
export interface SpotVerdict { at: string; sha: string; verdict: "pass" | "fail"; note: string; rate: number; why: string; flags: string[]; unknown: string[] }
export type SpotFlag = Exclude<LandedAttention, "riskyFiles"> | PullFlagKind;
export type SpotUnknown = "how" | "checks" | "checksPending" | "files" | "filesPartial" | "after" | "afterPending";
export interface SpotPick {
  change: Omit<RecordChange, "kind">; /** `regrouped`: commits of it were checked before all of it was known. `decided`: has a verdict and would not be picked now. */
  why: "flagged" | "unclear" | "sample" | "regrouped" | "decided";
  rate: number; flags: SpotFlag[]; /** What is not known that could have been a flag. */ unknown: SpotUnknown[]; waiting: boolean; url: string | null;
}
export interface SpotReview {
  on: boolean; /** Percent of the unflagged changes. */ rate: number; since: string | null;
  /** Earlier changes were asked for too, from then on. Seconds since the Unix epoch, like `lastLanded`. */ from: number | null; lastLanded: number | null;
  /** Newest first. */ queue: SpotPick[]; /** The newest 100 with a verdict. */ done: SpotPick[]; passed: number; failed: number; notPicked: number;
  /** Periods no read covered, in seconds since the Unix epoch. */ unread: { from: number; to: number }[]; status: RecordStatus;
}
export interface RecordApproval {
  kind: "approval"; runId: string; approvedAt: string; items: { id: string; hash: string }[]; held: number;
  limits: { perItemMinutes: number | null; runMinutes: number | null; perItemTokens: number | null; runTokens: number | null };
  imported: boolean;
}
export interface RecordPage { status: RecordStatus; /** Newest first. */ entries: (RecordChange | RecordApproval)[]; total: number; /** Offset of the next, older page. */ next: number | null }
/** A landed change of a session. `named`: its pull request has the session's line; otherwise it is inferred from an item. */
export interface TiedChange { sha: string; /** Repository text. */ title: string; number: number | null; when: number | null; named: boolean }
export interface LaunchedSession {
  at: string; id: string; from: "run" | "item" | "worktree" | "project"; tool: string | null;
  result: "started" | "notStarted" | "copied" | "failed"; promptSha256: string | null; handoffSha256: string | null;
  baseCommit: string | null; /** Repository text. */ branch: string | null; sessionId: string | null; /** Holds the folder's name. */ runId: string | null;
  items: string[]; changes: TiedChange[];
}
export interface LaunchPage { status: RecordStatus; /** Newest first. */ sessions: LaunchedSession[]; total: number; next: number | null; /** Landed changes naming a session that is not in the record. */ strangers: number }
/** The days of an audit export in the owner's time zone; make it with `auditRange`. */
export interface AuditRange { fromDay: string | null; toDay: string | null; fromSecs: number | null; toSecs: number | null; timeZone: string }
/** Amounts for a status report, as the group shows them. */
export interface StatusMoney { spend: number | null; budget: number | null; projects: number }
export interface StatusAsked { group: string | null; range: AuditRange; missing: number; money: StatusMoney | null }
export interface StatusReported { path: string; projects: number; /** Projects whose text was left out. */ withheld: number }
export interface AuditExport { path: string; changes: number; approvals: number; gaps: number; damaged: number; /** Titles were left out. */ redacted: boolean }
