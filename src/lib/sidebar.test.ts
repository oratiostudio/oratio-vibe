import { describe, expect, it } from "vitest";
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
