import { describe, expect, it } from "vitest";
import type { Moved, Stuck } from "./briefing";
import { leadFacts, startWith } from "./homeLead";
import type { HomeNeeds, NeedRow } from "./needs";
import type { Project } from "./types";

const NOW = Date.parse("2026-12-24T12:00:00Z");
const row = (text: string, o: Partial<NeedRow> = {}): NeedRow => ({ path: "/r/a", project: "a", id: "i1", text, private: false, note: "", blocks: [], ...o }) as unknown as NeedRow;
const needs = (o: Partial<HomeNeeds> = {}): HomeNeeds => ({ sessions: [], jobs: [], decisions: [], approvals: [], dates: [], reviews: [], blocked: [], ...o });
const red = { kind: "checks", branch: true, path: "/r/b", project: "b", text: "The default branch", hidden: "" } as unknown as Stuck;
const project = (name: string, o: object = {}) => ({ path: `/r/${name}`, name, items: [], prs: [], branches: [], lastCommitTs: NOW / 1000, counts: { done: 1, partial: 1, todo: 0, blocked: 0 }, manifest: { state: "absent" }, gh: "ok", ...o }) as unknown as Project;
const moved = (name: string, total: number, flagged = 0): Moved => ({ path: `/r/${name}`, changes: [], total, flagged, readTo: 1, whole: true, current: true, error: null });

describe("what to start with", () => {
  it("puts a waiting agent first, then a failing branch, then what is urgent or holds up others", () => {
    const n = needs({ sessions: [row("Asks")], decisions: [row("Later"), row("Holds two", { blocks: ["x", "y"] as never })], reviews: [row("Look", { rowId: "PR #3" })] });
    expect(startWith(n, [red], false).map((s) => s.why)).toEqual(["An agent is waiting for you", "New work builds on it", "Holds up 2 other items"]);
    expect(startWith(needs({ decisions: n.decisions, reviews: n.reviews }), [], false).map((s) => s.text)).toEqual(["Holds two", "PR #3 Look", "Later"]);
  });
  it("never offers blocked work, which waits for something else", () => {
    expect(startWith(needs({ blocked: [row("Stuck")] }), [], false)).toEqual([]);
  });
  it("masks the text of a private project under Hide private", () => {
    const n = needs({ jobs: [row("llama", { private: true })], decisions: [row("llama", { private: true })], reviews: [row("llama", { private: true, rowId: "PR #3" })] });
    expect(JSON.stringify(startWith(n, [], true))).not.toContain("llama");
    expect(JSON.stringify(startWith(n, [], false))).toContain("llama");
  });
});

describe("worth knowing", () => {
  const facts = (o: Partial<Parameters<typeof leadFacts>[0]> = {}) => leadFacts({ projects: [project("a"), project("b")], needs: needs(), moved: [moved("a", 1), moved("b", 4, 1)], movedRead: true, days: 7, landed: {}, now: NOW, ...o });
  it("says how far the work is, where most landed and what needs a look", () => {
    expect(facts()[1]).toBe("Most of what landed in the last 7 days is in b: 4 of 5.");
    expect(facts()[2]).toContain("1 landed change needs a look from you");
    expect(facts()[0]).toContain("across 2 projects");
  });
  it("does not say where most landed before every record was read, or for one project", () => {
    expect(facts({ movedRead: false }).join()).not.toContain("Most of");
    expect(facts({ projects: [project("b")] }).join()).not.toContain("Most of");
  });
  it("does not call the largest share most of it when it is not", () => {
    for (const [a, b] of [[5, 5], [0, 0]]) expect(facts({ moved: [moved("a", a), moved("b", b)] }).join()).not.toContain("Most of");
    expect(facts({ projects: ["a", "b", "c"].map((n) => project(n)), moved: [moved("a", 3), moved("b", 2), moved("c", 2)] }).join()).not.toContain("Most of");
  });
  it("names the quietest project with open work", () => {
    const old = project("old", { lastCommitTs: NOW / 1000 - 40 * 86_400 });
    expect(facts({ projects: [project("a"), old], moved: [] }).at(-1)).toContain("old has open work, and nothing was seen there since");
    expect(facts({ moved: [] }).join()).not.toContain("nothing was seen");
  });
});
