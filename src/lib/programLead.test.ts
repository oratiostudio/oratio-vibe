import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { LeadPanel, LeadSettings, LeadText } from "../components/ProgramLead";
import { chosenOf, holdsPrivate, LEAD_OFF, leadAsk, leadText, type Lead } from "./programLead";
import type { Project } from "./types";
import type { Work } from "./work";

const NOW = Date.parse("2026-12-24T12:00:00Z");
const project = (name: string, visibility = "public", o: object = {}) => ({
  path: `/r/${name}`, name, git: true, gh: "ok", remote: `https://github.com/o/${name}`, items: [], lastCommitTs: NOW / 1000,
  prs: [{ number: 3, title: `Title of ${name}`, isDraft: false, updatedAt: "2026-12-01T12:00:00Z", author: "me", branch: "b", url: "" }],
  manifest: { state: "valid", value: { visibility } }, ...o,
}) as unknown as Project;
const on = (...names: string[]): Lead => ({ on: true, model: "sonnet", projects: names.map((x) => `/r/${x}`), damaged: false });
const none = () => {};

describe("program lead", () => {
  it("uses no project while it is off, and only the chosen ones when on", () => {
    const all = [project("a"), project("b")];
    expect(chosenOf(all, { ...on("a"), on: false })).toEqual([]);
    expect(chosenOf(all, on("a", "gone")).map((p) => p.name)).toEqual(["a"]);
  });
  it("says how it is set", () => {
    expect(leadText(LEAD_OFF, 0)).toBe("Off.");
    expect(leadText(on(), 0)).toBe("On, but no project is chosen yet.");
    expect(leadText(on("a"), 1)).toBe("On for 1 project, with Sonnet.");
    expect(leadText(on("a", "b"), 1, "Group")).toBe("On for 2 projects, with Sonnet. 1 of them is shown here in Group.");
    expect(leadText(on("a", "b"), 0)).toContain("None of them are shown here.");
    expect(leadText({ ...LEAD_OFF, damaged: true }, 0)).toContain("it is off");
  });
  it("asks with the stuck rows of the chosen projects, and with nothing of a repository without a project", () => {
    const work = { generation: 1, sessions: { found: null, error: null, readAt: 1 }, runner: { found: { list: [{ path: null, id: 1, repository: "o/secret", itemId: "", state: "failed", pr: null, updatedAt: 0 }], truncated: false }, error: null, readAt: 1 } } as Work;
    const asked = leadAsk([project("a"), project("local", "public", { gh: "no-remote", prs: [] })], {}, work, true, true, {}, 7, NOW);
    expect(asked.projects).toEqual([
      { path: "/r/a", name: "a", head: null, online: true, stuck: ["Quiet: PR #3 Title of a, not touched for 23 days"] },
      { path: "/r/local", name: "local", head: null, online: false, stuck: [] },
    ]);
    expect(asked.gaps).toEqual(["Pull requests or checks were not read in full for 1 project."]);
    expect(JSON.stringify(asked)).not.toContain("secret");
  });
  it("says that a project that is turned on is not in the text", () => {
    const gaps = (absent: number) => leadAsk([project("a")], {}, null, false, false, {}, 7, NOW, absent).gaps;
    expect(gaps(0).join()).not.toContain("turned on");
    expect(gaps(1)[0]).toBe("1 more project is turned on and not in this: not shown on Home now, or not read.");
    expect(gaps(2)[0]).toContain("2 more projects are turned on");
  });
  it("counts a made text as private when a project in it is private or gone", () => {
    const made = { text: "", projects: ["/r/a"] };
    expect(holdsPrivate(null, [])).toBe(false);
    expect(holdsPrivate(made, [project("a")])).toBe(false);
    expect(holdsPrivate(made, [project("a", "private")])).toBe(true);
    expect(holdsPrivate(made, [])).toBe(true);
  });
  it("offers the preview only when a chosen project is shown, and says that nothing is sent", () => {
    const draw = (lead: Lead, here: number) => renderToStaticMarkup(createElement(LeadPanel, { lead, here, error: null, onSettings: none, onPreview: none }));
    expect(draw(LEAD_OFF, 0)).toContain("Set up");
    expect(draw(LEAD_OFF, 0)).not.toContain("Preview text");
    expect(draw(on("a"), 1)).toContain("Preview text");
    expect(draw(on("a"), 1)).toContain("nothing is sent");
  });
  it("lists every project unticked at first, with who can see it, and those that are gone", () => {
    const draw = (lead: Lead, hidePrivate = false) => renderToStaticMarkup(createElement(LeadSettings, { lead, all: [project("b", "private"), project("a"), project("c", "unknown")], scanning: false, busy: false, error: null, hidePrivate, onChange: none }));
    expect(draw(LEAD_OFF)).not.toContain('checked=""');
    expect(draw(LEAD_OFF).match(/private or not known to be public/g)).toHaveLength(2);
    expect(draw(LEAD_OFF)).not.toContain("not among the projects");
    expect(draw(on("a", "gone"))).toContain("/r/gone");
    expect(draw(on("a", "gone"), true)).not.toContain("/r/gone");
  });
  it("shows the whole text, or none of it while a private project is hidden", () => {
    const draw = (hidden: boolean, error: string | null = null) => renderToStaticMarkup(createElement(LeadText, { preview: { text: "Secret <b>title</b>", projects: ["/r/a"] }, error, hidden }));
    expect(draw(false)).toContain("Secret &lt;b&gt;title&lt;/b&gt;");
    expect(draw(true)).not.toContain("Secret");
    expect(draw(true, "/r/secret")).not.toContain("secret");
  });
});
