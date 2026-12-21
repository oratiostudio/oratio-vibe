import { describe, expect, it } from "vitest";
import { isShared, shareCaption } from "./sharePrivate";

describe("share private items", () => {
  it("is off unless the folder is listed, and a failed read is off", () => {
    expect(isShared(["/a"], "/a")).toBe(true);
    expect(isShared(["/a"], "/b")).toBe(false);
    expect(isShared([], "/a")).toBe(false);
    expect(isShared(null, "/a")).toBe(false);
    expect(isShared(undefined, "/a")).toBe(false);
  });

  it("says what the switch does for each visibility", () => {
    expect(shareCaption("public", false)).toMatch(/already included/);
    expect(shareCaption("private", false)).toMatch(/Off \(the default\).*not item text/);
    expect(shareCaption("private", true)).toMatch(/model provider/);
    expect(shareCaption("unknown", false)).toMatch(/treated as private/);
  });
});
