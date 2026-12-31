import type { Project } from "./types";

/** Whether the Refresh of a project's page fetches first: GitHub lookups are on and the folder's origin is there. */
export function fetchesOnRefresh(p: Pick<Project, "git" | "remote" | "remoteOnly">, useGh: boolean): boolean {
  return useGh && p.git && !p.remoteOnly && !!p.remote && /(^|\/\/|@)github\.com[:/]/i.test(p.remote);
}

/** A click on Refresh: fetch where that applies, then read the project again, also when the fetch failed. Answers what to say. */
export async function refreshProject(fetch: (() => Promise<unknown>) | null, read: () => void): Promise<string | null> {
  try {
    await fetch?.();
    return null;
  } catch (e) {
    return `Read again, but nothing was fetched from GitHub. ${String((e as Error)?.message ?? e)}`;
  } finally {
    read();
  }
}
