import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { ChatDialog, ChatLog } from "../components/Chat";
import { sentTurns } from "./chat";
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

  it("draws nothing while closed", () => {
    const props = { open: false, p: { path: "/a", name: "a" } as Project, turns: [], onTurns: () => {}, onAnswers: () => {}, onClose: () => {} };
    expect(renderToStaticMarkup(createElement(ChatDialog, props))).toBe("");
  });
});
