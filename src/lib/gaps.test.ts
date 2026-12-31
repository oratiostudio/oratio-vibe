import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { GapList, keepEditing, keptLeft, WriteAsk } from "../components/FillGaps";
import { addedSteps, gapsOf, hasGaps, needsAnswers, rowsText } from "./gaps";
import { emptyAbout } from "./newProject";
import type { Need, NeedState } from "./readiness";

const need = (id: string, state: NeedState = "missing", found: string[] = []): Need => ({ id, state, detail: "", found });

describe("filling the gaps", () => {
  it("sorts what is missing by who can put it right", () => {
    const g = gapsOf([need("purpose"), need("success"), need("tests"), need("protected"), need("tools", "missing", ["ffmpeg"]), need("alerts", "notChecked"), need("risks", "setAside"), need("agentRules", "met")], ["docs/DESIGN.md", "RISKS.md", "AGENTS.md"]);
    expect(g.files.map((f) => f.path)).toEqual(["docs/DESIGN.md"]);
    expect(g.owner.map((o) => [o.id, o.github])).toEqual([["protected", true], ["tools", false]]);
    expect(g.rows).toHaveLength(2);
    expect(g.rows.join()).toMatch(/success check.*runs the tests/);
  });
  it("lists a required need that could not be checked, with a way to its question", () => {
    const g = gapsOf([need("tools", "notChecked"), need("alerts", "notChecked")], []);
    expect(g.unsure.map((u) => u.id)).toEqual(["tools"]);
    expect(hasGaps(g)).toBe(true);
    const survey = { accepted: "x", answers: {}, aside: {} };
    const shown = renderToStaticMarkup(createElement(GapList, { gaps: g, left: [], asks: false, survey, onAsk: () => {}, onLeft: () => {}, onDraft: () => {}, onGuardrails: () => {} }));
    expect(shown).toMatch(/Could not be checked.*programs it needs.*>Answer</);
  });
  it("takes \"Keep editing\" to where the text is", () => {
    expect(keepEditing("gaps", 5, false)).toBe("about");
    // files picked since may need answers first
    expect(keepEditing("gaps", 5, true)).toBe("questions");
    expect(keepEditing("gaps", 0, false)).toBeNull();
    expect(keepEditing("about", 5, false)).toBeNull();
    expect(keepEditing("preview", 5, false)).toBeNull();
  });
  it("picks again the files whose text would be hidden", () => {
    const left = ["docs/DESIGN.md", "GOALS.md", "RISKS.md"];
    expect(keptLeft(emptyAbout("x"), left)).toEqual(left);
    expect(keptLeft({ ...emptyAbout("x"), users: "bakers" }, left)).toEqual(["GOALS.md", "RISKS.md"]);
    expect(keptLeft({ ...emptyAbout("x"), goals: [{ text: "", check: "timed" }] }, left)).toEqual(["docs/DESIGN.md", "RISKS.md"]);
  });
  it("asks before it writes, and says when a pull request follows", () => {
    const ask = (files: number, pr: boolean) => renderToStaticMarkup(createElement(WriteAsk, { files, pr, busy: false, onYes: () => {}, onNo: () => {} }));
    expect(ask(5, true)).toMatch(/Write 5 files into.*pull request.*Yes, write 5 files.*Not now/);
    expect(ask(1, false)).toContain("Yes, write 1 file<");
    expect(ask(1, false)).not.toContain("pull request");
  });
  it("offers a roadmap where there is none", () => {
    expect(gapsOf([], ["ROADMAP.md"]).files.map((f) => f.path)).toEqual(["ROADMAP.md"]);
    expect(hasGaps(gapsOf([need("risks", "notChecked")], []))).toBe(false);
  });
  it("asks for more than a .gitignore when Git keeps a file with secrets", () => {
    expect(gapsOf([need("secrets")], [".gitignore"]).rows).toEqual([]);
    const kept = gapsOf([need("secrets", "missing", [".env"])], [".gitignore"]);
    expect([kept.files.length, kept.rows.length]).toEqual([1, 1]);
  });
  it("knows which files say what was answered", () => {
    expect(needsAnswers(["RISKS.md", "GOALS.md"])).toBe(false);
    expect(needsAnswers(["RISKS.md", "AGENTS.md"])).toBe(true);
  });
  it("puts new files on a branch when there is a remote", () => {
    const all = (created: string[], remote: string | null, head: string | null = "abc") => addedSteps(created, { remote, head }, false).map((s) => s.text + (s.command ?? "")).join("\n");
    expect(all(["RISKS.md"], "x")).toMatch(/git switch -c project-files &&\ngit add RISKS.md &&\ngit commit -m "Add project files" -- RISKS.md &&\ngit push[^]*first risk/);
    expect(all(["GOALS.md"], null)).not.toMatch(/git switch|git push|first risk/);
    expect(addedSteps(["RISKS.md"], { remote: "x", head: "abc" }, true)[0].text).toContain("Commit this change on its own");
    expect(all(["GOALS.md"], "x", null)).toContain("git push");
    expect(all(["GOALS.md"], "x", null)).not.toMatch(/git switch|pull request/);
    expect(all([], "x")).not.toContain("git ");
  });
  it("shows the three parts and copies the work as open lines", () => {
    const gaps = gapsOf([need("purpose"), need("tests"), need("alerts")], ["docs/DESIGN.md"]);
    const html = renderToStaticMarkup(createElement(GapList, { survey: { accepted: null, answers: {}, aside: {} }, onAsk: () => {}, gaps, left: ["docs/DESIGN.md"], asks: true, onLeft: () => {}, onDraft: () => {}, onGuardrails: () => {} }));
    for (const has of ["Files the app can draft", "a few questions come first", "Only you can do", "Dependabot", "Work for an agent", "You see the change before it is saved"]) expect(html).toContain(has);
    expect(html).not.toContain("checked=");
    expect(html).not.toContain("Add to the roadmap");
    expect(renderToStaticMarkup(createElement(GapList, { survey: { accepted: null, answers: {}, aside: {} }, onAsk: () => {}, gaps, left: [], asks: true, onLeft: () => {}, onDraft: () => {}, onGuardrails: () => {}, onAdd: () => {} }))).toContain("Add to the roadmap");
    expect(rowsText(["A", "B"])).toBe("- [ ] A\n- [ ] B");
  });
});
