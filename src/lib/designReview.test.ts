import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { DesignReviewBody, DesignReviewView, ScreensBody } from "../components/DesignReviewView";
import { approvable, isOther, whenDecoded, type Review, type Screens } from "./designReview";
import { GROUPS, viewsOf } from "./projectTabs";
import type { Project } from "./types";

// Every piece of repository text here says "llama", so one match is one leak.
const p = { path: "/x", items: [{ rowId: "CA2", text: "CA2 Feed the llama" }] } as unknown as Project;
const review: Review = {
  flows: { found: true, unread: null, more: false, flows: [
    { name: "Order a llama", who: "llama farmer", goal: "llama on time", steps: ["Open llama page", "Pick llama"], more: true, line: 3 },
    { name: "Return llama", who: null, goal: null, steps: [], more: false, line: 9 },
  ] },
  changes: [{ item: "CA2", state: "changed" }, { item: "CA9", state: "approved" }], unread: null, others: 2,
};
const none: Review = { flows: { found: false, unread: null, flows: [], more: false }, changes: [], unread: null, others: 0 };
const html = (r: Review, masked = false) => renderToStaticMarkup(createElement(DesignReviewBody, { p, review: r, masked, onChanged: () => {} }));
const set: Screens = { images: [{ name: "a.png", src: "data:image/png;base64,AAAA" }], skipped: [], digest: "d", state: "open" };
const screens = (s: Partial<Screens>) => renderToStaticMarkup(createElement(ScreensBody, { item: "CA2", set: { ...set, ...s }, busy: false, onApprove: () => {}, onWithdraw: () => {} }));

describe("the Design review page", () => {
  it("shows each flow and what is missing", () => {
    const out = html(review);
    for (const t of ["Order a llama", "Who: llama farmer", "Goal: llama on time", "<li>Pick llama</li>", "says more here", "docs/FLOWS.md:3", "Not written down: who, goal, steps.", "Copy template"]) expect(out).toContain(t);
  });
  it("shows each change with its item and state", () => {
    const out = html(review);
    for (const t of ["Feed the llama", "needs approval again", "CA9: No item of this project has this id", "✓ Approved", "Not shown: 2 in docs/screens"]) expect(out).toContain(t);
  });
  it("says what to do when nothing is there, and why something was not read", () => {
    for (const t of ["no docs/FLOWS.md yet", "Template for docs/FLOWS.md", "## Name of the first flow", "No screens yet"]) expect(html(none)).toContain(t);
    const out = html({ ...none, flows: { ...none.flows, found: true, unread: "link" }, unread: "link" });
    for (const t of ["docs/FLOWS.md was not read: it is a link", "docs/screens was not read: it is a link"]) expect(out).toContain(t);
    expect(out).not.toContain("Copy template");
    expect(html({ ...none, flows: { ...none.flows, found: true } })).toContain("names no flow");
  });
  it("hides the project's text and offers no screens under Hide private", () => {
    const out = html(review, true);
    expect(out).not.toMatch(/llama|FLOWS\.md:|Show screens/i);
    for (const t of ["Private item", "2 steps", "CA2", "needs approval again"]) expect(out).toContain(t);
    expect(html(review)).toContain("Show screens");
  });
  it("offers approval only for screens that are all shown", () => {
    expect(screens({})).toContain('src="data:image/png;base64,AAAA"');
    expect(screens({})).toContain("Approve these screens");
    expect(screens({})).not.toContain("Withdraw");
    const part = screens({ digest: null, skipped: [{ name: "b.svg", why: "notPng" }] });
    expect(part).toContain("<code>b.svg</code>: it is not a whole, still PNG image");
    expect(part).not.toContain("Approve these");
    expect(screens({ state: "approved" })).toContain("Withdraw approval");
    expect(screens({ state: "approved" })).not.toContain("Approve these");
    for (const t of ["Withdraw approval", "Approve these"]) expect(screens({ state: "changed" })).toContain(t);
    expect(screens({ state: "unknown" })).not.toMatch(/<button/);
  });
  it("approves only what was drawn, and never swaps other screens in unseen", () => {
    expect(approvable(set, new Set())).toBeNull();
    expect(approvable(set, new Set(["a.png"]))).toBe("d");
    expect(approvable({ ...set, digest: null }, new Set(["a.png"]))).toBeNull();
    expect(approvable({ ...set, state: "approved" }, new Set(["a.png"]))).toBeNull();
    expect(screens({})).toMatch(/<button[^>]*disabled[^>]*>.*Approve these/);
    expect(isOther(set, { ...set, state: "approved" })).toBe(false);
    expect(isOther(set, { ...set, digest: "e" })).toBe(true);
    expect(isOther(set, { ...set, digest: null })).toBe(true);
  });
  it("is in Plan, and reads nothing of a repository that is not checked out", () => {
    expect(viewsOf(GROUPS[0], false)).toContain("design");
    const remote = { ...p, remoteOnly: true } as Project;
    expect(renderToStaticMarkup(createElement(DesignReviewView, { p: remote, masked: false }))).toContain("not checked out here");
  });
});

describe("an image counts as seen", () => {
  const run = async (decode: () => Promise<void>) => {
    const said: string[] = [];
    void whenDecoded({ decode }, () => said.push("drawn"), () => said.push("broken"));
    await new Promise((r) => setTimeout(r, 0));
    return said;
  };
  it("only once it is decoded", async () => {
    expect(await run(() => Promise.resolve())).toEqual(["drawn"]);
    expect(await run(() => Promise.reject(new Error("no")))).toEqual(["broken"]);
    expect(await run(() => new Promise<void>(() => {}))).toEqual([]);
  });
});
