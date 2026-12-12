import type { Found, Launched, Project } from "./types";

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
  openUrl: (url: string): Promise<void> => (isDesktop ? invoke<void>("open_url", { url }) : (window.open(url, "_blank", "noopener"), Promise.resolve())),
  pickFolder: async (): Promise<string | null> => {
    if (!isDesktop) return null;
    const { open } = await import("@tauri-apps/plugin-dialog");
    const r = await open({ directory: true, multiple: false });
    return typeof r === "string" ? r : null;
  },
};
