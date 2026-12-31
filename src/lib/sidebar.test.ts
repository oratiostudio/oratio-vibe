import { describe, expect, it, vi } from "vitest";
import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { Sidebar, type View } from "../components/Sidebar";
import { readRunnerOn } from "./useRunnerOn";

const html = (view: View, runnerOn = false, current = true) => renderToStaticMarkup(createElement(Sidebar, { view, current, counts: {}, runnerOn, onSelect: () => {} }));

describe("sidebar", () => {
  it("keeps Agents and Timeline under Advanced until asked, or while one is open", () => {
    expect(html("home")).not.toContain("Timeline");
    expect(html("home")).toContain("Advanced");
    for (const t of ["Agents", "Timeline"]) expect(html("agents")).toContain(t);
  });

  it("offers Live only while the runner is on, or while it is the open page", () => {
    expect(html("home")).not.toContain(">Live<");
    expect(html("home", true)).toContain(">Live<");
    expect(html("live")).toContain(">Live<");
  });

  it("reads any failure to find out as off", async () => {
    expect(await readRunnerOn(() => Promise.reject(new Error("no")))).toBe(false);
    expect(await readRunnerOn(() => { throw new Error("no"); })).toBe(false);
    expect(await readRunnerOn(() => Promise.resolve(true))).toBe(true);
  });
});

describe("the side bar's icons and fold", () => {
  it("gives every entry an icon and a button that folds it", () => {
    const out = html("home");
    expect(out).toContain("Fold the menu to icons");
    expect(out.match(/<svg/g)?.length).toBeGreaterThanOrEqual(5);
    expect(out).not.toContain("side folded");
  });
  it("comes back folded when this window folded it, with the names as tooltips", () => {
    vi.stubGlobal("localStorage", { getItem: () => "1", setItem: () => {} });
    const out = html("home");
    vi.unstubAllGlobals();
    expect(out).toContain('class="side folded"');
    expect(out).toContain('title="Projects"');
    expect(out).toContain("Show the menu names");
  });
});
