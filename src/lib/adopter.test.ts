import { describe, expect, it } from "vitest";
import snippet from "../../crates/project-core/src/adopter_snippet.md?raw";
import { appendedMessage, hermesWarning, manifestNote } from "./adopter";

describe("adopter kit card", () => {
  it("shows the same snippet text the core module writes", () => {
    expect(snippet).toContain("## Working with Oratio Vibe");
    for (const w of ["next_item", "get_guidance", "whats_needed_from_owner", "id only", ".agentic/project.toml", "data"]) expect(snippet).toContain(w);
  });
  it("says what the draft is for, by manifest state", () => {
    expect(manifestNote({ manifest: { state: "absent" } })).toMatch(/no project file/);
    expect(manifestNote({})).toMatch(/no project file/);
    expect(manifestNote({ manifest: { state: "invalid", value: "bad toml" } })).toMatch(/bad toml/);
    expect(manifestNote({ manifest: { state: "valid", value: { schema: 1, visibility: "unknown", trackers: [], links: [] } } })).toMatch(/already has a valid project file/);
  });
  it("says the app does not write the manifest in every state", () => {
    for (const m of [{ state: "absent" as const }, { state: "invalid" as const, value: "x" }, { state: "valid" as const, value: { schema: 1, visibility: "unknown" as const, trackers: [], links: [] } }]) {
      expect(manifestNote({ manifest: m })).toMatch(/yourself|does not change/);
    }
  });
  it("says which file Hermes reads instead of AGENTS.md", () => {
    expect(hermesWarning("../HERMES.md")).toMatch(/has \.\.\/HERMES\.md.*instead of AGENTS\.md.*does not read/);
  });
  it("names the file and project after an append", () => {
    expect(appendedMessage("AGENTS.md", "demo")).toBe("Added the section to AGENTS.md in demo. Read it, then commit it.");
  });
});
