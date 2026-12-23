import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { BranchChecks, Checks } from "../components/Checks";
import { Card } from "../components/ProjectList";
import { CHECK_STATES, githubTrouble, pullChecks, type CheckState, type GithubLook } from "./checks";
import type { Pr, Project } from "./types";

const look = (o: Partial<GithubLook> = {}): GithubLook => ({ branchHead: "a", branch: "passed", pulls: [{ number: 1, head: "b", checks: "failed" }, { number: 2, head: "c", checks: "passed" }], merged: [], whole: true, ...o });
const prs = [1, 2, 3].map((number) => ({ number }) as Pr);

describe("checks of a pull request", () => {
  it("are not known when they were not read, whatever the reason", () => {
    expect([1, 2, 3].map((n) => pullChecks(look(), n))).toEqual(["failed", "passed", "unknown"]);
    expect(pullChecks(null, 1)).toBe("unknown");
    expect(pullChecks(undefined, 1)).toBe("unknown");
  });
  it("always have a word beside the colour", () => {
    for (const s of Object.keys(CHECK_STATES) as CheckState[]) expect(renderToStaticMarkup(createElement(Checks, { state: s }))).toContain(CHECK_STATES[s].word);
  });
});

describe("a project's card", () => {
  it("names failed checks, and says nothing when nothing is known", () => {
    expect(githubTrouble({ prs }, look({ branch: "failed" }))).toEqual(["default branch: checks failed", "1 pull request with failed checks"]);
    expect(githubTrouble({ prs }, null)).toEqual([]);
    // merged or closed since: only open ones count
    expect(githubTrouble({ prs: [] }, look())).toEqual([]);
  });
  it("shows them", () => {
    const p = { path: "/a", name: "a", prs, items: [], counts: { done: 0, partial: 0, todo: 0, blocked: 0 }, branches: [], signals: [], percent: 0, lastCommitTs: 0 } as unknown as Project;
    const card = (trouble: string[]) => renderToStaticMarkup(createElement(Card, { p, trouble, warnings: [], onOpen: () => {} }));
    expect(card(["default branch: checks failed"])).toContain("Checks failed");
    expect(card([])).not.toContain("Checks failed");
  });
});

describe("the default branch", () => {
  const draw = (l: GithubLook) => [...renderToStaticMarkup(createElement(BranchChecks, { look: l })).matchAll(/>([^<]+)/g)].map((m) => m[1]).join("").replaceAll("&#x27;", "'");
  const merged = [{ number: 7, mergeCommit: "d", seen: 0 }];
  it("says what merged pull requests wait for", () => {
    expect(draw(look())).toBe("Default branch on GitHub: ✓ checks passed");
    expect(draw(look({ branch: "pending", merged }))).toContain("Merged #7: waiting for the branch's checks");
    expect(draw(look({ branch: "failed", merged }))).toContain("Merged #7: the branch is not green");
    expect(draw(look({ branch: "unknown" }))).toContain("checks not known");
  });
});
