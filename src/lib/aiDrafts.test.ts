import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { AiDraftsNote, DraftList } from "../components/AiDrafts";
import { AboutForm } from "../components/NewProject";
import { QuestionForm } from "../components/Survey";
import { aboutOf, asSuggested, draftText, isOld, markUsed, waiting, waitingText, wroteAbout, type AiDraft } from "./aiDrafts";
import { emptyAbout } from "./newProject";
import { asked, type Survey } from "./survey";

const draft = (more: Partial<AiDraft> = {}): AiDraft => ({ id: "a1", name: "Bakery", created: 0, updated: 0, answers: {}, texts: {}, goals: [], items: [], project: null, ...more });
const survey: Survey = { accepted: "x", answers: {}, aside: {} };
const ask = (s: Survey, suggestion?: AiDraft["answers"][string]) =>
  renderToStaticMarkup(createElement(QuestionForm, { q: asked(survey)[0], survey: s, suggestion, busy: false, error: null, onSkip: () => {}, onSave: () => {} }));

describe("drafts from an AI tool", () => {
  it("waits for the owner until a project is made, and again with work items", () => {
    const all = [draft(), draft({ project: "/x" }), draft({ project: "/x", items: ["Bake"] })];
    expect(waiting(all)).toHaveLength(2);
    expect(waitingText(all, false)).toBe("2 project drafts from an AI tool wait for you: Bakery, Bakery");
    expect(waitingText([draft()], true)).toBe("1 project draft from an AI tool waits for you");
    const note = (drafts: AiDraft[]) => renderToStaticMarkup(createElement(AiDraftsNote, { state: { on: true, drafts, propose: false, proposed: [], error: null }, hidePrivate: true, onOpen: () => {} }));
    expect(note([draft({ project: "/x" })])).toBe("");
    expect(note([draft()])).not.toContain("Bakery");
  });
  it("says what is in a draft", () => {
    expect(draftText(draft())).toBe("Only a name so far.");
    const some = { answers: { kind: { choice: "web", text: null, names: [] } }, texts: { purpose: "Bread" }, goals: [{ text: "Fast", check: "A minute" }] };
    expect(draftText(draft(some))).toBe("Suggested: 1 answer and 2 texts about the project.");
    expect(draftText(draft({ project: "/x", items: ["Bake"] }))).toContain("1 work item suggested");
    expect(isOld(draft(), 30 * 86_400)).toBe(true);
    expect(isOld(draft(), 29 * 86_400)).toBe(false);
  });
  it("fills in the form and marks whose words they are", () => {
    expect(aboutOf(draft())).toEqual(emptyAbout("Bakery"));
    const d = draft({ texts: { purpose: "Bread" }, goals: [{ text: "Fast", check: "A minute" }] });
    expect(aboutOf(d)).toMatchObject({ purpose: "Bread", users: "", goals: d.goals });
    expect([wroteAbout(draft()), wroteAbout(d)]).toEqual([false, true]);
    const form = (byAi: boolean) => renderToStaticMarkup(createElement(AboutForm, { about: aboutOf(d), byAi, onChange: () => {} }));
    expect(form(true)).toContain("An AI tool wrote this");
    expect(form(false)).not.toContain("An AI tool wrote this");
  });
  it("shows a suggestion only while there is no answer, and says that Save makes it one", () => {
    const web = { choice: "web", text: null, names: [] };
    expect(ask(survey, web)).toMatch(/An AI tool suggests[^]*checked=""[^]*Website/);
    expect(ask(survey)).not.toMatch(/An AI tool|checked=""/);
    expect(ask(survey, { choice: "gone", text: null, names: [] })).not.toMatch(/An AI tool|checked=""/);
    const answered = { ...survey, answers: { kind: { choice: "phone", text: null, at: "x" } } };
    expect(ask(answered, web)).not.toContain("An AI tool");
  });
  it("is marked as the AI's only while the owner left it as it was", () => {
    const web = { choice: "web", text: null, names: [] }, own = { choice: null, text: "A sign", names: [] }, some = { choice: "some", text: null, names: ["git", "gh"] };
    expect([asSuggested(web, "web", "", ""), asSuggested(own, "own", "A sign", ""), asSuggested(some, "some", "", "git\ngh")]).toEqual([true, true, true]);
    expect([asSuggested(undefined, "web", "", ""), asSuggested(web, "phone", "", ""), asSuggested(own, "own", "A shop", ""), asSuggested(some, "some", "", "git")]).toEqual([false, false, false, false]);
  });
  it("is used up only by files that were created", async () => {
    const linked: string[] = [];
    const link = async (id: string, project: string) => { linked.push(`${id} ${project}`); };
    expect(await markUsed(undefined, null, "/x", link)).toBeNull();
    expect(await markUsed(draft(), "disk full", "/x", link)).toBeNull();
    expect(linked).toEqual([]);
    expect(await markUsed(draft(), null, "/x", link)).toBeNull();
    expect(linked).toEqual(["a1 /x"]);
    expect(await markUsed(draft(), null, "/x", () => Promise.reject(new Error("gone")))).toBe("gone");
  });
  it("offers a review only before the project exists, and shows text as text", () => {
    const list = (d: AiDraft, shown = true) => renderToStaticMarkup(createElement(DraftList, { drafts: [d], on: true, busy: false, shown: () => shown, onReview: () => {}, onAdd: () => {}, onRemove: () => {} }));
    expect(list(draft({ name: "<b>x" }))).toMatch(/&lt;b&gt;x[^]*Review/);
    const made = list(draft({ project: "/x", items: ["Bake"] }));
    expect(made).toContain("Copy items");
    expect(made).toContain("Add items");
    const unread = list(draft({ project: "/x", items: ["Bake"] }), false);
    expect(unread).toContain("First scan the folder");
    expect(unread).not.toContain("Add items");
    expect(made).not.toContain("Review");
  });
});
