import { describe, expect, it } from "vitest";
import { changedText, needsYou } from "./org";
import type { Project } from "./types";

describe("row age", () => {
  it("says how long ago the line changed", () => {
    expect(changedText(0, 3_600_000)).toBe("changed less than a day ago");
    expect(changedText(0, 86_400_000)).toBe("changed 1 day ago");
    expect(changedText(0, 3 * 86_400_000)).toBe("changed 3 days ago");
    expect(changedText(10, 0)).toBe("changed less than a day ago");
  });

  it("carries the date of a row's line", () => {
    const item = { id: "o0", text: "Sign", state: "todo", file: "OWNER_TODOS.md", line: 3 };
    const p = { name: "a", path: "/a", tracked: [{ kind: "owner", item }], items: [], queue: { onHold: [] }, changed: { "OWNER_TODOS.md:3": 5 } } as unknown as Project;
    expect(needsYou([p])[0].changed).toBe(5);
  });
});
