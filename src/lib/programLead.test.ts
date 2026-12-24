import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { LeadPanel, LeadSettings, LeadText } from "../components/ProgramLead";
import { chosenOf, holdsPrivate, LEAD_OFF, leadAsk, leadText, leftText, noSend, type Lead, type LeadStatus } from "./programLead";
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
  const idle: LeadStatus = { note: null, running: false, failed: null, left: 5, next: null };
  const noted: LeadStatus = { ...idle, note: { text: "Secret <i>note</i>\nline two", at: NOW / 1000 - 3600, model: "opus", days: 7, projects: ["/r/a"] } };
  it("offers a note only when a chosen project is shown, and says when it is sent", () => {
    const draw = (lead: Lead, here: number, status = idle, o: object = {}) => renderToStaticMarkup(createElement(LeadPanel, { facts: [], start: [], onOpen: none, known: true, lead, status, here, error: null, hidePrivate: false, noteHidden: false, now: NOW, onSettings: none, onWrite: none, ...o }));
    expect(draw(LEAD_OFF, 0)).toContain("Set up");
    expect(draw(LEAD_OFF, 0)).not.toContain("Write note");
    expect(draw(on("a"), 1)).toContain("Write note…");
    expect(draw(on("a"), 1)).toContain("You see the text before it is sent");
    // one line until there is a note
    expect(draw(on("a"), 1).match(/<p/g)).toHaveLength(1);
    // the settings are not announced, and the lists are named only when there are any
    expect(draw(on("a"), 1)).toContain('role="status"></span> On for 1 project');
    expect(draw(on("a"), 1)).not.toContain("lists above");
    expect(draw(on("a"), 1, idle, { facts: ["x"] })).toContain("The lists above are made without AI.");
    // the note is plain text, says who wrote it, and is hidden with the rest of a private project
    expect(draw(on("a"), 1, noted)).toContain("Secret &lt;i&gt;note&lt;/i&gt;");
    expect(draw(on("a"), 1, noted)).toContain("Written by Opus, 1 h ago, about 1 project and the last 7 days.");
    expect(draw(on("a"), 1, noted, { hidePrivate: true, noteHidden: true })).not.toContain("Secret");
    expect(draw({ ...on("a"), on: false }, 0, noted)).not.toContain("Secret");
    // a finished note changes the text that a screen reader announces
    expect(draw(on("a"), 1, noted)).toContain('role="status">The last note is above.');
    expect(draw(on("a"), 1, noted, { hidePrivate: true, noteHidden: true })).not.toContain("is above");
    expect(draw(on("a"), 1, idle, { error: "/r/secret", hidePrivate: true })).not.toContain("secret");
    expect(draw(on("a"), 1, { ...idle, running: true })).toContain("Writing a note");
  });
  it("sends only a text that can be seen, one at a time and within the limit", () => {
    const made = { id: 1, text: "x", projects: ["/r/a"] };
    expect(noSend(idle, made, false, true)).toBe("");
    expect(noSend(idle, null, false, true)).toContain("no text");
    expect(noSend(idle, made, true, true)).toContain("Hide private");
    expect(noSend({ ...idle, running: true }, made, false, true)).toContain("being written");
    expect(noSend({ ...idle, left: 0, next: NOW / 1000 }, made, false, true)).toContain("All 5 runs");
    expect(noSend(idle, made, false, false)).toContain("desktop app");
    expect(leftText({ ...idle, left: 2 })).toBe("2 of 5 runs left in 24 hours.");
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
    const draw = (hidden: boolean, error: string | null = null) => renderToStaticMarkup(createElement(LeadText, { preview: { id: 1, text: "Secret <b>title</b>", projects: ["/r/a"] }, error, hidden }));
    expect(draw(false)).toContain("Secret &lt;b&gt;title&lt;/b&gt;");
    expect(draw(true)).not.toContain("Secret");
    expect(draw(true, "/r/secret")).not.toContain("secret");
    expect(draw(false)).toContain("Nothing is sent until you click");
    expect(draw(false)).toContain("email address");
    expect(draw(false)).toContain("You have no tools.");
  });
});
