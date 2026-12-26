import { describe, expect, it } from "vitest";
import { label, nodeIdOf } from "./mermaid";

const el = (id: string, attrs: Record<string, string> = {}) => ({ id, getAttribute: (n: string) => attrs[n] ?? null });

describe("nodeIdOf", () => {
  it("reads data-id (Mermaid 13)", () => expect(nodeIdOf(el("", { "data-id": "r0" }))).toBe("r0"));
  it("reads the older element id", () => expect(nodeIdOf(el("mmd-3-flowchart-r12-0"))).toBe("r12"));
  it("prefers data-id", () => expect(nodeIdOf(el("flowchart-a-1", { "data-id": "b" }))).toBe("b"));
  it("gives null for anything else", () => {
    expect(nodeIdOf(el("something"))).toBeNull();
    expect(nodeIdOf(null)).toBeNull();
  });
});

describe("label", () => {
  it("wraps and sanitises text for a quoted label", () => {
    const l = label('say "hi" <b>');
    expect(l).not.toContain('"');
    expect(l).not.toContain("<b>");
    expect(label("PR #12")).toBe("PR #35;12"); // Mermaid entity, so the hash survives
    expect(label("a ".repeat(60), 10, 2).split("<br/>").length).toBe(2);
  });
});
