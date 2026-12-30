import type { Compared } from "./compare";
import type { McpSetup } from "./mcpSetup";
import type { OtherTool } from "./otherTools";
import type { JobLimits, LimitsView } from "./runnerLimits";
import type { Guardrails } from "./guardrails";
import type { AiDrafts } from "./aiDrafts";
import type { ChatReply } from "./chat";
import type { FeedbackPage, Issues } from "./feedback";
import type { Proposal } from "./proposals";
import type { Need } from "./readiness";
import type { About, Created, Draft, Folder } from "./newProject";
import type { Survey, SurveySuggestions, WaitingAnswer } from "./survey";
import type { AddItemsInfo, Change, Edit, ItemRow, NotForWords, SavedEdit, Words } from "./editItems";
import type { Moved } from "./briefing";
import { LEAD_OFF, type Lead, type LeadAsked, type LeadChange, type LeadPreview, type LeadStatus, NO_STATUS } from "./programLead";
import type { Ask } from "./cache";
import type { BriefPage } from "./brief";
import type { Discovery } from "./discovery";
import type { Quality } from "./quality";
import type { Rollback } from "./release";
import type { OperatePage } from "./operate";
import type { LookBackPage } from "./lookBack";
import type { Review, Screens } from "./designReview";
import type { Marks, On, Verdict } from "./tryIt";
import type { Results } from "./goals";
import type { NoteItem, NoteKind, NotesPage } from "./guidance";
import type { Given, Graph } from "./graph";
import type { SavedSettings, Snapshot, WatchEvent } from "./watch";
import type { Fetched } from "./cloud";
import type { Incoming } from "./update";
import type { ApprovedItem, Approved, CostFigure, OnHold, PriceTable, Programme, UsageFolders, UsageTotals, Found, HeldItem, Item, WorktreeEvidenceRow, Launched, Ledger, Limits, Project, LinkReport, RemoteRead, RunRecord, WorktreeList, CleanupView, CleanupRequest, CleanupOutcome, RepoActivity, Timeline, RunnerLive, RunnerAudit, RunnerCandidates, RunnerControl, RunnerControlReply, PullView, ToolchainReport, Landed, LandedRowFiles, RecordPage, AuditRange, AuditExport, StatusAsked, StatusReported, SpotReview, LaunchPage } from "./types";

export const isDesktop = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

async function invoke<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  const { invoke } = await import("@tauri-apps/api/core");
  return invoke<T>(cmd, args);
}

// Outside Tauri (plain `pnpm run dev`) read a JSON dump made by `pnpm run mock`, so the UI can be
// developed and screenshotted in a browser without the desktop shell.
let mockCache: Promise<Project[]> | null = null;
const mock = () => (mockCache ??= fetch("/mock/projects.json").then((r) => {
  if (!r.ok) throw new Error("no mock data: run `pnpm run mock`");
  return r.json() as Promise<Project[]>;
}));

/** Every start is recorded, also one that failed: the list of sessions follows. */
const started = <T,>(p: Promise<T>): Promise<T> => p.finally(() => window.dispatchEvent(new Event("pe-launched")));

const needsDesktop = (what: string) => Promise.reject(new Error(`${what} needs the desktop app (pnpm run tauri dev)`));

export interface ClearedCosts { records: number; priceVersions: number; programmeBudgets: number; exposureProjects: number; exports: number }

export const api = {
  /** Desktop only: the browser has no `runner.json`. */
  runnerLimits: () => invoke<LimitsView>("runner_limits_cmd"),
  setRunnerLimits: (seen: JobLimits, limits: JobLimits) => invoke<LimitsView>("set_runner_limits_cmd", { seen, limits }),
  sessionGuard: (project: string) => invoke<{ on: boolean; preview: string }>("session_guard_cmd", { project }),
  setSessionGuard: (project: string, on: boolean) => invoke<void>("set_session_guard_cmd", { project, on }),
  runnerOn: () => invoke<boolean>("runner_on_cmd"),
  /** Desktop only: coding agents other than Claude Code running in the project's folders. */
  otherTools: (project: string) => invoke<OtherTool[]>("other_tools_cmd", { project }),
  /** The command that adds the MCP server to a tool, to copy. Runs and writes nothing. */
  mcpSetup: (project: string, tool: string, useGh: boolean): Promise<McpSetup> => (isDesktop ? invoke<McpSetup>("mcp_setup_cmd", { project, tool, useGh }) : needsDesktop("The command to connect a tool")),
  homeDir: () => (isDesktop ? invoke<string>("home_dir") : Promise.resolve("~")),
  /** The sample data, in a browser only: the desktop app's projects come from its watcher. */
  discover: (): Promise<Found[]> => mock().then((ps) => ps.map((p) => ({ path: p.path, name: p.name, git: p.git, githubDir: p.githubDir, viaWorktree: false }))),
  scan: (path: string): Promise<Project> => mock().then((ps) => ps.find((p) => p.path === path) ?? Promise.reject(new Error("not in mock data"))),
  settings: () => invoke<SavedSettings>("settings_cmd"),
  /** Watch this folder and keep the choice; the same again reads everything again. Resolves to why it could not be kept. */
  /** `byItself`: nobody clicked, so a pause holds it back. */
  watch: (root: string, useGh: boolean, byItself = false) => invoke<string | null>("watch_cmd", { root, useGh, byItself }),
  /** The number on Home, for the icon in the menu bar or tray. */
  needs: (count: number, whole: boolean): Promise<void> => (isDesktop ? invoke<void>("needs_cmd", { count, whole }) : Promise.resolve()),
  /** Resolves to why it could not be saved for next time. */
  pause: (on: boolean) => invoke<string | null>("pause_cmd", { on }),
  watchSnapshot: () => invoke<Snapshot>("watch_snapshot_cmd"),
  /** Read one project again, and resolve when what was read has been sent. */
  watchRefresh: (path: string) => invoke<void>("watch_refresh_cmd", { path }),
  /** The project whose page is open is looked at most often. */
  watchScreen: (path: string | null): Promise<void> => (isDesktop ? invoke<void>("watch_screen_cmd", { path }) : Promise.resolve()),
  onWatch: async (f: (e: WatchEvent) => void): Promise<() => void> => {
    const { listen } = await import("@tauri-apps/api/event");
    return listen<WatchEvent>("watch", (e) => f(e.payload));
  },
  /** The window was hidden (false) or shown again. */
  onShown: async (f: (on: boolean) => void): Promise<() => void> => {
    if (!isDesktop) return () => {};
    const { listen } = await import("@tauri-apps/api/event");
    return listen<boolean>("shown", (e) => f(e.payload));
  },
  openInVscode: (project: string, file?: string, line?: number): Promise<string> =>
    isDesktop ? invoke<string>("open_in_vscode", { project, file: file ?? null, line: line ?? null }) : needsDesktop("Open in VS Code"),
  /** The owner's guidance notes for a project, and whether agents get their text. */
  notes: (project: string, useGh: boolean): Promise<NotesPage> => (isDesktop ? invoke<NotesPage>("notes_cmd", { project, useGh }) : needsDesktop("Notes")),
  addNote: (project: string, kind: NoteKind, text: string, item: NoteItem | null): Promise<void> => (isDesktop ? invoke<void>("add_note_cmd", { project, kind, text, item }) : needsDesktop("Writing a note")),
  doneNote: (project: string, id: string): Promise<void> => (isDesktop ? invoke<void>("done_note_cmd", { project, id }) : needsDesktop("Finishing a note")),
  deleteNote: (project: string, id: string): Promise<void> => (isDesktop ? invoke<void>("delete_note_cmd", { project, id }) : needsDesktop("Deleting a note")),
  /** The project brief with its text, and whether agents get it. */
  brief: (project: Project, useGh: boolean): Promise<BriefPage> => (isDesktop ? invoke<BriefPage>("brief_cmd", { project, useGh }) : needsDesktop("The project brief")),
  /** The Discovery page, read from the project's `DISCOVERY.md`. */
  discovery: (project: string): Promise<Discovery> => (isDesktop ? invoke<Discovery>("discovery_cmd", { project }) : needsDesktop("The Discovery page")),
  /** The checks for the project's kind of app, and what its `QUALITY.md` says is done. */
  quality: (project: Project): Promise<Quality> => (isDesktop ? invoke<Quality>("quality_cmd", { project }) : needsDesktop("The Quality bar page")),
  /** How to roll back, as the project's `ROLLBACK.md` says it. */
  rollback: (project: string): Promise<Rollback> => (isDesktop ? invoke<Rollback>("rollback_cmd", { project }) : needsDesktop("The rollback file")),
  /** The user flows and which changes have screens, without the images. */
  designReview: (project: Project): Promise<Review> => (isDesktop ? invoke<Review>("design_review_cmd", { project }) : needsDesktop("The Design review page")),
  /** The screens of one change, with their images. */
  screens: (project: Project, item: string): Promise<Screens> => (isDesktop ? invoke<Screens>("screens_cmd", { project, item }) : needsDesktop("The screens")),
  /** `digest`: of the screens as they were shown. Refused when they are others by now. */
  approveScreens: (project: Project, item: string, digest: string): Promise<void> => (isDesktop ? invoke<void>("approve_screens_cmd", { project, item, digest }) : needsDesktop("Approving screens")),
  withdrawScreens: (project: Project, item: string): Promise<void> => (isDesktop ? invoke<void>("withdraw_screens_cmd", { project, item }) : needsDesktop("Withdrawing an approval")),
  /** What the owner said after trying the checks of this project. */
  tried: (project: Project): Promise<Marks> => (isDesktop ? invoke<Marks>("tried_cmd", { project }) : needsDesktop("Your marks")),
  /** `project`: as it was shown, so that the mark is for the words on the page. `result`: null takes the mark back. */
  markTried: (project: Project, on: On, id: string, result: Verdict | null): Promise<void> => (isDesktop ? invoke<void>("mark_tried_cmd", { project, on, id, result }) : needsDesktop("Marking a check")),
  /** The values the owner measured for the goals. Window only, like the two below. */
  goalResults: (project: Project): Promise<Results> => (isDesktop ? invoke<Results>("goal_results_cmd", { project }) : needsDesktop("Your values")),
  /** `project`: as it was shown, so that the value is for the check on the page. */
  recordGoalResult: (project: Project, id: string, value: string): Promise<void> => (isDesktop ? invoke<void>("record_goal_result_cmd", { project, id, value }) : needsDesktop("Recording a value")),
  takeBackGoalResult: (project: Project, id: string, seq: number): Promise<void> => (isDesktop ? invoke<void>("take_back_goal_result_cmd", { project, id, seq }) : needsDesktop("Taking a value back")),
  /** The Operate checklist. Window only, like the three below. */
  operate: (project: Project): Promise<OperatePage> => (isDesktop ? invoke<OperatePage>("operate_cmd", { project }) : needsDesktop("The Operate page")),
  setOperate: (project: Project, on: boolean): Promise<void> => (isDesktop ? invoke<void>("set_operate_cmd", { project, on }) : needsDesktop("Turning the checklist on")),
  markOperate: (project: Project, id: string, note: string): Promise<void> => (isDesktop ? invoke<void>("mark_operate_cmd", { project, id, note }) : needsDesktop("Marking a line")),
  takeBackOperate: (project: Project, id: string, seq: number): Promise<void> => (isDesktop ? invoke<void>("take_back_operate_cmd", { project, id, seq }) : needsDesktop("Taking a mark back")),
  /** The lessons of finished milestones. Window only, like the two below. */
  lookBack: (project: Project): Promise<LookBackPage> => (isDesktop ? invoke<LookBackPage>("look_back_cmd", { project }) : needsDesktop("The Look back page")),
  addLesson: (project: Project, milestone: string, lesson: string): Promise<void> => (isDesktop ? invoke<void>("add_lesson_cmd", { project, milestone, lesson }) : needsDesktop("Writing a lesson")),
  takeBackLesson: (project: Project, seq: number): Promise<void> => (isDesktop ? invoke<void>("take_back_lesson_cmd", { project, seq }) : needsDesktop("Taking a lesson back")),
  /** The feedback the owner pasted, and the goals an item can be marked with. Window only, like the three below. */
  feedback: (project: string): Promise<FeedbackPage> => (isDesktop ? invoke<FeedbackPage>("feedback_cmd", { project }) : needsDesktop("The Feedback page")),
  /** The open GitHub issues, asked for now. Only for the Feedback page. */
  feedbackIssues: (project: string, useGh: boolean): Promise<Issues> => (isDesktop ? invoke<Issues>("feedback_issues_cmd", { project, useGh }) : needsDesktop("The Feedback page")),
  addFeedback: (project: string, text: string): Promise<void> => (isDesktop ? invoke<void>("add_feedback_cmd", { project, text }) : needsDesktop("Pasting feedback")),
  removeFeedback: (project: string, id: string): Promise<void> => (isDesktop ? invoke<void>("remove_feedback_cmd", { project, id }) : needsDesktop("Removing feedback")),
  /** What `openInClaude` and `openWorktreeInClaude` would give the tool for this prompt, and what to copy instead. Starts nothing. */
  previewPrompt: (project: string, prompt: string, useGh: boolean, check?: string): Promise<{ prompt: string; copied: string }> =>
    isDesktop ? invoke<{ prompt: string; copied: string }>("preview_prompt_cmd", { project, prompt, check: check ?? null, useGh }) : needsDesktop("The preview"),
  /** The app adds the project brief to `prompt`, and `check`, the acceptance check of the item, where that may leave. `item`: the row the prompt is about, as `recordId` names it. */
  openInClaude: (project: string, prompt: string, tool: string, useGh: boolean, item: string | null = null, check?: string): Promise<Launched> =>
    isDesktop ? started(invoke<Launched>("open_in_claude", { project, prompt, check: check ?? null, item, tool, useGh })) : needsDesktop("Open in the AI tool"),
  /** Worktrees of an opened project, linked to its PRs and items. The live check runs only when asked for. */
  worktrees: (project: Project, checkLive: boolean): Promise<WorktreeList> =>
    isDesktop ? invoke<WorktreeList>("worktrees_cmd", { project, checkLive }) : Promise.resolve({ worktrees: project.worktreeDetail ?? [], liveError: "needs the desktop app", queue: project.queue }),
  /** Evidence verdicts for a project's linked worktrees, for the org view. Desktop only; elsewhere there is none to show. */
  worktreeEvidence: (project: string): Promise<WorktreeEvidenceRow[]> =>
    isDesktop ? invoke<WorktreeEvidenceRow[]>("worktree_evidence_cmd", { project }) : Promise.resolve([]),
  openWorktreeInVscode: (project: string, worktree: string): Promise<string> =>
    isDesktop ? invoke<string>("open_worktree_in_vscode", { project, worktree }) : needsDesktop("Open in VS Code"),
  openWorktreeInClaude: (project: string, worktree: string, prompt: string, tool: string, useGh: boolean, item: string | null = null, check?: string): Promise<Launched> =>
    isDesktop ? started(invoke<Launched>("open_worktree_in_claude", { project, worktree, prompt, check: check ?? null, item, tool, useGh })) : needsDesktop("Open in the AI tool"),
  /** Fetch the branches of a project's GitHub repository. For the Fetch and Pull buttons alone: nothing may call it by itself. */
  fetchProject: (project: string): Promise<Fetched> => (isDesktop ? invoke<Fetched>("fetch_cmd", { project }) : needsDesktop("Fetching")),
  updateLook: (project: string): Promise<Incoming> => (isDesktop ? invoke<Incoming>("update_look_cmd", { project }) : needsDesktop("Updating")),
  updateApply: (project: string, shown: Incoming): Promise<number> => (isDesktop ? invoke<number>("update_apply_cmd", { project, shown }) : needsDesktop("Updating")),
  /** Cleanup candidates for an opened project, and whether the owner turned cleanup on for it. Read-only. */
  cleanupPlan: (project: string, useGh: boolean): Promise<CleanupView> =>
    isDesktop ? invoke<CleanupView>("cleanup_plan_cmd", { project, useGh }) : needsDesktop("Cleanup"),
  setCleanupEnabled: (project: string, on: boolean): Promise<void> =>
    isDesktop ? invoke<void>("set_cleanup_enabled_cmd", { project, on }) : needsDesktop("Cleanup"),
  /** The only call that writes to a repository. The app re-checks every request against a fresh snapshot. */
  cleanupRun: (project: string, useGh: boolean, actions: CleanupRequest[]): Promise<CleanupOutcome[]> =>
    isDesktop ? invoke<CleanupOutcome[]>("cleanup_run_cmd", { project, useGh, actions }) : needsDesktop("Cleanup"),
  /** List the sessions and the runner's jobs again, and resolve when that has been sent. */
  watchWork: (): Promise<void> => (isDesktop ? invoke<void>("watch_work_cmd") : needsDesktop("The sessions list")),
  approveRun: (project: string, items: ApprovedItem[], onHold: HeldItem[], limits: Limits, leadPrompt: string | null, start: boolean, shareMoney: boolean, tool: string, useGh: boolean): Promise<Approved> =>
    isDesktop ? started(invoke<Approved>("approve_run", { project, items, onHold, limits, leadPrompt, start, shareMoney, tool, useGh })) : needsDesktop("Approving a run"),
  /** Exactly what a session would be given for this approval. Writes and starts nothing. */
  previewHandoff: (project: string, items: ApprovedItem[], onHold: HeldItem[], limits: Limits, leadPrompt: string | null, shareMoney: boolean, useGh: boolean): Promise<{ handoff: string; prompt: string }> =>
    isDesktop ? invoke<{ handoff: string; prompt: string }>("preview_handoff_cmd", { project, items, onHold, limits, leadPrompt, shareMoney, useGh }) : needsDesktop("The instructions preview"),
  /** Projects whose cost figures may appear in MCP and CLI output. */
  costExposure: (): Promise<string[]> => (isDesktop ? invoke<string[]>("cost_exposure_cmd") : Promise.resolve([])),
  setCostExposure: (project: string, on: boolean): Promise<void> => (isDesktop ? invoke<void>("set_cost_exposure_cmd", { project, on }) : needsDesktop("This setting")),
  /** Projects whose private item text may appear in MCP, command-line and export output. */
  sharePrivate: (): Promise<string[]> => (isDesktop ? invoke<string[]>("share_private_cmd") : Promise.resolve([])),
  setSharePrivate: (project: string, on: boolean): Promise<void> => (isDesktop ? invoke<void>("set_share_private_cmd", { project, on }) : needsDesktop("This setting")),
  /** The folder reports are written to. */
  exportsDir: (): Promise<string> => (isDesktop ? invoke<string>("exports_dir_cmd") : needsDesktop("Exporting")),
  /** Write an unencrypted CSV or Markdown report and resolve to its full path. */
  exportReport: (project: string, path: string, format: "csv" | "markdown", budget: number | null, includeCost: boolean, useGh: boolean): Promise<string> =>
    isDesktop ? invoke<string>("export_report_cmd", { project, path, format, budget, includeCost, useGh }) : needsDesktop("Exporting"),
  appendAdopterSnippet: (project: string): Promise<string> => (isDesktop ? invoke<string>("append_adopter_snippet", { project }) : needsDesktop("Adding to AGENTS.md")),
  hermesFile: (project: string): Promise<string | null> => (isDesktop ? invoke<string | null>("hermes_file", { project }) : Promise.resolve(null)),
  manifestStarter: (project: string, useGh: boolean): Promise<string> => (isDesktop ? invoke<string>("manifest_starter_cmd", { project, useGh }) : needsDesktop("Drafting the project file")),
  createStarterLead: (project: string): Promise<string> => (isDesktop ? invoke<string>("create_starter_lead", { project }) : needsDesktop("Creating the starter prompt")),
  latestRun: (project: string): Promise<RunRecord | null> => (isDesktop ? invoke<RunRecord | null>("latest_run", { project }) : Promise.resolve(null)),
  /** Set the planned and/or actual cost on a run record. A null leaves that figure as it was. */
  setRunCost: (runId: string, planned: CostFigure | null, actual: CostFigure | null): Promise<RunRecord> =>
    isDesktop ? invoke<RunRecord>("set_run_cost_cmd", { runId, planned, actual }) : needsDesktop("Saving a cost"),
  /** The exact folders a usage-log reader would open for this project. Reads nothing. */
  usageFolders: (project: string, tool: string): Promise<UsageFolders> => (isDesktop ? invoke<UsageFolders>("usage_folders_cmd", { project, tool }) : needsDesktop("Usage logs")),
  /** Token usage a tool recorded for the project from an ISO time to an optional end ISO time. Only the numbers and the names of the models come back. */
  readUsage: (project: string, tool: string, since: string, until?: string): Promise<UsageTotals> => (isDesktop ? invoke<UsageTotals>("read_usage_cmd", { project, tool, since, until: until ?? null }) : needsDesktop("Usage logs")),
  /** The model of a running session's last answer, from its usage log. Null when the log names none. */
  sessionModel: (project: string, tool: string, pid: number): Promise<string | null> => (isDesktop ? invoke<string | null>("session_model_cmd", { project, tool, pid }) : needsDesktop("Usage logs")),
  /** Every price-table version, oldest first. */
  priceHistory: (): Promise<PriceTable[]> => (isDesktop ? invoke<PriceTable[]>("price_history_cmd") : Promise.resolve([])),
  addPriceVersion: (perMillionTokens: number, perHour: number, classes: { perMillionInput?: number | null; perMillionOutput?: number | null; perMillionCacheCreation?: number | null; perMillionCacheRead?: number | null } = {}): Promise<PriceTable> =>
    isDesktop ? invoke<PriceTable>("add_price_version_cmd", { perMillionTokens, perHour, ...classes }) : needsDesktop("Saving prices"),
  /** Every programme: a named set of projects with an optional shared budget. */
  programmes: (): Promise<Programme[]> => (isDesktop ? invoke<Programme[]>("programmes_cmd") : Promise.resolve([])),
  saveProgrammes: (programmes: Programme[]): Promise<Programme[]> => (isDesktop ? invoke<Programme[]>("save_programmes_cmd", { programmes }) : needsDesktop("Saving project groups")),
  /** Queue holds from `depends on <project>: <item>` rules. Reads nothing. */
  crossHolds: (project: Project, others: Project[]): Promise<OnHold[]> => (isDesktop ? invoke<OnHold[]>("cross_holds_cmd", { project, others }) : Promise.resolve([])),
  /** Where the work of each of these projects stands, from what the window already has. A plain browser reads /mock/graph.json, keyed by project path. */
  graphs: (given: Given[]): Promise<Graph[]> =>
    isDesktop
      ? invoke<Graph[]>("graphs_cmd", { given })
      : fetch("/mock/graph.json")
          .then((r) => (r.ok ? (r.json() as Promise<Record<string, Graph>>) : Promise.reject(new Error("no mock graph data"))))
          .then((all) => given.map((g) => all[g.project.path] ?? { pieces: [], held: 0, oldBranches: 0 })),
  /** Orgs opted in to reading repositories that are not checked out. Off for every org until the person turns it on. */
  remoteOrgs: (): Promise<string[]> => (isDesktop ? invoke<string[]>("remote_orgs_cmd") : Promise.resolve([])),
  setRemoteOrg: (org: string, on: boolean): Promise<string[]> => (isDesktop ? invoke<string[]>("set_remote_org_cmd", { org, on }) : needsDesktop("This setting")),
  /** Manifests and trackers of linked repositories that are not on disk, through fixed gh queries. Empty unless gh is on and the org opted in. */
  remoteProjects: (projects: Project[], useGh: boolean): Promise<RemoteRead> =>
    isDesktop ? invoke<RemoteRead>("remote_projects_cmd", { projects, useGh }) : Promise.resolve({ projects: [], skipped: [], unreadable: [] }),
  /** Declared and inferred links between the given projects, with the link-rule warnings. Reads nothing in a plain browser. */
  orgLinks: (projects: Project[]): Promise<LinkReport> => (isDesktop ? invoke<LinkReport>("org_links_cmd", { projects }) : Promise.resolve({ links: [], warnings: [] })),
  /** Which coding agent works where in one project. Read-only. A plain browser reads /mock/agents.json, keyed by project path. */
  agentActivity: (project: Project, useGh: boolean, ask: Ask): Promise<RepoActivity & { readAt?: number }> =>
    isDesktop
      ? invoke<RepoActivity & { readAt?: number }>("agent_activity_cmd", { project, useGh, ...ask })
      : fetch("/mock/agents.json")
          .then((r) => (r.ok ? (r.json() as Promise<Record<string, RepoActivity>>) : Promise.reject(new Error("no mock agent data"))))
          .then((m) => m[project.path] ?? Promise.reject(new Error("Agent activity needs the desktop app (pnpm run tauri dev)"))),
  /** Progress over time with the agent and lead time per finished item. Read-only. A plain browser reads /mock/timeline.json, keyed by project path. */
  timeline: (project: Project, useGh: boolean, ask: Ask): Promise<Timeline & { readAt?: number }> =>
    isDesktop
      ? invoke<Timeline & { readAt?: number }>("timeline_cmd", { project, useGh, ...ask })
      : fetch("/mock/timeline.json")
          .then((r) => (r.ok ? (r.json() as Promise<Record<string, Timeline>>) : Promise.reject(new Error("no mock timeline data"))))
          .then((m) => m[project.path] ?? Promise.reject(new Error("The timeline needs the desktop app (pnpm run tauri dev)"))),
  /** Tools, asset folders, branches and pull requests of one project. Read-only. A plain browser reads /mock/toolchain.json, keyed by project path. */
  toolchain: (project: Project, useGh: boolean, ask: Ask): Promise<ToolchainReport & { readAt?: number }> =>
    isDesktop
      ? invoke<ToolchainReport & { readAt?: number }>("toolchain_cmd", { project, useGh, ...ask })
      : fetch("/mock/toolchain.json")
          .then((r) => (r.ok ? (r.json() as Promise<Record<string, ToolchainReport>>) : Promise.reject(new Error("no mock toolchain data"))))
          .then((m) => m[project.path] ?? Promise.reject(new Error("The toolchain needs the desktop app (pnpm run tauri dev)"))),
  /** What the project should have before new work starts, with GitHub's part. Read-only. A plain browser has only what the scan found. */
  readiness: (project: Project, useGh: boolean): Promise<{ needs: Need[]; github: Guardrails["github"] | null }> =>
    isDesktop ? invoke("readiness_cmd", { project, useGh }) : Promise.resolve({ needs: project.readiness ?? [], github: null }),
  /** What the owner answered about the project, from its record. A plain browser starts without answers. */
  survey: (project: Project): Promise<Survey> =>
    isDesktop ? invoke<Survey>("survey_cmd", { project }) : Promise.resolve({ accepted: null, answers: {}, aside: {} }),
  acceptSurvey: (project: Project): Promise<Survey> =>
    isDesktop ? invoke<Survey>("accept_survey_cmd", { project }) : needsDesktop("Answering the questions"),
  /** Exactly one of `choice` and `text`; `names` with a choice that asks for them. `suggested`: saved as an AI tool had suggested it. */
  answerSurvey: (project: Project, question: string, choice: string | null, text: string | null, names: string[], suggested: boolean): Promise<Survey> =>
    isDesktop ? invoke<Survey>("answer_survey_cmd", { project, question, choice, text, names, suggested }) : needsDesktop("Saving an answer"),
  /** Look at a folder the owner chose for a new project. Read-only, like the preview after it. */
  newProjectFolder: (path: string): Promise<Folder> => (isDesktop ? invoke<Folder>("new_project_folder_cmd", { path }) : needsDesktop("A new project")),
  /** What connected AI tools drafted. A plain browser reads /mock/ai-drafts.json. Window only. */
  aiDrafts: (): Promise<AiDrafts> =>
    isDesktop ? invoke<AiDrafts>("ai_drafts_cmd") : fetch("/mock/ai-drafts.json").then((r) => r.json()).catch(() => ({ on: false, drafts: [], propose: false, proposed: [], error: null })),
  allowAiDrafts: (on: boolean): Promise<AiDrafts> => (isDesktop ? invoke<AiDrafts>("allow_ai_drafts_cmd", { on }) : needsDesktop("This switch")),
  allowProposals: (on: boolean): Promise<AiDrafts> => (isDesktop ? invoke<AiDrafts>("allow_proposals_cmd", { on }) : needsDesktop("This switch")),
  /** Decisions and risks that AI tools proposed for a project. Window only. */
  proposals: (project: string): Promise<Proposal[]> => (isDesktop ? invoke<Proposal[]>("proposals_cmd", { project }) : Promise.resolve([])),
  discardProposal: (id: string): Promise<void> => (isDesktop ? invoke<void>("discard_proposal_cmd", { id }) : needsDesktop("Discarding a proposal")),
  removeAiDraft: (id: string): Promise<AiDrafts> => (isDesktop ? invoke<AiDrafts>("remove_ai_draft_cmd", { id }) : needsDesktop("Deleting a draft")),
  linkAiDraft: (id: string, project: string): Promise<void> => (isDesktop ? invoke<void>("link_ai_draft_cmd", { id, project }) : needsDesktop("A new project")),
  /** Which files that the app can draft a project under way lacks. Read-only. */
  lackingFiles: (project: Project): Promise<string[]> => (isDesktop ? invoke<string[]>("lacking_files_cmd", { project }) : needsDesktop("Drafting files")),
  /** All files of a new project, or `only` those picked for one under way. */
  previewProjectFiles: (project: Project, about: About, only: string[] | null): Promise<Draft> =>
    isDesktop ? invoke<Draft>("preview_project_files_cmd", { project, about, only }) : needsDesktop("A new project"),
  /** Create the files of that preview. `shown` is its digest: when anything is another by now, nothing is written. */
  createProjectFiles: (project: Project, about: About, only: string[] | null, shown: string): Promise<Created> =>
    isDesktop ? invoke<Created>("create_project_files_cmd", { project, about, only, shown }) : needsDesktop("A new project"),
  /** Whether the app may change items in this project's tracker files. A plain browser never may. */
  editItems: (project: string): Promise<boolean> => (isDesktop ? invoke<boolean>("edit_items_cmd", { project }) : Promise.resolve(false)),
  setEditItems: (project: string, on: boolean): Promise<void> => (isDesktop ? invoke<void>("set_edit_items_cmd", { project, on }) : needsDesktop("Editing items")),
  /** What one item can be changed to. Read-only, like the four after it. */
  itemRow: (project: string, i: Pick<Item, "file" | "line" | "hash">): Promise<ItemRow> =>
    isDesktop ? invoke<ItemRow>("item_row_cmd", { project, file: i.file, line: i.line, hash: i.hash }) : needsDesktop("Editing items"),
  goalWords: (project: string, g: { file: string; line: number; id: string }): Promise<Words> =>
    isDesktop ? invoke<Words>("goal_words_cmd", { project, file: g.file, line: g.line, id: g.id }) : needsDesktop("Editing goals"),
  notForWords: (project: string): Promise<NotForWords> => (isDesktop ? invoke<NotForWords>("not_for_words_cmd", { project }) : needsDesktop("Editing the brief")),
  previewItemEdit: (project: string, edit: Edit): Promise<Change> => (isDesktop ? invoke<Change>("preview_item_edit_cmd", { project, edit }) : needsDesktop("Editing items")),
  addItems: (project: string, useGh: boolean): Promise<AddItemsInfo> => (isDesktop ? invoke<AddItemsInfo>("add_items_cmd", { project, useGh }) : needsDesktop("Adding items")),
  /** Save that preview into the project's file. `shown` is its digest: when the file is another by now, nothing is written. */
  saveItemEdit: (project: string, edit: Edit, shown: string, useGh: boolean): Promise<SavedEdit> =>
    isDesktop ? invoke<SavedEdit>("save_item_edit_cmd", { project, edit, shown, useGh }) : needsDesktop("Editing items"),
  surveySuggestions: (project: Project): Promise<SurveySuggestions> =>
    isDesktop ? invoke<SurveySuggestions>("survey_suggestions_cmd", { project }) : Promise.resolve({ on: false, waiting: [] }),
  allowSurveySuggestions: (on: boolean): Promise<void> => (isDesktop ? invoke<void>("allow_survey_suggestions_cmd", { on }) : needsDesktop("This switch")),
  confirmSurveySuggestions: (project: Project, shown: WaitingAnswer[]): Promise<Survey> =>
    isDesktop ? invoke<Survey>("confirm_survey_suggestions_cmd", { project, shown }) : needsDesktop("Confirming answers"),
  chatOn: (project: string): Promise<boolean> => (isDesktop ? invoke<boolean>("chat_on_cmd", { project }) : Promise.resolve(false)),
  allowChat: (project: string, on: boolean): Promise<void> => (isDesktop ? invoke<void>("allow_chat_cmd", { project, on }) : needsDesktop("This switch")),
  chatFacts: (project: Project): Promise<string> => (isDesktop ? invoke<string>("chat_facts_cmd", { project }) : needsDesktop("The chat")),
  chatList: (): Promise<string[]> => (isDesktop ? invoke<string[]>("chat_list_cmd") : Promise.resolve([])),
  sendHomeChat: (projects: Project[], turns: { me: boolean; text: string }[]): Promise<ChatReply> => (isDesktop ? invoke<ChatReply>("send_home_chat_cmd", { projects, turns }) : needsDesktop("The chat")),
  sendChat: (project: Project, turns: { me: boolean; text: string }[]): Promise<ChatReply> => (isDesktop ? invoke<ChatReply>("send_chat_cmd", { project, turns }) : needsDesktop("The chat")),
  setNeedAside: (project: Project, need: string, on: boolean, why: string): Promise<Survey> =>
    isDesktop ? invoke<Survey>("set_need_aside_cmd", { project, need, on, why }) : needsDesktop("Setting something aside"),
  /** How the default branch is protected on GitHub. Read-only. A plain browser reads /mock/guardrails.json, one card for every project. */
  guardrails: (project: Project, useGh: boolean): Promise<Guardrails> =>
    isDesktop ? invoke<Guardrails>("guardrails_cmd", { project, useGh })
      : fetch("/mock/guardrails.json").then((r) => (r.ok ? (r.json() as Promise<Guardrails>) : Promise.reject(new Error("The guardrails need the desktop app (pnpm run tauri dev)")))),
  /** The lead runner's jobs and what their agents reported. Read-only. A plain browser reads /mock/live.json. */
  runnerLive: (): Promise<RunnerLive> =>
    isDesktop
      ? invoke<RunnerLive>("runner_live_cmd")
      : fetch("/mock/live.json").then((r) => (r.ok ? (r.json() as Promise<RunnerLive>) : Promise.reject(new Error("The Live tab needs the desktop app (pnpm run tauri dev)")))),
  /** The newest entries of the lead runner's audit log. A plain browser reads /mock/audit.json. */
  runnerAudit: (): Promise<RunnerAudit> =>
    isDesktop
      ? invoke<RunnerAudit>("runner_audit_cmd")
      : fetch("/mock/audit.json").then((r) => (r.ok ? (r.json() as Promise<RunnerAudit>) : Promise.reject(new Error("The history of changes needs the desktop app (pnpm run tauri dev)")))),
  /** The unfinished items of a task list file on the default branch, for the owner to read before approving one. */
  runnerCandidates: (repository: string, file: string): Promise<RunnerCandidates> =>
    isDesktop ? invoke<RunnerCandidates>("runner_candidates_cmd", { repository, file }) : needsDesktop("Approving an item"),
  /** One owner control of the lead runner. None of them launches an agent. */
  runnerControl: (request: RunnerControl): Promise<RunnerControlReply> =>
    isDesktop ? invoke<RunnerControlReply>("runner_control_cmd", { request }) : needsDesktop("The runner's controls"),
  /** One pull request's checks and test flags through gh. A plain browser reads /mock/pulls.json, keyed by owner/name#number. */
  runnerPull: (repository: string, number: number): Promise<PullView> =>
    isDesktop
      ? invoke<PullView>("runner_pull_cmd", { repository, number })
      : fetch("/mock/pulls.json")
          .then((r) => (r.ok ? (r.json() as Promise<Record<string, PullView>>) : Promise.reject(new Error("no mock pull request data"))))
          .then((m) => m[`${repository}#${number}`] ?? Promise.reject(new Error("no mock pull request data"))),
  /** What reached the default branch, one page at a time; pass the last page's `older` as `from`. Ask only when the tab is
   *  opened. Read-only. A plain browser reads /mock/landed.json, keyed by project path (one page). */
  landed: (project: Project, useGh: boolean, from: string | null = null, fresh = false): Promise<Landed> =>
    isDesktop
      ? invoke<Landed>("landed_cmd", { project, useGh, from, fresh })
      : fetch("/mock/landed.json")
          .then((r) => (r.ok ? (r.json() as Promise<Record<string, Landed>>) : Promise.reject(new Error("no mock landed data: run `pnpm run mock`"))))
          .then((m) => m[project.path] ?? Promise.reject(new Error("The Landed view needs the desktop app (pnpm run tauri dev)"))),
  /** The risk flags of a row whose files are `notChecked`, for when it is opened. `number` is `how.number` only when `how.kind` is "pull". */
  landedFiles: (project: Project, useGh: boolean, sha: string, number: number | null): Promise<LandedRowFiles> =>
    isDesktop
      ? invoke<LandedRowFiles>("landed_files_cmd", { project, useGh, sha, number })
      : Promise.resolve({ state: "notChecked", flags: [], note: "Checking files needs the desktop app" }),
  /** Delete the GitHub answers saved on disk to spare asking again. The record stays. */
  deleteSavedAnswers: (): Promise<void> => (isDesktop ? invoke<void>("delete_saved_answers_cmd") : needsDesktop("Deleting saved answers")),
  /** Everything in the permanent record, newest first; pass the last page's `next` as `offset`. Works offline. A plain
   *  browser reads /mock/record.json, keyed by project path (one page). */
  /** What landed since a time (in seconds), from the saved records. */
  /** The program lead's settings. A read never turns anything on. */
  programLead: (): Promise<Lead> =>
    isDesktop ? invoke<Lead>("program_lead_cmd")
      : fetch("/mock/program-lead.json").then((r) => (r.ok ? (r.json() as Promise<Lead>) : LEAD_OFF), () => LEAD_OFF),
  setProgramLead: (change: LeadChange): Promise<Lead> => (isDesktop ? invoke<Lead>("set_program_lead_cmd", { change }) : needsDesktop("This setting")),
  programLeadStatus: (): Promise<LeadStatus> =>
    isDesktop ? invoke<LeadStatus>("program_lead_status_cmd")
      : fetch("/mock/program-lead-status.json").then((r) => (r.ok ? (r.json() as Promise<LeadStatus>) : NO_STATUS), () => NO_STATUS),
  /** Sends the text that was shown as `id` to Claude Code, once. */
  programLeadWrite: (id: number): Promise<LeadStatus> => (isDesktop ? invoke<LeadStatus>("program_lead_write_cmd", { id }) : needsDesktop("Writing a note")),
  /** The exact text the program lead would get. Nothing is sent. */
  programLeadPreview: (asked: LeadAsked): Promise<LeadPreview> =>
    isDesktop ? invoke<LeadPreview>("program_lead_preview_cmd", { asked })
      : fetch("/mock/program-lead-preview.json").then((r) => (r.ok ? (r.json() as Promise<LeadPreview>) : needsDesktop("The preview"))),
  briefing: (projects: { path: string; head: string | null }[], since: number): Promise<Moved[]> =>
    isDesktop ? invoke<Moved[]>("briefing_cmd", { projects, since })
      : fetch("/mock/briefing.json").then((r) => (r.ok ? (r.json() as Promise<Moved[]>) : []), () => []),
  /** What became of the changes made with each tool, from the saved records. A plain browser reads /mock/compare.json. */
  compareTools: (paths: string[], since: number): Promise<Compared[]> =>
    isDesktop ? invoke<Compared[]>("compare_tools_cmd", { paths, since })
      : fetch("/mock/compare.json").then((r) => (r.ok ? (r.json() as Promise<Compared[]>) : []), () => []),
  /** The sessions started from the app, newest first, with the changes tied to them. From the record alone. */
  launches: (project: Project, offset = 0): Promise<LaunchPage> =>
    isDesktop
      ? invoke<LaunchPage>("launches_cmd", { project, offset })
      : fetch("/mock/launches.json")
          .then((r) => (r.ok ? (r.json() as Promise<Record<string, LaunchPage>>) : Promise.reject(new Error("no mock sessions: run `pnpm run mock`"))))
          .then((all) => all[project.path] ?? Promise.reject(new Error("not in mock data"))),
  landedRecord: (project: Project, offset = 0): Promise<RecordPage> =>
    isDesktop
      ? invoke<RecordPage>("landed_record_cmd", { project, offset })
      : fetch("/mock/record.json")
          .then((r) => (r.ok ? (r.json() as Promise<Record<string, RecordPage>>) : Promise.reject(new Error("no mock record: run `pnpm run mock`"))))
          .then((m) => m[project.path] ?? Promise.reject(new Error("The saved record needs the desktop app"))),
  /** The changes to spot check and what was said about the others, from the permanent record. Works offline. A plain
   *  browser reads /mock/spot.json, keyed by project path. */
  spotChecks: (project: Project): Promise<SpotReview> =>
    isDesktop
      ? invoke<SpotReview>("spot_checks_cmd", { project })
      : fetch("/mock/spot.json")
          .then((r) => (r.ok ? (r.json() as Promise<Record<string, SpotReview>>) : Promise.reject(new Error("no mock spot checks: run `pnpm run mock`"))))
          .then((m) => m[project.path] ?? Promise.reject(new Error("Spot checks need the desktop app"))),
  /** Switch spot checks on or off, or change the rate, from now on. `days` also asks for what landed in the days before. */
  setSpotChecks: (project: Project, on: boolean, rate: number, days: number | null = null): Promise<SpotReview> =>
    isDesktop ? invoke<SpotReview>("set_spot_checks_cmd", { project, on, rate, days }) : needsDesktop("Changing spot checks"),
  /** Save a verdict. `seen` is the flags that were shown; a change with a newer flag is refused. */
  spotVerdict: (project: Project, sha: string, verdict: "pass" | "fail", note: string, seen: string[]): Promise<SpotReview> =>
    isDesktop ? invoke<SpotReview>("spot_verdict_cmd", { project, sha, verdict, note, seen }) : needsDesktop("Saving a spot check"),
  /** Write the audit record for a range of days into the app's `audit-exports` folder. The file is not encrypted. */
  exportAudit: (project: Project, format: "csv" | "markdown", range: AuditRange, useGh: boolean): Promise<AuditExport> =>
    isDesktop ? invoke<AuditExport>("export_audit_cmd", { project, format, range, useGh }) : needsDesktop("Exporting the audit record"),
  /** Write a status report on what the window last read into the app's `exports` folder. The file is not encrypted. */
  exportStatus: (projects: Project[], asked: StatusAsked, useGh: boolean): Promise<StatusReported> =>
    isDesktop ? invoke<StatusReported>("export_status_cmd", { projects, asked, useGh }) : needsDesktop("Exporting a status report"),
  /** Delete planned and actual cost, the price history and programme budgets. */
  clearCostRecords: (): Promise<ClearedCosts> =>
    isDesktop ? invoke<ClearedCosts>("clear_cost_records_cmd") : Promise.resolve({ records: 0, priceVersions: 0, programmeBudgets: 0, exposureProjects: 0, exports: 0 }),
  // In a plain browser a ledger comes from /mock/ledger.json (made with `project-cli ledger FILE --json`).
  /** The lead runner's ledger for the project's repository, from the app's data folder; null when it has written none. */
  runnerLedger: (project: string): Promise<Ledger | null> => (isDesktop ? invoke<Ledger | null>("runner_ledger_cmd", { project }) : Promise.resolve(null)),
  readLedger: (project: string, path: string, useGh: boolean): Promise<Ledger> =>
    isDesktop
      ? invoke<Ledger>("read_ledger_cmd", { project, path, useGh })
      : fetch("/mock/ledger.json").then((r) => (r.ok ? (r.json() as Promise<Ledger>) : Promise.reject(new Error("no mock ledger")))),
  /** private | public | unknown | none. A plain browser cannot tell, so it says unknown. */
  remoteVisibility: (project: string, useGh: boolean): Promise<string> => (isDesktop ? invoke<string>("remote_visibility_cmd", { project, useGh }) : Promise.resolve("unknown")),
  openUrl: (url: string): Promise<void> => (isDesktop ? invoke<void>("open_url", { url }) : (window.open(url, "_blank", "noopener"), Promise.resolve())),
  pickFolder: async (): Promise<string | null> => {
    if (!isDesktop) return null;
    const { open } = await import("@tauri-apps/plugin-dialog");
    const r = await open({ directory: true, multiple: false });
    return typeof r === "string" ? r : null;
  },
};
