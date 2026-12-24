import { describe, expect, it } from "vitest";
import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { DecisionLog } from "../components/DecisionLog";
import { factsOf, logRows, openRisks } from "./decisions";
import type { DecisionEntry, Project } from "./types";

// Every piece of repository text here says "llama", so one match is one leak.
const e = (o: Partial<DecisionEntry> = {}): DecisionEntry => ({
  kind: "decision", state: "closed", date: "2026-03-01", text: "Which llama?", answer: "The brown llama", by: "llama keeper", rowId: null, items: ["AO5"], file: "llama/DECISIONS.md", line: 4, ...o,
});
const p = (log: DecisionEntry[], o: Partial<Project> = {}) => ({ name: "llama-app", path: "/a", log, githubVisibility: "public", ...o }) as unknown as Project;
const html = (project: Project, hide: boolean) => renderToStaticMarkup(createElement(DecisionLog, { p: project, hidePrivate: hide }));

describe("the log of decisions and risks", () => {
  it("lists open rows first, then the newest, and keeps closed and withdrawn ones", () => {
    const rows = logRows([p([e({ line: 1, state: "withdrawn" }), e({ line: 2, date: null }), e({ line: 3, date: "2026-04-01" }), e({ line: 4, state: "open", date: null })])], false);
    expect(rows.map((r) => r.e.line)).toEqual([4, 3, 2, 1]);
    expect(logRows([p([]), { name: "old" } as Project], false)).toEqual([]);
  });
  it("says what is not recorded", () => {
    const facts = (o: Partial<DecisionEntry>) => factsOf(logRows([p([e(o)])], false)[0]).join(" | ");
    expect(facts({ date: null, by: null, items: [] })).toBe("Date not recorded | Decider not recorded | llama/DECISIONS.md:4");
    expect(facts({ state: "open", by: null })).not.toContain("Decider");
    expect(facts({ kind: "risk", state: "open", by: null })).toContain("Nobody named");
  });
  it("masks a private project's texts and keeps the facts", () => {
    const secret = p([e(), e({ kind: "risk", state: "open", line: 5 })], { githubVisibility: "private" });
    const out = html(secret, true);
    expect(out).not.toContain("llama");
    for (const t of ["Open risk", "Decided", "2026-03-01", "AO5"]) expect(out).toContain(t);
    expect(logRows([secret], true)[0].project).toBe("Private project");
    expect(html(secret, false)).toContain("The brown llama");
  });
  it("says how to begin when there is nothing", () => {
    expect(html(p([]), false)).toContain("RISKS.md");
    expect(html(p([], { remoteOnly: true }), false)).toContain("not checked out here");
    expect(openRisks([p([e({ kind: "risk", state: "open" }), e({ kind: "risk" }), e({ state: "open" })])])).toBe(1);
  });
});
