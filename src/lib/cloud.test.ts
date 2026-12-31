/// <reference types="vite/client" />
import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it, vi } from "vitest";
import { DraftList, FetchButton } from "../components/CloudWork";
import { FlightList } from "../components/HomePanels";
import { Git } from "../components/ProjectView";
import { api } from "./api";
import { draftPulls, fetchedText, isAway, tiedItems } from "./cloud";
import type { Graph } from "./graph";
import type { Item, Pr, Project } from "./types";

vi.mock("./api", async (original) => ({ ...(await original<typeof import("./api")>()), isDesktop: true }));

const pr = (number: number, o: Partial<Pr> = {}): Pr => ({ number, title: `Llama ${number}`, branch: `agent/llama-${number}`, isDraft: true, url: "", updatedAt: "", author: "robot-llama", ...o });
const item = { id: "i1", rowId: "P2", text: "P2 Feed the llamas", kind: "table", state: "todo", section: "", file: "ROADMAP.md", line: 3, refs: [] } as unknown as Item;
const p = {
  path: "/r/a", name: "a", git: true, gh: "ok", items: [item], defaultBranch: "main",
  prs: [pr(1), pr(2, { isDraft: false }), pr(3, { author: "app/dependabot" }), pr(4), pr(5, { fork: true, branch: "agent/llama-4" })],
  branches: [{ name: "main", isDefault: true }, { name: "agent/llama-4", isDefault: false, status: "active", ahead: 1, behind: 0, lastCommitTs: 0 }],
} as unknown as Project;
const graph = { pieces: [
  { key: "row:P2", itemId: "i1", place: "build", signs: [{ from: "row" }, { from: "pull", number: 1 }] },
  { key: "pull:4", itemId: null, place: "build", signs: [{ from: "pull", number: 4 }] },
], held: 0, oldBranches: 0 } as unknown as Graph;
const list = (masked: boolean, o = {}) => renderToStaticMarkup(createElement(DraftList, { p, sel: null, onSel: () => {}, masked, tied: tiedItems(p, graph), failed: false, ...o }));

describe("work in draft pull requests", () => {
  it("is every draft but dependency bumps, and says which have no branch here", () => {
    expect(draftPulls(p).map((x) => [x.number, isAway(p, x)])).toEqual([[1, true], [4, false], [5, true]]);
    // a scan lists 60 branches, so a longer list may have left it out
    const many = Array.from({ length: 60 }, (_, n) => ({ name: `b${n}` })) as Project["branches"];
    expect(isAway({ branches: many }, pr(1))).toBe(false);
  });
  it("is tied to the items the graph tied it to", () => {
    expect([...tiedItems(p, graph)]).toEqual([[1, [item]]]);
    const html = list(false);
    expect(html).toContain("Feed the llamas");
    expect(html.match(/>not here</g)).toHaveLength(2);
    expect(html.match(/Tied to no item/g)).toHaveLength(2);
    expect(list(false, { tied: null })).not.toContain("Tied to no item");
    expect(list(false, { tied: null, failed: true })).toContain("could not be worked out");
  });
  it("hides titles, branches, authors and items when masked", () => {
    const html = list(true);
    expect(html).toContain("#1");
    expect(html).not.toMatch(/llama/i);
  });
  it("lists each pull request once in Branches & PRs", () => {
    const html = renderToStaticMarkup(createElement(Git, { p, sel: null, onSel: () => {}, masked: false }));
    for (const n of [1, 2, 3, 4, 5]) expect(html.split(`<b>#${n}</b>`)).toHaveLength(2);
    expect(html).toContain("Other open pull requests");
  });
  it("says on Home that the folder has no branch of it", () => {
    const row = (away: boolean) => renderToStaticMarkup(createElement(FlightList, { rows: [{ p, text: "PR #1", kind: "pr", away }], hidePrivate: false, onOpen: () => {} }));
    expect(row(true)).toContain("no branch of it in this folder");
    expect(row(false)).not.toContain("no branch of it");
  });
});

describe("fetching", () => {
  it("does nothing when it is drawn, and is offered only for a checkout", () => {
    const asked = vi.spyOn(api, "fetchProject");
    const html = (o: Partial<Project>) => renderToStaticMarkup(createElement(FetchButton, { p: { ...p, ...o }, onDone: () => {} }));
    expect(html({})).toContain("Fetch from GitHub");
    expect(html({ remoteOnly: true }) + html({ git: false })).toBe("");
    expect(asked).not.toHaveBeenCalled();
  });
  it("is asked for in one place, in what a click runs", () => {
    const all = import.meta.glob("../**/*.{ts,tsx}", { query: "?raw", import: "default", eager: true }) as Record<string, string>;
    const uses = Object.entries(all).filter(([f, text]) => !f.endsWith(".test.ts") && /fetchProject|fetch_cmd/.test(text)).map(([f]) => f.split("/").pop());
    // UpdateButton fetches first, also only on a click (update.test.ts)
    expect(uses.sort()).toEqual(["CloudWork.tsx", "ProjectView.tsx", "UpdateButton.tsx", "api.ts"]);
    // the Refresh of a project's page, only in what its click runs (refresh.test.ts has when and in what order)
    const page = Object.entries(all).find(([f]) => f.endsWith("ProjectView.tsx"))![1];
    expect(page.split("fetchProject")).toHaveLength(2);
    expect(page).toMatch(/const refresh = \(\) => \{[^}]*?api\.fetchProject/);
    expect(page).toContain("onClick={refresh}");
    expect(page).not.toContain("refresh()");
    const own = Object.entries(all).find(([f]) => f.endsWith("CloudWork.tsx"))![1];
    const button = own.slice(own.indexOf("export function FetchButton"));
    expect(own.split("fetchProject")).toHaveLength(2);
    expect(button).toMatch(/const click = \(\) => \{[^}]*api\.fetchProject/);
    expect(button).not.toContain("useEffect");
    expect(button).toContain("onClick={click}");
    expect(button).not.toContain("click()");
  });
  it("says what came", () => {
    expect(fetchedText({ moved: 1, added: 2 })).toBe("Fetched: 1 branch moved, 2 branches new here. Your own branches and files are as they were.");
    expect(fetchedText({ moved: 0, added: 0 })).toBe("Fetched: nothing new on GitHub.");
  });
});
