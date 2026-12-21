import { describe, expect, it } from "vitest";
import type { Project } from "./types";
import { isPrivate, isRemote, orgOf, visibilityOf } from "./org";
import { withRemote } from "./useRemote";

const remote = (vis: Project["remoteVisibility"]): Project => ({
  path: "remote:acme/api", name: "api", git: false, githubDir: false, agentic: false, signals: [], branch: null, defaultBranch: null, dirty: 0,
  remote: "https://github.com/acme/api", lastCommitTs: 0, worktrees: 0, items: [], counts: { done: 0, partial: 0, todo: 0, blocked: 0 }, percent: 0,
  codeTodos: [], codeTodoTotal: 0, sources: [], branches: [], prs: [], gh: "remote", queue: { ready: [], onHold: [] }, leadPrompt: null, ledgers: [],
  // a manifest that claims to be public must not outrank what gh said
  manifest: { state: "valid", value: { schema: 1, org: "acme", visibility: "public", trackers: [], links: [] } },
  remoteOnly: true, remoteVisibility: vis,
});

describe("repositories that are not checked out", () => {
  it("take their visibility from gh, and unknown is private", () => {
    expect(visibilityOf(remote("public"))).toBe("public");
    expect(isPrivate(remote("private"))).toBe(true);
    expect(isPrivate(remote("unknown"))).toBe(true);
    expect(isPrivate(remote(undefined))).toBe(true);
    expect(orgOf(remote("public"))).toBe("acme");
  });
  it("are recognised by their path and joined to the slots without touching them", () => {
    expect(isRemote({ path: "remote:acme/api" })).toBe(true);
    expect(isRemote({ path: "/Users/me/api" })).toBe(false);
    const slots = { "/r/web": { loading: false } };
    expect(withRemote(slots, [])).toBe(slots);
    const all = withRemote(slots, [remote("private")]);
    expect(Object.keys(all)).toEqual(["/r/web", "remote:acme/api"]);
    expect(all["remote:acme/api"].data?.remoteOnly).toBe(true);
    expect(Object.keys(slots)).toEqual(["/r/web"]);
  });
});
