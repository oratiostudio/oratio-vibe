import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { ReadinessCard } from "../components/ReadinessView";
import type { Survey } from "./survey";
import { hideAnswers, keepGithub, missingText, NEED_QUESTIONS, needsOf, readyText, type Need, type NeedState } from "./readiness";

const need = (id: string, state: NeedState, found: string[] = []): Need => ({ id, state, detail: "Looked", found });
const draw = (needs: Need[], more: { masked?: boolean; useGh?: boolean; survey?: Survey | null } = {}) =>
  renderToStaticMarkup(createElement(ReadinessCard, { needs, masked: false, useGh: true, survey: null, onGuardrails: () => {}, onAsk: () => {}, onFill: () => {}, onAside: async () => {}, ...more }));

describe("readiness", () => {
  it("has the nine required questions and two about personal data, each with a reason and a way to fix it", () => {
    const all = Object.values(NEED_QUESTIONS);
    expect(all.filter((q) => q.required)).toHaveLength(11);
    for (const q of all) expect(q.ask && q.why && q.fix).toBeTruthy();
  });
  it("puts what is missing first and leaves out what it has no question for", () => {
    const all = [need("purpose", "met"), need("kind", "notChecked"), need("tests", "missing"), need("risks", "missing"), need("newer", "missing")];
    expect(needsOf(all, true).map((n) => n.id)).toEqual(["tests", "kind", "purpose"]);
    expect(needsOf(all, false).map((n) => n.id)).toEqual(["risks"]);
  });
  it("says all are there only when each one was seen", () => {
    expect(readyText([need("purpose", "met"), need("tests", "met")])).toBe("All 2 required things are there.");
    expect(readyText([need("purpose", "met"), need("tests", "notChecked")])).toBe("1 of 2 required things was not checked.");
    expect(readyText([need("purpose", "missing"), need("tests", "notChecked"), need("kind", "notChecked")])).toBe("1 of 3 required things is missing, 2 were not checked.");
  });
  it("counts on a card only required things known to be missing", () => {
    expect(missingText(undefined)).toBe("");
    expect(missingText([need("risks", "missing"), need("kind", "notChecked")])).toBe("");
    expect(missingText([need("tests", "missing"), need("secrets", "missing")])).toBe("2 required things missing");
  });
  it("keeps what GitHub said when it cannot be read again, and nothing older from the files", () => {
    const old = [need("protected", "met"), need("tests", "missing")];
    expect(keepGithub(old, [need("protected", "notChecked"), need("tests", "met")])).toEqual([need("protected", "met"), need("tests", "met")]);
    expect(keepGithub(old, [need("protected", "missing")])).toEqual([need("protected", "missing")]);
  });
  it("tells nothing of the answers under Hide private", () => {
    const all: Need[] = [{ ...need("tools", "missing", ["x"]), without: { state: "notChecked", detail: "" } }, need("tests", "missing", ["ci.yml"]), need("dataCare", "met"), { ...need("risks", "setAside", ["A toy"]), without: { state: "missing", detail: "None were found" } }];
    expect(hideAnswers(all).map((n) => [n.id, n.state, n.found.length])).toEqual([["tools", "notChecked", 0], ["tests", "missing", 0], ["risks", "missing", 0]]);
    expect(missingText(hideAnswers(all))).toBe("1 required thing missing");
  });
  it("does not ask for a .gitignore that is there", () => {
    expect(draw([need("secrets", "notChecked")])).not.toContain("Add .env");
    expect(draw([need("secrets", "missing")])).toContain("Add .env");
  });
  it("hides names under Hide private, and keeps the finding", () => {
    const needs = [need("tools", "missing", ["secret-tool"])];
    expect(draw(needs)).toContain("secret-tool");
    expect(draw(needs, { masked: true })).not.toContain("secret-tool");
    expect(draw(needs, { masked: true })).toContain("Looked");
  });
  it("lets only recommended things be set aside, and nothing before the saved answers were read", () => {
    const survey: Survey = { accepted: null, answers: {}, aside: {} };
    const needs = [need("tests", "missing"), need("risks", "missing"), need("decisions", "setAside", ["A toy"])];
    const out = draw(needs, { survey });
    expect(out).toContain("Set aside: Are the known risks");
    expect(out).not.toContain("Set aside: Do tests run");
    expect(out).toContain("Take back: Are the decisions");
    expect(out).toContain("A toy");
    expect(draw(needs)).not.toContain("Take back");
    expect(draw(needs, { survey, masked: true })).not.toMatch(/Take back|A toy|Answer the questions/);
  });
  it("leaves tests out of the count for documents, and offers no way to take that back", () => {
    const needs = [need("tests", "setAside"), need("kind", "met")];
    expect(readyText(needs)).toBe("All 1 required things are there.");
    expect(draw(needs, { survey: { accepted: null, answers: {}, aside: {} } })).not.toContain("Take back");
  });
  it("offers to fill the gaps only where something is missing and names may show", () => {
    const survey: Survey = { accepted: null, answers: {}, aside: {} };
    expect(draw([need("risks", "missing")], { survey })).toContain("Fill the gaps");
    expect(draw([need("risks", "notChecked")], { survey })).not.toContain("Fill the gaps");
    expect(draw([need("risks", "missing")], { survey, masked: true })).not.toContain("Fill the gaps");
  });
  it("says GitHub was not asked, but only for a project on GitHub", () => {
    expect(draw([need("protected", "notChecked")], { useGh: false })).toContain("GitHub was not asked");
    expect(draw([need("protected", "notChecked")])).not.toContain("GitHub PRs is off");
    expect(draw([need("purpose", "met")], { useGh: false })).not.toContain("GitHub PRs is off");
  });
});
