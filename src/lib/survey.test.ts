import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { QuestionForm } from "../components/Survey";
import { answerText, asked, nextOpen, openCount, startLabel, startText, step, type Survey, type SurveyAnswer } from "./survey";

const a = (choice: string | null, text: string | null = null): SurveyAnswer => ({ choice, text, at: "2026-12-24T00:00:00Z" });
const s = (answers: Record<string, SurveyAnswer> = {}): Survey => ({ accepted: "2026-12-24T00:00:00Z", answers, aside: {} });
const ids = (x: Survey) => asked(x).map((q) => q.id);

describe("survey", () => {
  it("asks how data is protected only when it keeps some, an own answer included", () => {
    expect(ids(s())).toEqual(["kind", "runs", "tools", "data", "secrets"]);
    expect(ids(s({ data: a("none") }))).not.toContain("dataCare");
    expect(ids(s({ data: a("payments") }))).toEqual(["kind", "runs", "tools", "data", "dataCare", "dataAccess", "secrets"]);
    expect(ids(s({ data: a(null, "Photos") }))).toContain("dataAccess");
  });
  it("goes to the next question without an answer, and round to a skipped one", () => {
    const some = s({ runs: a("own"), tools: a("none"), data: a("none"), secrets: a("none") });
    expect(nextOpen(s(), null)).toBe("kind");
    expect(nextOpen(s({ kind: a("web"), runs: a("own") }), "kind")).toBe("tools");
    expect(nextOpen(some, "secrets")).toBe("kind");
    expect(nextOpen(s({ ...some.answers, kind: a("web") }), "kind")).toBeNull();
    expect(step(s(), "kind", -1)).toBeNull();
    expect(step(s(), "secrets", 1)).toBeNull();
    expect(step(s(), "runs", 1)).toBe("tools");
  });
  it("says how far it is", () => {
    expect(startLabel(s())).toBe("Answer the questions");
    expect(startLabel(s({ kind: a("web") }))).toBe("Go on answering");
    expect(startText(s({ kind: a("web") }))).toBe("1 of 5 questions answered.");
    const all = s(Object.fromEntries(["kind", "runs", "tools", "data", "secrets"].map((k) => [k, a("none")])));
    expect(openCount(all)).toBe(0);
    expect(startText(all)).toBe("All 5 questions are answered.");
  });
  it("shows the choices, the recommended one marked, and the earlier answer picked", () => {
    const q = asked(s()).find((x) => x.id === "secrets")!;
    const draw = (x: Survey) => renderToStaticMarkup(createElement(QuestionForm, { q, survey: x, busy: false, error: null, onSkip: () => {}, onSave: () => {} }));
    expect(draw(s()).match(/Recommended/g)).toHaveLength(1);
    expect(draw(s())).not.toContain("checked");
    expect(draw(s({ secrets: a("env") }))).toContain("checked");
    expect(draw(s({ secrets: a(null, "On paper") }))).toContain("On paper");
    expect(answerText(q, a("env"))).toBe("In a .env file that Git ignores");
    expect(answerText(q, a(null, "On paper"))).toBe("On paper");
  });
});
