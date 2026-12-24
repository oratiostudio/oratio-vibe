import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { WatchNote, watchProblem } from "../components/WatchNote";
import type { Found, Project } from "./types";
import { firstSettings, NOTHING, notRead, take, UNREADABLE, type Action, type Watched, type WatchUpdate } from "./watch";

const found = (...paths: string[]) => paths.map((path) => ({ path, name: path }) as Found);
const list = (generation: number, paths: string[] | null, o: object = {}): Action => ({ kind: "list", generation, root: "/w", useGh: true, found: paths && found(...paths), error: null, githubWait: null, paused: false, searching: true, ...o });
const update = (path: string, o: Partial<WatchUpdate> = {}): Action => ({ kind: "project", generation: 1, path, error: null, recordedAt: null, recordError: null, readAt: 1, waiting: false, githubAt: null, githubError: null, github: null, ...o });
const data = (name: string) => ({ name }) as Project;
const run = (...a: Action[]): Watched => a.reduce(take, NOTHING);

describe("what the watcher sends", () => {
  it("is scanning until every project was read once", () => {
    const listed = run(list(1, ["/a", "/b"]));
    expect([listed.scanning, listed.slots["/a"].loading]).toEqual([true, true]);
    const half = take(listed, update("/a", { project: data("a") }));
    expect(half.scanning).toBe(true);
    expect(take(half, update("/b", { error: "no" }))).toMatchObject({ scanning: false, slots: { "/a": { data: { name: "a" } }, "/b": { error: "no" } } });
  });
  it("does not call a refresh of one project a scan", () => {
    const s = run(list(1, ["/a"]), update("/a", { project: data("a") }), update("/a", { waiting: true }));
    expect([s.scanning, s.slots["/a"].loading]).toEqual([false, true]);
  });
  it("ignores what belongs to an earlier folder or switch", () => {
    const s = run(list(2, ["/a"]));
    expect(take(s, update("/a", { project: data("old") }))).toBe(s);
    expect(take(s, list(1, ["/x"]))).toBe(s);
  });
  it("keeps the project and says why when a later look fails", () => {
    const s = run(list(1, ["/a"]), update("/a", { project: data("a") }), update("/a", { error: "timed out", readAt: 5 }));
    expect(s.slots["/a"]).toMatchObject({ data: { name: "a" }, error: undefined });
    expect(s.notes["/a"]).toMatchObject({ error: "timed out", readAt: 5 });
  });
  it("leaves the slots alone when only an age is new, so that nothing is drawn again for it", () => {
    const s = run(list(1, ["/a"]), update("/a", { project: data("a") }));
    const later = take(s, update("/a", { githubAt: 9 }));
    expect(later.slots).toBe(s.slots);
    expect(later.notes["/a"].githubAt).toBe(9);
  });
  it("adds and drops projects without touching the others", () => {
    const s = run(list(1, ["/a", "/b"]), update("/a", { project: data("a") }), update("/b", { project: data("b") }), list(1, ["/b", "/c"]));
    expect(Object.keys(s.slots)).toEqual(["/b", "/c"]);
    expect(s.slots["/b"].data?.name).toBe("b");
    expect(Object.keys(s.notes)).toEqual(["/b"]);
  });
  it("keeps the projects when the folder cannot be searched, and drops them for another folder", () => {
    const s = run(list(1, ["/a"]), update("/a", { project: data("a") }));
    expect(take(s, list(1, ["/a"], { error: "gone" }))).toMatchObject({ error: "gone", slots: { "/a": { data: { name: "a" } } } });
    expect(take(s, list(2, null, { root: "/v" }))).toMatchObject({ slots: {}, scanning: true });
    expect(run(list(1, null, { error: "gone" })).scanning).toBe(false);
  });
  it("waits for the owner after a start in a pause", () => {
    const paused = { paused: true, searching: false };
    const s = run(list(1, null, paused));
    expect(s).toMatchObject({ paused: true, unread: true, scanning: false });
    const asked = run(list(1, null, paused), { kind: "scan", root: "/w" });
    expect(asked).toMatchObject({ unread: false, scanning: true });
    const read = [list(1, null, { paused: true }), list(1, ["/a"], paused), update("/a", { project: data("a") })].reduce(take, asked);
    expect(read).toMatchObject({ paused: true, unread: false, scanning: false });
    expect(run(list(1, null, { ...paused, error: "gone" })).unread).toBe(false);
  });
  it("reads on what a pause in the first round held back", () => {
    const first = run(list(1, ["/a", "/b"]), update("/a", { project: data("a") }), update("/b", { waiting: false }));
    expect([first.scanning, notRead(first.slots["/b"]), notRead(first.slots["/a"])]).toEqual([false, true, false]);
    const on = take(first, update("/b", { waiting: true }));
    expect([on.slots["/b"].loading, notRead(on.slots["/b"])]).toEqual([true, false]);
  });
  it("shows a new scan of the same folder over what is there", () => {
    const s = run(list(1, ["/a"]), update("/a", { project: data("a") }), { kind: "scan", root: "/w" });
    expect([s.scanning, s.slots["/a"].loading, s.slots["/a"].data?.name]).toEqual([true, true, "a"]);
    expect(take(s, { kind: "scan", root: "/v" }).slots).toEqual({});
  });
});

describe("the first settings", () => {
  const old = { root: "/mine", gh: null, handed: false };
  it("are the ones the window kept, once", () => {
    expect(firstSettings("missing", old, "/h")).toEqual({ root: "/mine", useGh: true, note: null });
    expect(firstSettings("missing", { ...old, gh: "0" }, "/h").useGh).toBe(false);
    expect(firstSettings("missing", { root: null, gh: null, handed: false }, "/h").root).toBe("/h/GitHub");
  });
  it("never turn GitHub on when the file is damaged or was there before", () => {
    expect(firstSettings("damaged", old, "/h")).toEqual({ root: "/mine", useGh: false, note: UNREADABLE });
    expect(firstSettings("missing", { ...old, handed: true }, "/h")).toMatchObject({ useGh: false, note: UNREADABLE });
  });
});

describe("how a project's last looks went", () => {
  const note = { error: null, readAt: null, githubAt: 60_000, githubError: null, github: null };
  const draw = (o: object, masked = false, useGh = true) => renderToStaticMarkup(createElement(WatchNote, { note: { ...note, ...o }, useGh, masked }));
  it("gives the age of what GitHub said while it is asked", () => {
    expect(draw({})).toContain("GitHub updated");
    expect(draw({}, false, false)).not.toContain("GitHub");
  });
  it("says that a read failed, and hides why when private", () => {
    expect(draw({ error: "/secret/path" })).toContain("could not be read again");
    expect(draw({ error: "/secret/path" })).toContain("/secret/path");
    expect(draw({ error: "/secret/path" }, true)).not.toContain("secret");
    expect(draw({ githubError: "no access to secret" }, true)).not.toContain("secret");
  });
  it("says that what landed could not be saved, after what matters more", () => {
    expect(draw({ recordError: "/secret/disk" })).toContain("could not be saved to the record. (/secret/disk)");
    expect(draw({ recordError: "/secret/disk" }, true)).not.toContain("secret");
    expect(draw({ recordError: "x", githubError: "y" })).toContain("GitHub could not be read");
    const s = run(list(1, ["/a"]), update("/a", { project: data("a"), recordedAt: 5, recordError: "x" }));
    expect(s.notes["/a"]).toMatchObject({ recordedAt: 5, recordError: "x" });
  });
  it("announces the failure without its age", () => {
    const said = /role="status">([^<]*)</.exec(draw({ error: "x", readAt: 60_000 }))![1];
    expect(said).toContain("could not be read again");
    expect(said).not.toContain("updated");
    expect(draw({ error: "x", readAt: 60_000 })).toContain("from before, updated");
  });
  it("gives a card the failure without the error", () => {
    expect(watchProblem({ ...note, githubError: "secret" }, 120_000)).toBe("GitHub could not be read for this project. What is shown of it is from before, updated 1 min ago.");
    expect(watchProblem({ ...note, error: "secret", readAt: null }, 0)).not.toContain("secret");
    expect(watchProblem(note, 0)).toBeNull();
  });
});
