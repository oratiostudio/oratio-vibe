import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { ChatLog, HomeChat, ProjectChat } from "../components/Chat";
import { homeChatProjects, sentTurns } from "./chat";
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
    const project = createElement(ProjectChat, { p: { path: "/a", name: "a" } as Project, turns: [], onTurns: () => {}, onAnswers: () => {} });
    const home = createElement(HomeChat, { projects: [], turns: [], onTurns: () => {} });
    for (const drawn of [project, home]) expect(renderToStaticMarkup(drawn)).not.toContain("textarea");
  });
});
