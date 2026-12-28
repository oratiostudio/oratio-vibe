import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { QualityBody, QualityView } from "../components/QualityView";
import { GROUPS, viewsOf } from "./projectTabs";
import type { Quality } from "./quality";
import type { Project } from "./types";

// Every piece of repository text here says "llama", so one match is one leak.
const page: Quality = {
  kind: "web", file: "docs/QUALITY.md", unread: null, others: 2, template: "- [ ] WEB-SEC1\n",
  checks: [
    { id: "WEB-SEC1", area: "security", text: "Served over HTTPS.", said: "done", note: "llama curl", cut: true, line: 3 },
    { id: "WEB-PRIV1", area: "privacy", text: "Says what is kept.", said: "notDone", note: null, cut: false, line: 5 },
    { id: "WEB-SPEED1", area: "speed", text: "Fast.", said: "missing", note: null, cut: false, line: null },
  ],
};
const nothing = () => {};
const html = (q: Quality, masked = false) => renderToStaticMarkup(createElement(QualityBody, { page: q, masked, onReadiness: nothing }));

describe("the Quality bar page", () => {
  it("shows the checks of the kind and what the project says", () => {
    const out = html(page);
    for (const t of ["Website or web app", "1 of 3 checks are ticked. 2 are not.", "not counted", "Security", "Served over HTTPS.", "Done, says the project", "llama curl", "Shortened", "lines that are missing from docs/QUALITY.md", "docs/QUALITY.md:3", "Not done", "Not mentioned", "Copy template"]) expect(out).toContain(t);
    expect(out).not.toContain("Accessibility");
  });
  it("says when the kind is not known", () => {
    const out = html({ kind: null, file: null, unread: null, checks: [], others: 0, template: "" });
    expect(out).toContain("kind of app is not known");
    expect(out).toContain("Open Readiness");
    expect(out).not.toContain("Copy template");
  });
  it("says when there is no file, and why one was not read", () => {
    const none = { ...page, file: null, checks: page.checks.map((c) => ({ ...c, said: "missing" as const, note: null, cut: false, line: null })) };
    expect(html(none)).toContain("no QUALITY.md or docs/QUALITY.md yet");
    const link = html({ ...none, file: "QUALITY.md", unread: "link", template: "- [ ] WEB-SEC1\n" });
    expect(link).toContain("QUALITY.md was not read: it is a link");
    expect(link).toContain("Not read");
    expect(link).not.toContain("Copy template");
    expect(link).not.toContain("checks are ticked");
  });
  it("hides the file's text under Hide private and keeps what is ticked", () => {
    const out = html(page, true);
    expect(out).not.toMatch(/llama|QUALITY\.md:/);
    for (const t of ["Private item", "Done, says the project", "1 of 3 checks"]) expect(out).toContain(t);
  });
  it("counts in words that fit, and offers to show notes only when there are some", () => {
    expect(html({ ...page, checks: page.checks.slice(0, 2) })).toContain("1 of 2 checks are ticked. 1 is not.");
    expect(html({ ...page, checks: page.checks.slice(0, 1) })).not.toMatch(/ (is|are) not\./);
    expect(html({ ...page, checks: page.checks.map((c) => ({ ...c, note: null })) }, true)).not.toContain("read the file");
    expect(html(page, true)).toContain("read the file");
  });
  it("is in Plan, and reads nothing of a repository that is not checked out", () => {
    expect(viewsOf(GROUPS[0], false)).toContain("quality");
    const p = { path: "remote:o/r", remoteOnly: true } as Project;
    expect(renderToStaticMarkup(createElement(QualityView, { p, masked: false, onReadiness: nothing }))).toContain("not checked out here");
  });
});
