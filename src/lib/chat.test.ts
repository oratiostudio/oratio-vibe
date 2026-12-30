import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { ChatLog, ChatPick, HomeChat, ProjectChat } from "../components/Chat";
import { answered, changeTalk, dockOpen, failed, forget, homeChatProjects, NEW_TALK, sending, sentTurns, talkFor, turnedOff, type Talks } from "./chat";
import type { Project } from "./types";

describe("chat", () => {
  it("sends the conversation as text, proposed items included", () => {
    expect(sentTurns([{ me: true, text: "What next?" }, { me: false, text: "Tests.", items: ["Add tests"], answers: [] }]))
      .toEqual([{ me: true, text: "What next?" }, { me: false, text: "Tests.\n(proposed item: Add tests)" }]);
  });

  it("offers proposals only as previews, and adding only with Edit items on", () => {
    const turns = [{ me: false, text: "Tests.", items: ["Add tests"] }];
    const draw = (onItems?: () => void) => renderToStaticMarkup(createElement(ChatLog, { turns, onItems, onAnswers: () => {} }));
    expect(draw(() => {})).toContain("Preview adding it");
    expect(draw()).not.toContain("Preview adding");
    expect(draw()).toContain("Edit items");
  });

  it("asks from Home only about checked-out projects that are turned on", () => {
    const projects = [{ path: "/a" }, { path: "/b" }, { path: "/c", remoteOnly: true }];
    expect(homeChatProjects(projects, ["/a", "/c"]).map((p) => p.path)).toEqual(["/a"]);
  });

  it("offers no message box before the switch is read", () => {
    const project = createElement(ProjectChat, { p: { path: "/a", name: "a" } as Project, talk: [NEW_TALK, () => {}], onAnswers: () => {} });
    const home = createElement(HomeChat, { projects: [], talk: [NEW_TALK, () => {}] });
    for (const drawn of [project, home]) expect(renderToStaticMarkup(drawn)).not.toContain("textarea");
  });

  it("draws no box under Hide private", () => {
    const project = createElement(ProjectChat, { p: { path: "/a", name: "a" } as Project, hidden: true, talk: [NEW_TALK, () => {}], onAnswers: () => {} });
    const home = createElement(HomeChat, { projects: [], hidden: true, talk: [NEW_TALK, () => {}] });
    for (const drawn of [project, home]) expect(renderToStaticMarkup(drawn)).toBe("");
  });

  it("drops a conversation that drew on a project no longer covered, and a late answer to it", () => {
    const asked = sending(NEW_TALK, "Which?", ["/a", "/b"]);
    const reply = { text: "a", items: [], answers: [] };
    expect(forget(asked, ["/a", "/b", "/c"])).toBe(asked);
    const dropped = forget(asked, ["/b"]);
    expect(dropped.turns).toEqual([]);
    expect(answered(dropped, asked.turns, reply)).toMatchObject({ turns: [], busy: false });
    expect(failed(dropped, asked.turns, "no")).toMatchObject({ turns: [], error: null, busy: false });
    expect(answered(asked, asked.turns, reply).turns).toHaveLength(2);
  });

  it("keeps a failed message to send again", () => {
    const asked = sending(NEW_TALK, "Which?", ["/a"]);
    expect(failed(asked, asked.turns, "no")).toMatchObject({ turns: [], text: "Which?", error: "no", busy: false });
  });

  it("says on Home which projects are covered, and lets each be turned on there", () => {
    const projects = [{ path: "/a", name: "explorer" }, { path: "/b", name: "vibe" }, { path: "/c", name: "away", remoteOnly: true }] as Project[];
    const drawn = renderToStaticMarkup(createElement(ChatPick, { projects, on: ["/a"], onChange: () => {} }));
    expect(drawn).toContain("Answering about <b>explorer</b>");
    expect(drawn).toContain("1 of 2 on");
    expect(drawn).toContain("vibe");
    expect(drawn).not.toContain("away");
  });

  it("keeps each project's conversation while others are asked, so it is there after moving away and back", () => {
    let talks: Talks = changeTalk({}, "/a", (t) => sending(t, "About a?", ["/a"]));
    const asked = talkFor(talks, "/a").turns;
    talks = changeTalk(talks, "/b", (t) => sending(t, "About b?", ["/b"]));
    // the answer arrives after the owner has moved on
    talks = changeTalk(talks, "/a", (t) => answered(t, asked, { text: "Yes.", items: [], answers: [] }));
    expect(talkFor(talks, "/a").turns.map((t) => t.text)).toEqual(["About a?", "Yes."]);
    expect(talkFor(talks, "/b").turns.map((t) => t.text)).toEqual(["About b?"]);
    expect(talkFor(talks, "/c")).toBe(NEW_TALK);
  });

  it("drops the project's conversation and Home's when its chat is turned off", () => {
    const talks = { "/a": sending(NEW_TALK, "a?", ["/a"]), "/b": sending(NEW_TALK, "b?", ["/b"]) };
    const drew = sending(NEW_TALK, "Which?", ["/a", "/b"]);
    const off = turnedOff(talks, drew, "/a");
    expect(Object.keys(off.talks)).toEqual(["/b"]);
    expect(off.home).toBe(NEW_TALK);
    const other = sending(NEW_TALK, "Which?", ["/b"]);
    expect(turnedOff(talks, other, "/a").home).toBe(other);
  });

  it("opens the panel by itself only on a project page with room, then as the owner chose", () => {
    expect(dockOpen(null, true, 1440)).toBe(true);
    expect(dockOpen(null, true, 900)).toBe(false);
    expect(dockOpen(null, false, 1440)).toBe(false);
    expect(dockOpen(false, true, 1440)).toBe(false);
    expect(dockOpen(true, false, 900)).toBe(true);
  });

  it("draws the panel beside the page", () => {
    const home = createElement(HomeChat, { projects: [], dock: true, talk: [NEW_TALK, () => {}] });
    expect(renderToStaticMarkup(home)).toContain('<aside class="chatdock"');
    const project = createElement(ProjectChat, { p: { path: "/a", name: "a" } as Project, talk: [NEW_TALK, () => {}], onAnswers: () => {} });
    expect(renderToStaticMarkup(project)).toContain('<aside class="chatdock"');
  });
});
