import { describe, expect, it } from "vitest";
import { nodeIdOf } from "./mermaid";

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
