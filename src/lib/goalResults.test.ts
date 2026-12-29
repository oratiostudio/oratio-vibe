import { localDay } from "./record";
import { describe, expect, it } from "vitest";
import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { GoalValues, ResultNotes, type ResultState } from "../components/GoalResults";
import type { Value } from "./goals";
import type { Goal } from "./types";

// Every piece of repository text and every value here says "llama", so one match is one leak.
const goal = (check: string | null): Goal => ({ id: "G1", text: "A llama", check, file: "GOALS.md", line: 1 });
const at = "2026-12-28T12:00:00Z";
const day = localDay(new Date(at));
const state = (values: Value[] | null, more: Partial<ResultState> = {}): ResultState => ({
  results: values && { goals: values.length ? { G1: values } : {}, unsure: false },
  readError: null, saveError: null, remote: false, busy: false,
  record: async () => true, takeBack: async () => true, ...more,
});
const html = (g: Goal, s: ResultState, masked = false) => renderToStaticMarkup(createElement(GoalValues, { goal: g, masked, state: s }));
const two = [{ seq: 2, value: "8 llamas", at, changed: false }, { seq: 1, value: "7 llamas", at, changed: true }];

describe("goal results", () => {
  it("says when no value is recorded, and offers to record one", () => {
    const out = html(goal("llama count"), state([]));
    expect(out).toContain("No value is recorded.");
    expect(out).toContain('aria-label="Measured value of G1"');
  });
  it("shows the latest value with its date, the earlier ones and which check changed", () => {
    const out = html(goal("llama count"), state(two));
    expect(out).toMatch(/Latest value: 8 llamas .*recorded on .*Earlier values \(1\).*7 llamas.*earlier wording/);
    expect(out).toContain(`recorded on ${day}`);
    expect(out.match(/earlier wording/g)).toHaveLength(1);
    expect(out.match(/aria-label="Take back the value of G1/g)).toHaveLength(2);
  });
  it("records nothing without a whole check", () => {
    expect(html(goal(null), state([]))).toContain("Write down a success check");
    expect(html(goal("a llama cut…"), state([]))).toContain("does not have the whole check");
    for (const g of [goal(null), goal("a llama cut…")]) expect(html(g, state(two))).not.toContain("Measured value");
  });
  it("shows nothing while the values are not read, and says why", () => {
    expect(html(goal("llama count"), state(null))).toBe("");
    const out = renderToStaticMarkup(createElement(ResultNotes, { state: state(null, { readError: "llama.jsonl: denied" }), masked: true }));
    expect(out).toContain("Your values could not be read");
    expect(out).not.toContain("llama");
  });
  it("hides values under Hide private and offers nothing", () => {
    const out = html(goal("llama count"), state(two), true);
    expect(out).not.toMatch(/llama|<input|<button/);
    expect(out).toContain(`recorded on ${day}`);
  });
});
