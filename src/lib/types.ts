export type State = "done" | "partial" | "todo" | "blocked";
export type Kind = "checkbox" | "table" | "bullet" | "codeTodo";

export interface Item {
  id: string; text: string; state: State; kind: Kind; file: string; line: number;
  section: string; refs: number[]; tag: string | null;
}
export interface Branch {
  name: string; isDefault: boolean; current: boolean; ahead: number; behind: number;
  lastCommitTs: number; lastSubject: string; status: "default" | "merged" | "active" | "idle" | "stale";
  pr: number | null; worktree: string | null;
}
export interface Pr {
  number: number; title: string; branch: string; isDraft: boolean; url: string; updatedAt: string; author: string;
}
export interface Counts { done: number; partial: number; todo: number; blocked: number }
export interface Project {
  path: string; name: string; git: boolean; githubDir: boolean; agentic: boolean; signals: string[];
  branch: string | null; defaultBranch: string | null; dirty: number; remote: string | null; lastCommitTs: number;
  worktrees: number; items: Item[]; counts: Counts; percent: number; codeTodos: Item[]; codeTodoTotal: number;
  sources: string[]; branches: Branch[]; prs: Pr[]; gh: string;
}
export interface Found { path: string; name: string; git: boolean; githubDir: boolean; viaWorktree: boolean }
export interface Launched { launched: boolean; command: string }

/** What is selected in the board or the flow diagram. */
export type Sel =
  | { t: "item"; id: string }
  | { t: "pr"; n: number }
  | { t: "branch"; name: string }
  | { t: "lane"; s: State | "git" };
