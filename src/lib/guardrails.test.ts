import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { GuardrailsCard } from "../components/GuardrailsView";
import { guardProblem, headline, loginText, QUESTIONS, settingsUrl, stepsOf, type Answered, type Guardrails } from "./guardrails";

const IDS = Object.keys(QUESTIONS);
const card = (state: (id: string) => Answered, o: Partial<Guardrails> = {}): Guardrails => ({
  github: "ok", note: null, slug: "o/app", branch: "main", answers: IDS.map((id) => ({ id, state: state(id), detail: id === "checks" ? "1 check" : "" })),
  checks: ["hidden-check"], youBypass: false, admin: false, changes: [], warning: null, ...o,
});
const draw = (g: Guardrails, masked = false) => renderToStaticMarkup(createElement(GuardrailsCard, { g, masked }));

describe("guardrails", () => {
  it("says that all are on only when every answer is yes", () => {
    expect(headline(card(() => "yes"))).toBe("All guardrails are on.");
    expect(headline(card((id) => (id === "checks" ? "no" : "yes")))).toBe("1 of 7 is off.");
    expect(headline(card((id) => (id === "checks" ? "no" : "unknown")))).toBe("1 of 7 is off, 6 are not known.");
    expect(headline(card((id) => (id === "checks" ? "unknown" : "yes")))).toBe("1 is not known.");
  });
  it("puts a login that can get around the rules before the answers", () => {
    const html = draw(card(() => "yes", { youBypass: true, admin: true }));
    expect(html.indexOf("can get around the rules")).toBeGreaterThan(0);
    expect(html.indexOf("can get around the rules")).toBeLessThan(html.indexOf(QUESTIONS.protected.ask));
    expect(loginText(card(() => "yes", { admin: true }))).toContain("change or remove the rules");
    expect(loginText(card(() => "yes", { youBypass: null, admin: null }))).toBe("");
  });
  it("gives steps for what is off or not known, and none for what is on", () => {
    expect(draw(card(() => "yes"))).not.toContain("Open settings");
    const off = draw(card(() => "no"));
    for (const id of IDS) expect(off).toContain(QUESTIONS[id].steps);
    const unknown = draw(card(() => "unknown"));
    expect(unknown).toContain("If it is off");
    expect(unknown).not.toContain(QUESTIONS.checks.why);
  });
  it("links only to the repository on GitHub", () => {
    const a = { id: "protected", state: "no", detail: "" } as const;
    expect(settingsUrl(card(() => "no"), a)).toBe("https://github.com/o/app/settings/rules");
    expect(settingsUrl(card(() => "no", { slug: null }), a)).toBeNull();
  });
  it("gives other steps where the usual ones do not fit", () => {
    const of = (cause: string) => stepsOf({ id: "noBypass", state: "no", detail: "", cause });
    expect(of("classic")).toMatchObject({ page: "settings/branches" });
    expect(of("plan").steps).toContain("paid plan");
    expect(of("noRules").steps).toContain("First add a ruleset");
    expect(of("").steps).toBe(QUESTIONS.noBypass.steps);
  });
  it("says why nothing was read", () => {
    const g = card(() => "yes", { github: "notSignedIn", note: "Not checked: gh is not signed in to GitHub", answers: [] });
    expect(draw(g)).toContain("not signed in");
    expect(draw(g)).not.toContain("All guardrails");
    expect(guardProblem(g)).toBe("failed");
    expect(guardProblem(card(() => "yes"))).toBeUndefined();
    expect(guardProblem(card(() => "yes", { github: "off" }))).toBeUndefined();
  });
  it("hides the names of checks and the folder of a private project", () => {
    const g = card(() => "yes", { warning: "/hidden/x" });
    expect(draw(g)).toContain("hidden-check");
    expect(draw(g, true)).not.toContain("hidden-check");
    expect(draw(g, true)).not.toContain("hidden/x");
  });
  it("lists what changed", () => {
    const g = card(() => "yes", { changes: [{ at: "2026-12-01T00:00:00Z", id: "checks", from: "yes", to: "no" }] });
    expect(draw(g)).toContain("From yes to no");
  });
});
