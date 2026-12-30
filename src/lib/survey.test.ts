import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { SuggestedAnswers } from "../components/SuggestedAnswers";
import { QuestionForm } from "../components/Survey";
import { answerText, asked, isAnswered, isChanged, namesOf, nextOpen, openCount, split, startLabel, startText, step, unansweredText, type Survey, type SurveyAnswer, type WaitingAnswer } from "./survey";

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
  it("asks which programs when the answer is yes, and again for a yes without names", () => {
    const q = asked(s()).find((x) => x.id === "tools")!;
    const yes = s({ tools: a("some") }), named = s({ tools: { ...a("some"), names: ["gh", "Docker"] } });
    const draw = (x: Survey) => renderToStaticMarkup(createElement(QuestionForm, { q, survey: x, busy: false, error: null, onSkip: () => {}, onSave: () => {} }));
    expect(draw(s())).not.toContain("Which ones?");
    expect(draw(yes)).toContain("Which ones?");
    expect(draw(named)).toContain("gh\nDocker");
    expect([isAnswered(yes, q), isAnswered(named, q)]).toEqual([false, true]);
    expect(nextOpen(yes, "runs")).toBe("tools");
    expect(answerText(q, named.answers.tools)).toBe("Yes: gh, Docker");
    expect(namesOf(" gh \n\nDocker, gh")).toEqual(["gh", "Docker"]);
    expect(namesOf("OBS Studio, optional, gh,(Optional)\nDocker, optional thing")).toEqual(["OBS Studio optional", "gh (Optional)", "Docker", "optional thing"]);
  });
  it("does not ask documents where they run", () => {
    expect(ids(s({ kind: a("docs") }))).toEqual(["kind", "tools", "data", "secrets"]);
    expect(nextOpen(s({ kind: a("docs") }), "kind")).toBe("tools");
  });
  it("knows when leaving would lose something", () => {
    expect(isChanged(undefined, null, "", "")).toBe(false);
    expect(isChanged(undefined, "own", " ", "")).toBe(false);
    expect(isChanged(undefined, "own", "A box", "")).toBe(true);
    expect(isChanged(undefined, "web", "", "")).toBe(true);
    expect(isChanged(a("web"), "web", "", "")).toBe(false);
    expect(isChanged(a("web"), "docs", "", "")).toBe(true);
    expect(isChanged(a(null, "Decisions"), "own", "Decisions ", "")).toBe(false);
    expect(isChanged(a(null, "Decisions"), "own", "", "")).toBe(true);
    expect(isChanged(a(null, "Decisions"), "docs", "Decisions", "")).toBe(true);
    const some = { ...a("some"), names: ["gh", "Docker"] };
    expect(isChanged(some, "some", "", "gh, Docker\n")).toBe(false);
    expect(isChanged(some, "some", "", "gh")).toBe(true);
    expect(isChanged(a("some"), "some", "", "")).toBe(false);
  });
  it("asks what to do with an answer that is not saved", () => {
    const q = asked(s())[0];
    const draw = (x: Survey, leaving?: { discard: () => void; stay: () => void }) => renderToStaticMarkup(createElement(QuestionForm, { q, survey: x, busy: false, error: null, onBack: () => {}, onSkip: () => {}, onSave: () => {}, leaving }));
    const go = { discard: () => {}, stay: () => {} };
    expect(draw(s({ kind: a("web") }))).not.toMatch(/not saved|Keep editing/);
    expect(draw(s({ kind: a("web") }), go)).toMatch(/This answer is not saved.*Save.*Do not save.*Keep editing/);
    expect(draw(s({ kind: a("web") }), go)).not.toMatch(/>Next<|>Back</);
    expect(draw(s(), go)).toContain("It is not complete");
    expect(draw(s({ kind: a(null, "x".repeat(501)) }), go)).toContain("It is too long");
  });
});

describe("the flag on an unfinished survey", () => {
  it("says how many, and no number under Hide private", () => {
    expect(unansweredText(1, false)).toBe("1 question unanswered");
    expect(unansweredText(5, false)).toBe("5 questions unanswered");
    expect(unansweredText(5, true)).toBe("Questions unanswered");
  });
  it("keeps what an AI tool filled in apart from what only the owner can answer", () => {
    const w = (question: string, choice: string): WaitingAnswer => ({ question, choice, text: null, names: [], why: "package.json lists react" });
    const out = split(s({ tools: a("none") }), [w("kind", "web"), w("tools", "none"), w("data", "personal")]);
    expect(out.filled.map((f) => f.q.id)).toEqual(["kind", "data"]);
    expect(out.yours.map((q) => q.id)).toEqual(["runs", "dataCare", "dataAccess", "secrets"]);
    const draw = (x: Survey) => renderToStaticMarkup(createElement(SuggestedAnswers, { survey: x, ai: { on: true, waiting: [w("kind", "web")] }, name: "app", onAllow: async () => {}, onConfirm: async () => {}, onAsk: () => {}, onReread: () => {} }));
    expect(draw(s())).toContain("package.json lists react");
    expect(draw(s())).toContain("Confirm this answer");
    expect(draw(s())).toContain("Only you can answer");
    expect(draw({ ...s(), accepted: null })).not.toContain("Confirm this answer");
  });

});
