import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { DiscoveryBody, DiscoveryView } from "../components/DiscoveryView";
import { discoveryCards, type Discovery } from "./discovery";
import { GROUPS, viewsOf } from "./projectTabs";
import type { Project } from "./types";

// Every piece of repository text here says "llama", so one match is one leak.
const page: Discovery = {
  file: "docs/DISCOVERY.md", unread: null,
  parts: [
    { part: "user", text: "Llama farmers", cut: false, line: 3 },
    { part: "problem", text: "- lost llama\n- late llama", cut: true, line: 5 },
    { part: "evidence", text: null, cut: false, line: 9 },
    { part: "assumption", text: null, cut: false, line: null },
    { part: "test", text: "Ask a llama", cut: false, line: 11 },
  ],
};
const empty: Discovery = { file: null, unread: null, parts: page.parts.map((e) => ({ ...e, text: null, cut: false, line: null })) };
const html = (p: Discovery, masked = false) => renderToStaticMarkup(createElement(DiscoveryBody, { page: p, masked }));

describe("the Discovery page", () => {
  it("shows each part, where it was read and what is missing", () => {
    const out = html(page);
    for (const t of ["Target user", "Llama farmers", "docs/DISCOVERY.md:3", "- lost llama\n- late llama", "Shortened", "nothing below its heading", "no heading “Riskiest assumption”", "Cheapest way to try it", "Ask a llama", "Copy template"]) expect(out).toContain(t);
  });
  it("points to the file that is there, so that no second one hides it", () => {
    expect(html(page)).toContain("add the headings that are missing to docs/DISCOVERY.md, and make no second file");
    expect(html(empty)).toContain("Template for DISCOVERY.md");
    const headed = { ...page, parts: page.parts.map((e) => ({ ...e, line: 1 })) };
    expect(html(headed)).toContain("write below the empty headings in docs/DISCOVERY.md");
  });
  it("says what to do when there is no file, with the template", () => {
    const out = html(empty);
    for (const t of ["no DISCOVERY.md or docs/DISCOVERY.md yet", "Not written down.", "## Riskiest assumption", "Copy template"]) expect(out).toContain(t);
  });
  it("says why a file was not read, and offers no template over it", () => {
    const out = html({ ...empty, file: "DISCOVERY.md", unread: "link" });
    expect(out).toContain("DISCOVERY.md was not read: it is a link");
    expect(out).toContain("Not read.");
    expect(out).not.toContain("Copy template");
  });
  it("offers no template when every part is written", () => {
    const full = { ...page, parts: page.parts.map((e) => ({ ...e, text: "x", line: 1 })) };
    expect(html(full)).not.toContain("Copy template");
  });
  it("hides the file's text under Hide private and keeps what is missing", () => {
    const out = html(page, true);
    expect(out).not.toMatch(/llama farmers|lost llama|ask a llama|DISCOVERY\.md:/i);
    expect(out).toContain("Private item");
    expect(discoveryCards(page, true)[2].none).toBe("Not written down: there is nothing below its heading.");
  });
  it("is in Plan, and reads nothing of a repository that is not checked out", () => {
    expect(viewsOf(GROUPS[0], false)).toContain("discovery");
    const p = { path: "remote:o/r", remoteOnly: true } as Project;
    expect(renderToStaticMarkup(createElement(DiscoveryView, { p, masked: false }))).toContain("not checked out here");
  });
});
