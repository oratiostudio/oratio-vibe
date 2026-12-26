import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { Settings } from "../components/Settings";
import { Ring } from "../components/ui";

const settings = (o: Partial<Parameters<typeof Settings>[0]> = {}) =>
  renderToStaticMarkup(createElement(Settings, { useGh: true, canGh: true, hideAmounts: false, hidePrivate: false, onGh: () => {}, onAmounts: () => {}, onPrivate: () => {}, ...o }));

describe("Settings page", () => {
  it("has the three settings from the old top bar, each with a caption", () => {
    const html = settings();
    for (const label of ["GitHub PRs", "Hide amounts", "Hide private"]) expect(html).toContain(label);
    expect((html.match(/class="setrow"/g) ?? []).length).toBe(3);
  });
  it("disables GitHub PRs until a folder is scanned, and says why", () => {
    const html = settings({ canGh: false });
    expect(html).toContain("Choose a folder and scan it first.");
    expect(html).toMatch(/<input[^>]*disabled[^>]*>/);
  });
});

describe("Ring", () => {
  it("names the counts in its label when it is split by state", () => {
    const html = renderToStaticMarkup(createElement(Ring, { percent: 75, counts: { done: 18, partial: 6, todo: 0, blocked: 4 } }));
    expect(html).toContain("75% done: 18 done, 6 now, 4 blocked, 0 next");
    expect((html.match(/<circle/g) ?? []).length).toBe(4);
  });
  it("draws one arc and the old label without counts", () => {
    const html = renderToStaticMarkup(createElement(Ring, { percent: 40 }));
    expect(html).toContain('aria-label="40% done"');
    expect((html.match(/<circle/g) ?? []).length).toBe(2);
  });
  it("draws no arc when there is no roadmap", () => {
    const html = renderToStaticMarkup(createElement(Ring, { percent: 0, empty: true }));
    expect(html).toContain("No roadmap items found");
    expect((html.match(/<circle/g) ?? []).length).toBe(1);
  });
});
