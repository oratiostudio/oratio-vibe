import { describe, expect, it } from "vitest";
import { launchesBySession, startedText } from "./launches";
import type { LaunchedSession } from "./types";

const launch = (o: Partial<LaunchedSession>) => ({ id: "a", from: "item", items: [], changes: [], ...o }) as unknown as LaunchedSession;

describe("running sessions and the record", () => {
  it("matches by session id only", () => {
    const map = launchesBySession([launch({ sessionId: "s1", runId: "r1", items: ["Q1"] }), launch({ sessionId: null })]);
    expect([...map.keys()]).toEqual(["s1"]);
    expect(startedText(map.get("s1")!)).toContain("Approved run");
    expect(startedText(map.get("s1")!)).toContain("Q1");
    expect(startedText(launch({ from: "project" }))).not.toContain("Approved run");
  });
});
