import type { ApprovedItem, Approved, CostFigure, OnHold, PriceTable, Programme, UsageFolders, UsageTotals, Found, HeldItem, Launched, Ledger, Limits, Project, RunRecord } from "./types";

export const isDesktop = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

async function invoke<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  const { invoke } = await import("@tauri-apps/api/core");
  return invoke<T>(cmd, args);
}

// Outside Tauri (plain `npm run dev`) read a JSON dump made by `npm run mock`, so the UI can be
// developed and screenshotted in a browser without the desktop shell.
let mockCache: Promise<Project[]> | null = null;
const mock = () => (mockCache ??= fetch("/mock/projects.json").then((r) => {
  if (!r.ok) throw new Error("no mock data: run `npm run mock`");
  return r.json() as Promise<Project[]>;
}));

const needsDesktop = (what: string) => Promise.reject(new Error(`${what} needs the desktop app (npm run tauri dev)`));

export const api = {
  homeDir: () => (isDesktop ? invoke<string>("home_dir") : Promise.resolve("~")),
  discover: (root: string): Promise<Found[]> =>
    isDesktop
      ? invoke<Found[]>("discover_projects", { root })
      : mock().then((ps) => ps.map((p) => ({ path: p.path, name: p.name, git: p.git, githubDir: p.githubDir, viaWorktree: false }))),
  scan: (path: string, useGh: boolean): Promise<Project> =>
    isDesktop
      ? invoke<Project>("scan_project_cmd", { path, useGh })
      : mock().then((ps) => ps.find((p) => p.path === path) ?? Promise.reject(new Error("not in mock data"))),
  openInVscode: (project: string, file?: string, line?: number): Promise<string> =>
    isDesktop ? invoke<string>("open_in_vscode", { project, file: file ?? null, line: line ?? null }) : needsDesktop("Open in VS Code"),
  openInClaude: (project: string, prompt: string): Promise<Launched> =>
    isDesktop ? invoke<Launched>("open_in_claude", { project, prompt }) : needsDesktop("Open in Claude"),
  approveRun: (project: string, items: ApprovedItem[], onHold: HeldItem[], limits: Limits, leadPrompt: string | null, start: boolean): Promise<Approved> =>
    isDesktop ? invoke<Approved>("approve_run", { project, items, onHold, limits, leadPrompt, start }) : needsDesktop("Approving a run"),
  createStarterLead: (project: string): Promise<string> => (isDesktop ? invoke<string>("create_starter_lead", { project }) : needsDesktop("Creating the starter prompt")),
  latestRun: (project: string): Promise<RunRecord | null> => (isDesktop ? invoke<RunRecord | null>("latest_run", { project }) : Promise.resolve(null)),
  /** Set the planned and/or actual cost on a run record. A null leaves that figure as it was. */
  setRunCost: (runId: string, planned: CostFigure | null, actual: CostFigure | null): Promise<RunRecord> =>
    isDesktop ? invoke<RunRecord>("set_run_cost_cmd", { runId, planned, actual }) : needsDesktop("Saving a cost"),
  /** The exact folders a usage-log reader would open for this project. Reads nothing. */
  usageFolders: (project: string, tool: string): Promise<UsageFolders> => (isDesktop ? invoke<UsageFolders>("usage_folders_cmd", { project, tool }) : needsDesktop("Usage logs")),
  /** Token usage a tool recorded for the project since an ISO time. Only the numbers come back. */
  readUsage: (project: string, tool: string, since: string): Promise<UsageTotals> => (isDesktop ? invoke<UsageTotals>("read_usage_cmd", { project, tool, since }) : needsDesktop("Usage logs")),
  /** Every price-table version, oldest first. */
  priceHistory: (): Promise<PriceTable[]> => (isDesktop ? invoke<PriceTable[]>("price_history_cmd") : Promise.resolve([])),
  addPriceVersion: (perMillionTokens: number, perHour: number): Promise<PriceTable> =>
    isDesktop ? invoke<PriceTable>("add_price_version_cmd", { perMillionTokens, perHour }) : needsDesktop("Saving prices"),
  /** Every programme: a named set of projects with an optional shared budget. */
  programmes: (): Promise<Programme[]> => (isDesktop ? invoke<Programme[]>("programmes_cmd") : Promise.resolve([])),
  saveProgrammes: (programmes: Programme[]): Promise<Programme[]> => (isDesktop ? invoke<Programme[]>("save_programmes_cmd", { programmes }) : needsDesktop("Saving programmes")),
  /** Queue holds from `depends on <project>: <item>` rules. Reads nothing. */
  crossHolds: (project: Project, others: Project[]): Promise<OnHold[]> => (isDesktop ? invoke<OnHold[]>("cross_holds_cmd", { project, others }) : Promise.resolve([])),
  /** Delete planned and actual cost, the price history and programme budgets. */
  clearCostRecords: (): Promise<{ records: number; priceVersions: number; programmeBudgets: number }> =>
    isDesktop ? invoke<{ records: number; priceVersions: number; programmeBudgets: number }>("clear_cost_records_cmd") : Promise.resolve({ records: 0, priceVersions: 0, programmeBudgets: 0 }),
  // In a plain browser a ledger comes from /mock/ledger.json (made with `project-cli ledger FILE --json`).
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
