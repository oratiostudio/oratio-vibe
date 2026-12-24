import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it, vi } from "vitest";
import { Home } from "../components/Home";
import type { Project } from "./types";
import type { Work } from "./work";

// In the desktop app, where sessions are read.
vi.mock("./api", async (real) => ({ ...(await real<object>()), isDesktop: true }));
// It shows itself only once its settings are read, which a static render does not wait for.
vi.mock("../components/ProgramLead", () => ({ ProgramLead: () => createElement("section", { "aria-label": "Program lead" }) }));

const p = {
  path: "/r/web", name: "web", items: [], prs: [], branches: [], tracked: [], queue: { ready: [], onHold: [] }, gh: "ok", remote: null, git: true, percent: 0,
  counts: { done: 0, partial: 0, todo: 0, blocked: 0 }, manifest: { state: "absent" },
} as unknown as Project;
const none = { busy: 0, waiting: 0, idle: 0, unknown: 0 };
const work = (o: Partial<Work["sessions"]> = {}): Work => ({
  generation: 1, sessions: { found: { list: [], elsewhere: none }, error: null, readAt: 0, ...o }, runner: { found: null, error: null, readAt: 0 },
});
const home = (w: Work | null, slots: object = { "/r/web": { data: p } }) => renderToStaticMarkup(createElement(Home, {
  pick: null, onPick: () => {}, needSlots: slots, useGh: true, slots, work: w, scanning: false, programmes: { list: [], error: null, save: async () => {} }, onOpen: () => {},
} as unknown as Parameters<typeof Home>[0]));

describe("Home in the desktop app", () => {
  it("says that nothing needs you only when the sessions were read and their states are known", () => {
    expect(home(work())).toContain("Nothing needs you: no waiting sessions, open decisions");
    const elsewhere = { list: [], elsewhere: { ...none, unknown: 1 } };
    for (const w of [null, work({ found: elsewhere }), work({ error: "x" }), work({ found: null, readAt: null })]) expect(home(w)).not.toContain("Nothing needs you:");
  });
  it("starts with the program lead, then has the charts, and no number cards that Organization has too", () => {
    const html = home(work());
    const at = ["Program lead", "Needs you", "What moved", "What is stuck", "Being worked on now"].map((x) => html.indexOf(`aria-label="${x}"`));
    expect(at.every((x) => x >= 0)).toBe(true);
    expect(at).toEqual([...at].sort((a, b) => a - b));
    expect(html).not.toContain("Snapshot");
  });
  it("shows a waiting session also when the folder holds no project", () => {
    const html = home(work({ found: { list: [], elsewhere: { ...none, waiting: 1 } } }), {});
    expect(html).toContain("1 thing needs you");
    expect(html).toContain('aria-label="Outside these projects: 1 waiting for an answer. Show the list"');
    expect(home(work(), {})).not.toContain("needs you");
  });
});
