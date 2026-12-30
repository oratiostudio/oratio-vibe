/// <reference types="vite/client" />
import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it, vi } from "vitest";
import { UpdateButton } from "../components/UpdateButton";
import { api } from "./api";
import type { Project } from "./types";
import { incomingText, updatedText } from "./update";

vi.mock("./api", async (original) => ({ ...(await original<typeof import("./api")>()), isDesktop: true }));

const p = { path: "/r/a", name: "a", git: true } as Project;
const incoming = { branch: "llama", from: "origin/llama", head: "a", target: "b", count: 2, subjects: ["x"] };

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
    expect(own).toContain("onClick={() => apply(shown)}");
    expect(own.split("apply(")).toHaveLength(2);
  });
  it("says what comes, without names when they are hidden", () => {
    expect(incomingText(incoming, false)).toBe("2 commits will come into llama, from origin/llama. The newest 1 are listed.");
    expect(incomingText(incoming, true)).toBe("2 commits will come into this branch.");
    expect(updatedText(1)).toBe("Pulled: 1 commit came in.");
    expect(updatedText(0)).toContain("already up to date");
  });
});
