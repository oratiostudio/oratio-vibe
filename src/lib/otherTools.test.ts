import { describe, expect, it } from "vitest";
import { otherToolsText } from "./otherTools";

describe("other tools", () => {
  it("never reads a failed check as none", () => {
    expect(otherToolsText(null)).toContain("could not be checked");
    expect(otherToolsText([])).toContain("No other coding tool");
    expect(otherToolsText([{ tool: "Codex", pid: 7 }])).toBe("Also running here: Codex (pid 7).");
    expect(otherToolsText([{ tool: "Codex", pid: 7 }, { tool: "Codex", pid: 8 }])).toBe("Also running here: Codex (pids 7, 8).");
  });
});
