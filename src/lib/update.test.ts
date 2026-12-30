/// <reference types="vite/client" />
import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it, vi } from "vitest";
import { IncomingPreview, UpdateButton } from "../components/UpdateButton";
import { api } from "./api";
import type { Project } from "./types";
import { fetchFailedText, HIDDEN_WHY, incomingText, keepPulled, shownMessage, UNCHECKED, updatedText } from "./update";

vi.mock("./api", async (original) => ({ ...(await original<typeof import("./api")>()), isDesktop: true }));

const p = { path: "/r/a", name: "a", git: true } as Project;
const incoming = { branch: "llama", from: "origin/llama", head: "a", target: "b", count: 2, subjects: ["x"], agentsUnchecked: false };

describe("updating a folder", () => {
  it("does nothing when it is drawn, and is offered only for a checkout", () => {
    const asked = [vi.spyOn(api, "fetchProject"), vi.spyOn(api, "updateLook"), vi.spyOn(api, "updateApply")];
    const html = (o: Partial<Project>) => renderToStaticMarkup(createElement(UpdateButton, { p: { ...p, ...o }, masked: false, onDone: () => {} }));
    expect(html({})).toContain("Pull from GitHub");
    expect(html({ remoteOnly: true }) + html({ git: false })).toBe("");
    for (const a of asked) expect(a).not.toHaveBeenCalled();
  });
  it("is applied only from the button that stands below what would come in", () => {
    const all = import.meta.glob("../**/*.{ts,tsx}", { query: "?raw", import: "default", eager: true }) as Record<string, string>;
    const uses = Object.entries(all).filter(([f, text]) => !f.endsWith(".test.ts") && /updateApply|update_apply_cmd/.test(text)).map(([f]) => f.split("/").pop());
    expect(uses.sort()).toEqual(["UpdateButton.tsx", "api.ts"]);
    const own = Object.entries(all).find(([f]) => f.endsWith("UpdateButton.tsx"))![1];
    expect(own).not.toContain("useEffect");
    expect(own).toContain("onPull={() => apply(shown)}");
    expect(own.split("apply(")).toHaveLength(2);
  });
  it("warns in the preview when agents could not all be looked for, and names nothing when hidden", () => {
    const html = (agentsUnchecked: boolean, masked: boolean) => renderToStaticMarkup(createElement(IncomingPreview, { shown: { ...incoming, subjects: ["llama subject"], agentsUnchecked }, masked, busy: false, onPull: () => {}, onCancel: () => {} }));
    expect(html(true, false)).toContain(UNCHECKED);
    expect(html(false, false)).not.toContain(UNCHECKED);
    expect(html(false, false)).toContain("llama subject");
    expect(html(false, true)).not.toMatch(/llama/);
  });
  it("hides why it was refused while private information is hidden", () => {
    const refused = { ok: false, text: "llama and origin/llama have both moved on" };
    expect(shownMessage(refused, true)).toBe(HIDDEN_WHY);
    expect(shownMessage(refused, false)).toBe(refused.text);
    expect(shownMessage({ ok: true, text: "Pulled: 1 commit came in." }, true)).toContain("Pulled");
    expect(fetchFailedText("It is a shallow clone. Use git fetch in a terminal.")).toBe("Not pulled: a pull fetches first, and that failed. It is a shallow clone. To pull, run git pull --ff-only in a terminal.");
  });
  it("keeps the message of a pull until the folder is behind again", () => {
    const pulled = { text: "x", current: false };
    expect(keepPulled(pulled, 1)).toBe(pulled);
    const current = keepPulled(pulled, 0)!;
    expect(current.current).toBe(true);
    expect(keepPulled(current, 0)).toBe(current);
    expect(keepPulled(current, 1)).toBeNull();
  });
  it("says what comes, without names when they are hidden", () => {
    expect(incomingText(incoming, false)).toBe("2 commits will come into llama, from origin/llama. The newest 1 are listed.");
    expect(incomingText(incoming, true)).toBe("2 commits will come into this branch.");
    expect(updatedText(1)).toBe("Pulled: 1 commit came in.");
    expect(updatedText(0)).toContain("already up to date");
  });
});
