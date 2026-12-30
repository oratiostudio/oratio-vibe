import { describe, expect, it } from "vitest";
import { sentTurns } from "./chat";

describe("chat", () => {
  it("sends the conversation as text, proposed items included", () => {
    expect(sentTurns([{ me: true, text: "What next?" }, { me: false, text: "Tests.", items: ["Add tests"], answers: [] }]))
      .toEqual([{ me: true, text: "What next?" }, { me: false, text: "Tests.\n(proposed item: Add tests)" }]);
  });
});
