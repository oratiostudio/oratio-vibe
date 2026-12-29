import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { AiDraftsNote } from "../components/AiDrafts";
import { ProposalList } from "../components/Proposals";
import { cell, headingOf, proposalRow, proposedText, type Proposal } from "./proposals";

const prop = (o: Partial<Proposal> = {}): Proposal => ({ id: "a1", project: "/a", name: "llama-app", kind: "decision", text: "Which llama?", answer: "The brown llama", created: 0, ...o });
const day = new Date(2026, 11, 28);
const html = (list: Proposal[], masked: boolean) => renderToStaticMarkup(createElement(ProposalList, { list, masked, busy: false, onDiscard: () => {} }));
/** The cells as GitHub takes them: a backslash takes the next character with it, and any other pipe ends the cell. */
const cells = (row: string) => row.match(/(?:\\.|[^|\\])+/g)!.map((c) => c.trim());

describe("decisions and risks an AI tool proposed", () => {
  // crates/project-core/src/proposals_tests.rs reads the same rows back
  it("copies one row that fits its heading", () => {
    expect(proposalRow(prop({ text: "A | B \\| C?", answer: "x </table> | y" }), day)).toBe("|  | 2026-12-28 | A \\| B \\\\\\| C? | x < /table> \\| y | owner | Decided |");
    expect(proposalRow(prop({ kind: "risk", text: "The oven breaks", answer: null }), day)).toBe("|  | 2026-12-28 | The oven breaks |  |  | open |");
    expect(headingOf("risk")).toBe("| ID | Date | Risk | Mitigation | Owner | Status |\n| --- | --- | --- | --- | --- | --- |");
  });
  it("cannot leave its cell or its line", () => {
    for (const bad of ["a|b", "a\\|b", "a\\\\|b", "a\\\\\\|b", "|", "\\", "a\n| x | y |", "a\r\n\n# Heading", "a\u2028| b", "<!-- a", "</td></table><b>x"]) {
      const row = proposalRow(prop({ text: bad, answer: bad }), day);
      expect(row).not.toMatch(/[\r\n\u2028\u2029]/);
      expect(cells(row), row).toHaveLength(6);
      expect(cells(row)[5]).toBe("Decided");
      // as the app reads it
      expect(row.replaceAll("\\|", "").match(/\|/g), row).toHaveLength(7);
      expect(cell(bad)).not.toMatch(/<[a-z/!?]/i);
    }
  });
  it("shows the text as text, with Copy row and Discard", () => {
    const out = html([prop({ text: "<img src=x>" })], false);
    expect(out).toContain("&lt;img src=x&gt;");
    expect(out).not.toContain("<img");
    for (const t of ["Proposed decision", "Copy row", "Discard", "The brown llama"]) expect(out).toContain(t);
  });
  it("names the project where those of several are listed", () => {
    const all = (masked: boolean) => renderToStaticMarkup(createElement(ProposalList, { list: [prop()], named: true, masked, busy: false, onDiscard: () => {} }));
    expect(all(false)).toContain("llama-app: ");
    expect(all(true)).not.toContain("llama");
  });
  it("is masked under Hide private, without a way to copy", () => {
    const out = html([prop(), prop({ id: "b", kind: "risk" })], true);
    expect(out).not.toContain("llama");
    expect(out).not.toContain("Copy row");
    expect(out).toContain("Proposed risk");
  });
  it("is said on Home while one waits, without names under Hide private", () => {
    expect(proposedText(["a", "a", "b"].map((name) => prop({ name })), false)).toContain("3 proposed decisions and risks wait for you in a, b");
    expect(proposedText([prop()], true)).toContain("1 proposed decision or risk waits for you");
    const note = (proposed: Proposal[]) => renderToStaticMarkup(createElement(AiDraftsNote, { state: { on: false, drafts: [], propose: true, proposed, error: null }, hidePrivate: true, onOpen: () => {} }));
    expect(note([])).toBe("");
    expect(note([prop()])).toContain("waits for you");
    expect(note([prop()])).not.toContain("llama");
  });
});
