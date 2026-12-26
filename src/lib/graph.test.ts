import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { GraphView, Steps } from "../components/GraphView";
import { given, githubNotes, inSight, leftOut, pieceView, signLine, type Graph, type Piece, type Place, type Sign } from "./graph";
import type { Work } from "./work";
import type { Project } from "./types";

const items = [
  { id: "i0", text: "Q1 — Feed the llama", rowId: "Q1", state: "todo", section: "Llama care", file: "ROADMAP.md" },
  { id: "i1", text: "Brush the llama", state: "partial", section: "", file: "ROADMAP.md" },
];
const p = {
  path: "/r/vault", name: "vault", items, git: true, gh: "ok", defaultBranch: "main",
  prs: [{ number: 7, title: "Llama work", branch: "claude/llama" }], branches: [{ name: "claude/llama" }], queue: { ready: [], onHold: [] },
} as unknown as Project;
const pull = (checks: string, place: Place, o: object = {}) => ({ from: "pull", number: 7, draft: false, checks, place, by: null, ...o }) as Sign;
const job = (state: string, place: Place | null, o: object = {}) => ({ from: "job", id: 4, state, pr: null, place, by: null, ...o }) as Sign;
const session = (status: string, o: object = {}) => ({ from: "session", branch: "claude/llama", pid: 5, name: "feed the llama", status, waitingFor: null, place: "build", by: null, ...o }) as Sign;
const branch = { from: "branch", name: "claude/llama", worktree: true, runner: false, place: "build", by: "words" } as Sign;
const row = (o: object = {}) => ({ from: "row", state: "todo", waits: false, reason: null, place: "approve", by: null, ...o }) as Sign;
const merged = (state: string) => ({ from: "merged", number: 7, branch: state, place: "merge", by: null }) as Sign;
const piece = (place: Place | null, signs: Sign[], itemId: string | null = null, key = `${place}${itemId}`): Piece => ({ key, itemId, place, signs });
const graph = (pieces: Piece[]): Graph => ({ pieces, held: 0, oldBranches: 0 });
const html = (g: Graph, masked = false) => renderToStaticMarkup(createElement(Steps, { drawn: { p, graph: g }, sel: null, masked, onPanel: () => {} }));
const text = (h: string) => [...h.matchAll(/>([^<]+)/g)].map((m) => m[1]).join("");
const say = (s: Sign, place: Place | null = s.place, masked = false) => { const l = signLine(s, place, masked); return `${l.what}: ${l.word}`; };

describe("signs in words", () => {
  it("has a word for every state of a pull request", () => {
    expect(["unknown", "pending", "failed", "passed", "noChecks", "skipped"].map((c) => say(pull(c, "review"), "review"))).toEqual([
      "PR #7: checks not known", "PR #7: checks running", "PR #7: checks failed", "PR #7: checks passed", "PR #7: no checks", "PR #7: checks skipped",
    ]);
    expect(say(pull("failed", "build", { draft: true }))).toBe("PR #7, draft: checks failed");
  });
  it("never calls the default branch green while a merge waits for it", () => {
    for (const state of ["unknown", "pending", "failed", "passed"]) expect(say(merged(state))).toMatch(/^PR #7, merged: default branch: checks (not known|running|failed)/);
    expect(signLine(merged("passed"), "merge", false).tone).toBe("idle");
  });
  it("has a word for every runner state, and says when the step is not known", () => {
    for (const s of ["queued", "launching", "building", "PR open", "checks running", "in review", "merged"]) expect(say(job(s, "build"))).not.toMatch(/not known|would be/);
    for (const [s, word] of [["blocked", "blocked"], ["parked", "set aside"], ["needs decision", "needs your decision"], ["failed", "failed"], ["newer", "newer"]])
      expect(say(job(s, null))).toBe(`Runner job 4: ${word}, step not known`);
  });
  it("names the step of a source that says another one, but not for a branch beside its pull request", () => {
    expect(say(job("building", "build"), "review")).toBe("Runner job 4: building, which would be Build");
    expect(say(pull("pending", "checks"), "review")).toContain("which would be Checks");
    expect(say(branch, "review")).toBe("Branch claude/llama: has a worktree (matched by its words)");
    expect(say(session("busy"), "review")).toBe("Session feed the llama: working");
  });
  it("tells what a row waits for, and hides it when masked", () => {
    const waits = row({ waits: true, reason: "depends on a held item: Buy a llama" });
    expect(say(waits)).toContain("Buy a llama");
    expect(say(waits, "approve", true)).toBe("Task list: waits for another item");
    expect(say(row({ state: "partial" }))).toBe("Task list: marked in progress");
    const claimed = row({ place: null, reason: "claimed by branch claude/llama" });
    expect(say(claimed)).toBe("Task list: claimed by branch claude/llama");
    expect(say(claimed, "build", true)).toBe("Task list: not ready to start");
    expect(say(row({ place: null, state: "done" }))).toBe("Task list: marked done");
  });
});

describe("the graph", () => {
  const all = graph([
    piece("approve", [row()], "i0"), piece("build", [row({ place: null }), branch, session("waiting", { waitingFor: "llama approval" })], "i1"),
    piece("pullOpen", [pull("unknown", "pullOpen")]), piece("merge", [merged("pending")]),
    piece("build", [branch], null, "b"), piece("build", [session("busy", { branch: "main" })], null, "s"),
    piece("approve", [job("queued", "approve")], null, "j"), piece(null, [job("needs decision", null)], null, "n"),
  ]);
  it("draws the five steps, in order, once there is something, and says when there is nothing", () => {
    const steps = (h: string) => [...h.matchAll(/class="steplink"[^>]*>([A-Z][a-z]+)/g)].map((m) => m[1]);
    expect(steps(html(all))).toContain("Approve");
    expect(steps(html(all)).slice(0, 5)).toEqual(["Approve", "Build", "Checks", "Review", "Merge"]);
    // with no item the five empty boxes would only repeat each other
    expect(steps(html(graph([])))).toEqual([]);
    expect(text(html(graph([])))).toContain("No item is ready");
    expect(html(graph([]))).not.toContain("Not linked");
  });
  it("keeps what is not on a step apart from the steps", () => {
    const t = text(html(all));
    for (const s of ["Pull request open, checks not known 1", "Step not known 1", "Not linked 6", "Runner job, item not known", "Session on the default branch"]) expect(t).toContain(s);
  });
  it("shows no private word when masked", () => {
    expect(html(all)).toContain("llama");
    expect(html(all, true).toLowerCase()).not.toContain("llama");
    for (const s of ["Q1", "Private item", "Private branch", "waits for you"]) expect(text(html(all, true))).toContain(s);
  });
  it("draws every step and every piece as a button, and knows what has details of its own", () => {
    const sel = (x: Piece) => pieceView(p, x, false).sel;
    expect(all.pieces.map(sel)).toEqual([
      { t: "item", id: "i0" }, { t: "item", id: "i1" }, { t: "pr", n: 7 }, { t: "pr", n: 7 }, { t: "branch", name: "claude/llama" }, null, null, null,
    ]);
    expect([...html(all).matchAll(/<button/g)]).toHaveLength(all.pieces.length + 10);
    // a branch that is in no checkout has no details to open
    expect(sel(piece("build", [session("busy", { branch: "gone" })]))).toBeNull();
  });
  it("shows a long step in part and says how much more there is", () => {
    const many = Array.from({ length: 11 }, (_, n) => piece("approve", [row()], "i0", `k${n}`));
    expect(text(html(graph(many)))).toContain("+ 6 more");
  });
  it("keeps the card with the keyboard in sight", () => {
    const many = ["a", "b", "c", "d"].map((k) => piece("review", [], null, k));
    expect(inSight(many, 2, "d").map((x) => x.key)).toEqual(["a", "b", "d"]);
    expect(inSight(many, 2, "a").map((x) => x.key)).toEqual(["a", "b"]);
    expect(inSight(many, 2, null)).toHaveLength(2);
  });
  it("shows the row's own line only when it places the card or waits", () => {
    const lines = (place: Place, r: Sign, w: Sign) => pieceView(p, piece(place, [r, w], "i0"), false).lines.map((l) => l.what);
    expect(lines("approve", row(), job("failed", null))).toEqual(["Task list", "Runner job 4"]);
    expect(lines("build", row({ waits: true }), branch)).toEqual(["Task list", "Branch claude/llama"]);
    expect(lines("build", row(), branch)).toEqual(["Branch claude/llama"]);
  });
  it("puts a word beside every color", () => {
    const colored = [...html(all).matchAll(/data-tone=/g)].length;
    expect([...html(all).matchAll(/data-tone="\w+"><span aria-hidden="true">[^<]+<\/span> <span>[^<]*: \w/g)]).toHaveLength(colored);
    expect(colored).toBeGreaterThan(8);
    for (const m of html(all).matchAll(/data-tone="\w+"><span aria-hidden="true">[^<]+<\/span> <span>([^<]*)/g)) expect(m[1]).toMatch(/: \w/);
  });
});

describe("what is missing", () => {
  it("names GitHub when it is off, unread, failed or cut", () => {
    const at = (gh: string, note?: object, prs: unknown[] = [], masked = false) => githubNotes({ gh, prs, git: true } as never, note as never, masked).join(" ");
    expect(at("off")).toContain("is off");
    expect(githubNotes({ gh: "off", prs: [], git: false }, undefined, false).join()).toMatch(/^This folder has no git history/);
    expect(at("unread")).toContain("not read yet");
    expect(at("no-gh")).toContain("gh command was not found");
    expect(at("no-remote")).toContain("no GitHub address");
    expect(at("error: llama")).toContain("llama");
    expect(at("error: llama", undefined, [], true)).toBe("⚠ Pull requests could not be read.");
    expect(at("ok")).toContain("Checks and merges are not read yet");
    expect(at("ok", { githubError: "x", github: {} })).toContain("could not be read again");
    expect(at("ok", { githubError: null, github: { whole: true } })).toBe("");
    expect(at("ok", { githubError: null, github: { whole: false } })).toContain("Not all checks and merges were read");
    expect(at("ok", { githubError: null, github: { whole: true } }, Array(40).fill(0))).toContain("Only the 40 newest");
  });
  it("counts what is left out", () => {
    expect(leftOut({ pieces: [], held: 1, oldBranches: 2 }).join(" ")).toMatch(/^1 item is on hold.*2 older branches are/);
    expect(leftOut(graph([]))).toEqual([]);
  });
  it("says so before the first answer", () => {
    expect(renderToStaticMarkup(createElement(GraphView, { p, work: null, sel: null, onSel: () => {}, masked: false }))).toContain("Working it out");
  });
});

it("gives the core this project's sessions and jobs only", () => {
  const read = { error: null, readAt: 0 };
  const j = { id: 1, repository: "o/r", itemId: "i9", state: "building", pr: null, updatedAt: 0 };
  const work = {
    generation: 1, sessions: { ...read, found: { list: [{ path: "/r/vault", pid: 1 }, { path: "/r/web", pid: 2 }], elsewhere: {} } },
    runner: { ...read, found: { list: [{ ...j, path: "/r/vault" }, { ...j, path: null }, { ...j, path: "/r/web" }], truncated: false } },
  } as unknown as Work;
  const g = given(p, undefined, work);
  expect(g).toMatchObject({ look: null, sessions: [{ pid: 1 }], jobs: [{ id: 1, state: "building", pr: null }] });
  expect(g.jobs[0]).not.toHaveProperty("itemId");
});
