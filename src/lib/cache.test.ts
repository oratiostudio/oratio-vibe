import { describe, expect, it } from "vitest";
import { agoText, createCache, githubProblem, landedStamp, LIFETIME_MS, MOVING_MS, pageStamp, RETRY_MS, statusText, type Ask, type Result } from "./cache";
import type { Project } from "./types";

/** A read that is answered by hand. */
function reader() {
  const calls: { ask: Ask; answer: (r: Result<string>) => Promise<void>; fail: (e: string) => Promise<void> }[] = [];
  const tick = () => new Promise<void>((r) => setTimeout(r));
  const read = (ask: Ask) => new Promise<Result<string>>((resolve, reject) => {
    calls.push({ ask, answer: (r) => { resolve(r); return tick(); }, fail: (e) => { reject(new Error(e)); return tick(); } });
  });
  return { calls, read };
}
function setup(max?: number) {
  let t = 1_000_000;
  const cache = createCache(() => t, max);
  const r = reader();
  const load = (key = "a", stamp = "s", force = false) => void cache.load(key, { scope: "p", stamp, force, read: r.read });
  return { cache, ...r, load, pass: (ms: number) => { t += ms; }, now: () => t };
}

describe("the page cache", () => {
  it("is stale only after its lifetime or when the repository moved", async () => {
    const s = setup();
    expect(s.cache.due("a", "p", "s")).toBe(true);
    s.load();
    await s.calls[0].answer({ value: "one" });
    s.pass(LIFETIME_MS - 1);
    expect(s.cache.due("a", "p", "s")).toBe(false);
    expect(s.cache.due("a", "p", "moved")).toBe(true);
    expect(s.cache.due("a", "p", "s", MOVING_MS)).toBe(true);
    s.pass(1);
    expect(s.cache.due("a", "p", "s")).toBe(true);
  });

  it("counts age from when the data was read, not from when it arrived", async () => {
    const s = setup();
    s.load();
    await s.calls[0].answer({ value: "one", readAt: s.now() - LIFETIME_MS });
    expect(s.cache.due("a", "p", "s")).toBe(true);
  });

  it("runs one read for two callers", async () => {
    const s = setup();
    s.load();
    s.load();
    expect(s.calls.length).toBe(1);
    expect(s.cache.due("a", "p", "s")).toBe(false);
    expect(s.cache.get("a")?.busy).toBe(true);
  });

  it("keeps the older answer when a refresh fails or is partial", async () => {
    const s = setup();
    s.load();
    await s.calls[0].answer({ value: "one" });
    const at = s.now();
    s.pass(LIFETIME_MS);
    s.load();
    await s.calls[1].fail("offline");
    expect(s.cache.get("a")).toMatchObject({ value: "one", at, problem: "failed", error: "offline", busy: false });
    expect(s.cache.due("a", "p", "s")).toBe(false);
    s.pass(RETRY_MS);
    s.load();
    await s.calls[2].answer({ value: "half", problem: "partial" });
    expect(s.cache.get("a")).toMatchObject({ value: "one", at, problem: "partial" });
  });

  it("shows a first partial answer, and lets a later one replace it", async () => {
    const s = setup();
    s.load();
    await s.calls[0].answer({ value: "half", problem: "partial" });
    expect(s.cache.get("a")).toMatchObject({ value: "half", incomplete: true });
    s.load("a", "s", true);
    await s.calls[1].answer({ value: "more", problem: "partial" });
    expect(s.cache.get("a")?.value).toBe("more");
  });

  it("reads fresh on refresh, and drops a late answer for an older request", async () => {
    const s = setup();
    s.load();
    expect(s.calls[0].ask).toEqual({ maxAgeMs: LIFETIME_MS, fresh: false });
    s.load("a", "s", true);
    expect(s.calls[1].ask).toEqual({ maxAgeMs: 0, fresh: true });
    await s.calls[1].answer({ value: "new" });
    await s.calls[0].answer({ value: "old" });
    expect(s.cache.get("a")?.value).toBe("new");
  });

  it("keeps each project's answer to itself", async () => {
    const s = setup();
    s.load("a");
    s.load("b");
    await s.calls[1].answer({ value: "B" });
    await s.calls[0].answer({ value: "A" });
    expect([s.cache.get("a")?.value, s.cache.get("b")?.value]).toEqual(["A", "B"]);
  });

  it("reads a refreshed project again, and after a switch keeps nothing", async () => {
    const s = setup();
    s.load();
    await s.calls[0].answer({ value: "one" });
    s.cache.expire("other");
    expect(s.cache.due("a", "p", "s")).toBe(false);
    s.cache.expire("p");
    s.pass(5);
    expect(s.cache.due("a", "p", "s")).toBe(true);
    s.load();
    expect(s.calls[1].ask).toEqual({ maxAgeMs: 5, fresh: true });
    s.cache.clear();
    await s.calls[1].answer({ value: "late" });
    expect(s.cache.get("a")).toBeUndefined();
    s.load();
    expect(s.calls[2].ask).toEqual({ maxAgeMs: 0, fresh: true });
  });

  it("holds a bounded number of answers, dropping the least recently read", async () => {
    const s = setup(2);
    for (const k of ["a", "b", "c"]) {
      s.load(k);
      await s.calls.at(-1)!.answer({ value: k });
    }
    expect(s.cache.size()).toBe(2);
    expect(s.cache.get("a")).toBeUndefined();
  });

  it("joins a background read with what is shown, and not a refresh", async () => {
    const s = setup();
    const load = (force: boolean) => void s.cache.load("a", { scope: "p", stamp: "s", force, read: s.read, merge: (a, b) => a + b });
    load(false);
    await s.calls[0].answer({ value: "1" });
    load(false);
    await s.calls[1].answer({ value: "2" });
    expect(s.cache.get("a")?.value).toBe("12");
    load(true);
    await s.calls[2].answer({ value: "3" });
    expect(s.cache.get("a")?.value).toBe("3");
  });
});

describe("what is said", () => {
  it("gives the age", () => {
    expect([0, 2, 60, 48 * 60].map((m) => agoText(0, m * 60_000))).toEqual(["updated just now", "updated 2 min ago", "updated 1 h ago", "updated 2 d ago"]);
  });
  it("announces a failure without an age, and an update only when asked for", () => {
    expect(statusText({ value: 1, problem: "failed", busy: false })).toBe("The last refresh failed; what is shown is from before it.");
    expect(statusText({ value: 1, busy: true })).toBe("");
    expect(statusText({ value: 1, busy: true, asked: true })).toBe("Updating…");
    expect(statusText({ value: 1, busy: false })).toBe("");
  });
  it("reads GitHub's own word about a read", () => {
    expect([githubProblem("ok"), githubProblem("off"), githubProblem("partial"), githubProblem("error: x")]).toEqual([undefined, undefined, "partial", "failed"]);
  });
});

it("stamps what a scan saw, and nothing for an equal scan", () => {
  const p = { head: "a", dirty: 0, branches: [], prs: [], items: [], sources: [] } as unknown as Project;
  expect(pageStamp({ ...p })).toBe(pageStamp(p));
  expect(pageStamp({ ...p, dirty: 1 })).not.toBe(pageStamp(p));
  expect(landedStamp({ ...p, dirty: 1 })).toBe(landedStamp(p));
  expect(landedStamp({ ...p, head: "b" })).not.toBe(landedStamp(p));
});
