import { describe, expect, it } from "vitest";
import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { SessionRow } from "../components/SessionsList";
import { addSessions, readSessions, recordId, resultText, strangersText } from "./launches";
import type { LaunchedSession, LaunchPage, RecordStatus } from "./types";

// Every piece of repository text here says "llama", so one match is one leak.
const s = (o: Partial<LaunchedSession> = {}): LaunchedSession => ({
  at: "2026-03-01T10:00:00Z", id: "0123456789abcdef", from: "item", tool: "claude", result: "started", promptSha256: null, handoffSha256: null,
  baseCommit: "a".repeat(40), branch: "llama-branch", sessionId: null, runId: "llama-177", items: ["EX-1"],
  changes: [
    { sha: "b".repeat(40), title: "Feed the llama", number: 7, when: 1, named: true },
    { sha: "c".repeat(40), title: "Wash the llama", number: null, when: 2, named: false },
  ], ...o,
});
const html = (o: Partial<LaunchedSession>, masked: boolean) => renderToStaticMarkup(createElement(SessionRow, { s: s(o), masked }));

describe("a session started from the app", () => {
  it("tells a named change from an inferred one", () => {
    const out = html({}, false);
    for (const t of ["1 landed", "1 inferred", "its pull request names this session", "inferred: it names an item", "Oratio-Run: 0123456789abcdef", "llama-branch", "Feed the llama"]) expect(out).toContain(t);
  });
  it("hides titles, the branch and the run id under Hide private, and keeps the facts", () => {
    const out = html({}, true);
    expect(out).not.toContain("llama");
    for (const t of ["#7", "EX-1", "1 landed"]) expect(out).toContain(t);
  });
  it("never says that a failed or copied one was opened", () => {
    expect(html({ result: "failed", changes: [] }, false)).toContain("could not be started");
    expect(html({ result: "failed", changes: [] }, false)).not.toContain("Nothing landed that names it</span>");
    expect(resultText({ result: "copied", tool: null })).toContain("not opened by the app");
    expect(resultText({ result: "started", tool: "copilot" })).toBe("Opened Copilot");
    expect(resultText({ result: "started", tool: "grok" })).toBe("Opened Grok Build");
    expect(resultText({ result: "failed", tool: "antigravity" })).toBe("Antigravity could not be started");
    expect(resultText({ result: "notStarted", tool: "codex" })).toContain("no terminal opened");
    expect(resultText({ result: "started", tool: "later-tool" })).toBe("Opened later-tool");
  });
});

describe("the list", () => {
  const status = { warning: null } as RecordStatus;
  const page = (ids: string[], o: Partial<LaunchPage> = {}): LaunchPage => ({ status, sessions: ids.map((id) => s({ id })), total: 3, next: null, strangers: 0, ...o });
  it("lists nothing twice when a session started between two pages", () => {
    expect(addSessions(page(["c", "b"], { next: 2 }), page(["b", "a"])).sessions.map((x) => x.id)).toEqual(["c", "b", "a"]);
  });
  it("keeps what is shown when the record cannot be read any more", () => {
    const kept = addSessions(page(["c"], { next: 1 }), page([], { total: 0, status: { ...status, warning: "no" } }));
    expect([kept.sessions.length, kept.next, kept.status.warning]).toEqual([1, 1, "no"]);
  });
  it("keeps older sessions on screen when it is read again, also when that fails half way", async () => {
    const pages: Record<number, LaunchPage> = { 0: page(["d", "c"], { next: 2, total: 4 }), 2: page(["b", "a"], { total: 4 }) };
    const shown = page(["c", "b", "a"]);
    const ids = (p: LaunchPage) => p.sessions.map((x) => x.id).join("");
    expect(ids(await readSessions(async (n) => pages[n], shown))).toBe("dcba");
    expect(ids(await readSessions(async (n) => pages[n], null))).toBe("dc");
    const no = page([], { total: 0, status: { ...status, warning: "no" } });
    for (const bad of [0, 2]) {
      const kept = await readSessions(async (n) => (n === bad ? no : pages[n]), shown);
      expect([ids(kept), kept.status.warning]).toEqual(["cba", "no"]);
    }
    expect((await readSessions(async () => no, null)).status.warning).toBe("no");
  });
  it("names a row by its id, or by its hash", () => {
    expect([recordId({ rowId: "Q1", hash: "ab" }), recordId({ rowId: null, hash: "ab" })]).toEqual(["Q1", "#ab"]);
    expect([strangersText(0), strangersText(1), strangersText(2)]).toEqual([null, expect.stringContaining("1 landed change names a session"), expect.stringContaining("2 landed changes name sessions")]);
  });
});
