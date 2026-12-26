import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { FolderCheck, FolderNote } from "../components/FolderNote";
import { folderNote } from "./folder";
import type { Project } from "./types";

const at = (branch: string | null, behind: number, newer: string[] = [], unmerged: string[] = []) =>
  ({ branch, defaultBranch: "main", folder: { behind, newer, unmerged } }) as unknown as Project;

describe("a folder that is not what main is", () => {
  it("says nothing when the scan found no difference", () => {
    expect(folderNote({ branch: "feat", defaultBranch: "main", folder: null }, false)).toBeNull();
    expect(folderNote({ branch: "main", defaultBranch: "main" }, false)).toBeNull();
  });
  it("names the branch, how far behind it is and the newer files", () => {
    const n = folderNote(at("org-view-spec", 102, ["ROADMAP.md"]), false)!;
    expect(n.where).toBe("This folder is on org-view-spec, 102 commits behind main.");
    expect(n.means).toBe("ROADMAP.md is newer there, so finished work can still show as to do here.");
    expect(n.outOfDate).toBe(true);
    expect(folderNote(at("main", 1, ["a.md", "b.md"]), false)).toMatchObject({ where: "This folder is 1 commit behind main.", means: expect.stringContaining("a.md and b.md are newer") });
    expect(folderNote(at(null, 2, ["a.md", "b.md", "c.md"]), false)).toMatchObject({ where: "This folder is on no branch, 2 commits behind main.", means: expect.stringContaining("a.md and 2 more files are newer") });
  });
  it("tells items that are not merged yet", () => {
    const n = folderNote(at("feat", 0, [], ["ROADMAP.md"]), false)!;
    expect(n.where).toBe("This folder is on feat.");
    expect(n.means).toBe("ROADMAP.md has changes here that main does not have yet, so an item can show as done before it is merged.");
  });
  it("does not call files the same that could not be compared", () => {
    const p = at("alone", 2);
    p.folder!.unknown = true;
    expect(folderNote(p, true)).toMatchObject({ outOfDate: true, means: "Its files could not be compared with what is there, so its items may be out of date." });
  });
  it("does not warn when only the code is behind", () => {
    const n = folderNote(at("main", 3), false)!;
    expect([n.outOfDate, n.means]).toEqual([false, "The files with its items are the same there."]);
    const html = (c: typeof FolderNote) => renderToStaticMarkup(createElement(c, { p: at("main", 3), masked: false }));
    expect(html(FolderNote)).toContain("3 commits behind main");
    expect(html(FolderCheck)).toBe("");
  });
  it("shows no branch or file name when private projects are hidden", () => {
    const n = folderNote(at("secret-deal", 4, ["docs/specs/deal.md"], ["PLAN-X.md"]), true)!;
    expect(`${n.where} ${n.means}`).toBe("This folder is on another branch, 4 commits behind the default branch. A file with items is newer there, so finished work can still show as to do here. A file with items has changes here that the default branch does not have yet, so an item can show as done before it is merged.");
  });
});
