import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { AboutForm, Done, Files } from "../components/NewProject";
import { emptyAbout, missing, moved, nextSteps, wrote, type About, type Draft } from "./newProject";

const full: About = { name: "Bakery", purpose: "Bread", users: "The street", notFor: "Delivery", goals: [{ text: "Fast", check: "A minute" }] };
const draft: Draft = { digest: "x", envOpen: false, files: [{ path: "GOALS.md", text: "# Goals <b>", there: null }, { path: "docs/DESIGN.md", text: "secret draft", there: "PRD.md" }, { path: "AGENTS.md", text: "", there: "AGENTS.md" }] };

describe("new project", () => {
  it("says what is still to fill in", () => {
    expect(missing(emptyAbout())).toEqual(["the name", "what it is for", "who uses it", "what it will not do", "a goal or its check"]);
    expect(missing(full)).toEqual([]);
    expect(missing({ ...full, goals: [...full.goals, { text: "Safe", check: " " }] })).toEqual(["a goal or its check"]);
    expect(renderToStaticMarkup(createElement(AboutForm, { about: { ...full, users: "" }, onChange: () => {} }))).toContain("Still to fill in: who uses it.");
  });
  it("asks only for what the picked files need", () => {
    const some = emptyAbout("app");
    expect(missing(some, ["RISKS.md"])).toEqual([]);
    expect(missing(some, ["GOALS.md"])).toEqual(["a goal or its check"]);
    const html = renderToStaticMarkup(createElement(AboutForm, { about: some, only: ["docs/DESIGN.md"], onChange: () => {} }));
    expect(html).toContain("Who uses it?");
    expect(html).not.toContain("Goal 1");
  });
  it("knows when closing would lose something", () => {
    expect(wrote(emptyAbout("app"), "app")).toBe(false);
    expect(wrote({ ...emptyAbout("app"), name: "App" }, "app")).toBe(true);
    expect(wrote({ ...emptyAbout("app"), goals: [{ text: "", check: "x" }] }, "app")).toBe(true);
  });
  it("takes the name of another folder unless it was changed", () => {
    expect(moved({ ...full, name: "bakery" }, "bakery", "shop")).toEqual({ ...full, name: "shop" });
    expect(moved(full, "bakery", "shop").name).toBe("Bakery");
    expect(moved(emptyAbout(), "", "shop").name).toBe("shop");
  });
  it("shows each new file as text, and names those that are kept", () => {
    const html = renderToStaticMarkup(createElement(Files, { draft }));
    expect(html).toContain("# Goals &lt;b&gt;");
    expect(html).toContain("Used in place of docs/DESIGN.md");
    expect(html).not.toContain("secret draft");
    expect(html.match(/<details>/g)).toHaveLength(1);
    expect(renderToStaticMarkup(createElement(Files, { draft: { ...draft, files: draft.files.slice(1) } }))).toContain("nothing to create");
  });
  it("lists what is left for the owner", () => {
    const steps = nextSteps(["GOALS.md"], { remote: null }, false, true).map((s) => s.text + (s.command ?? "")).join("\n");
    expect(steps).toMatch(/git add GOALS.md\ngit commit[^]*Create an empty repository[^]*runs the tests/);
    const docs = nextSteps([], { remote: "x" }, true, false).map((s) => s.text + (s.command ?? "")).join("\n");
    expect(docs).toContain("git push");
    expect(docs).toContain("Folder to scan");
    expect(steps).not.toContain("Folder to scan");
    expect(docs).not.toMatch(/git add|runs the tests/);
  });
  it("tells when it stopped half way", () => {
    const html = renderToStaticMarkup(createElement(Done, { made: { created: ["GOALS.md"], error: "RISKS.md: no space", notNoted: "locked" }, steps: nextSteps(["GOALS.md"], { remote: null }, false, true, true) }));
    expect(html).toContain("Not every file could be created");
    expect(html).toContain("Created before that: GOALS.md");
    expect(html).toContain("has no line about them: locked");
    expect(html).toContain("Git does not ignore .env yet");
  });
});
