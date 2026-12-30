import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { ChatLog, ChatPick, HomeChat, ProjectChat } from "../components/Chat";
import { answered, failed, forget, homeChatProjects, NEW_TALK, sending, sentTurns } from "./chat";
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
});
