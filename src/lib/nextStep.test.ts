import { describe, expect, it } from "vitest";
import { alsoReady, nextStep } from "./nextStep";
import type { Project } from "./types";

const project = (over: Partial<Project> = {}) => ({
  counts: { done: 1, partial: 0, todo: 2, blocked: 0 }, queue: { ready: [{ id: "i1", hash: "h" }], onHold: [] }, readiness: [], unanswered: 0, ...over,
}) as unknown as Project;
const missing = [{ id: "purpose", state: "missing", detail: "", found: [] }] as Project["readiness"];
const none = { done: 3, partial: 0, todo: 0, blocked: 0 };

describe("the next step of a project", () => {
  it("names the first step that is still open, in order", () => {
    const all = project({ unanswered: 2, readiness: missing, counts: none });
    expect(nextStep(all, false)).toEqual({ kind: "questions", text: "2 questions unanswered", button: "Answer the next one" });
    expect(nextStep({ ...all, unanswered: 0 }, false)).toEqual({ kind: "gaps", text: "1 required thing missing", button: "Close the gaps" });
    expect(nextStep(project({ counts: none }), false)?.kind).toBe("items");
    expect(nextStep(project(), false)).toEqual({ kind: "hand", text: "1 ready to hand to an agent", button: "Hand to agent" });
  });
  it("says nothing when work is open and none is ready, and for a repository that is not checked out", () => {
    expect(nextStep(project({ queue: { ready: [], onHold: [] } as unknown as Project["queue"] }), false)).toBeNull();
    expect(nextStep(project({ unanswered: 2, remoteOnly: true }), false)).toBeNull();
  });
  it("keeps what is ready in sight while an earlier step is open", () => {
    const p = project({ readiness: missing });
    expect(alsoReady(p, nextStep(p, false))).toBe("1 ready to hand to an agent");
    expect(alsoReady(project(), nextStep(project(), false))).toBe("");
  });
  it("keeps the number and the button back under Hide private", () => {
    expect(nextStep(project({ unanswered: 2 }), true)).toEqual({ kind: "questions", text: "Questions unanswered", button: undefined });
  });
});

describe("ready items an agent already has", () => {
  it("says how many of them were handed over before", () => {
    const p = project();
    const sent = new Map([[p.queue.ready[0].id, {}]]);
    expect(nextStep(p, false, sent)?.text).toBe("1 ready to hand to an agent, 1 of them already in an earlier hand-over");
    expect(nextStep(p, false, new Map())?.text).toBe("1 ready to hand to an agent");
  });
});
