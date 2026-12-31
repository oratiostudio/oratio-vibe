import { describe, expect, it, vi } from "vitest";
import { fetchesOnRefresh, refreshProject } from "./refresh";

const here = { git: true, remote: "git@github.com:owner/name.git", remoteOnly: false };

describe("Refresh on a project's page", () => {
  it("fetches only a folder whose origin is on github.com, with GitHub lookups on", () => {
    expect(fetchesOnRefresh(here, true)).toBe(true);
    expect(fetchesOnRefresh({ ...here, remote: "https://github.com/owner/name" }, true)).toBe(true);
    expect(fetchesOnRefresh(here, false)).toBe(false);
    expect(fetchesOnRefresh({ ...here, remote: "https://example.com/owner/name" }, true)).toBe(false);
    expect(fetchesOnRefresh({ ...here, remote: "https://notgithub.com/owner/name" }, true)).toBe(false);
    expect(fetchesOnRefresh({ ...here, remote: null }, true)).toBe(false);
    expect(fetchesOnRefresh({ ...here, git: false }, true)).toBe(false);
    expect(fetchesOnRefresh({ ...here, remoteOnly: true }, true)).toBe(false);
  });

  it("reads the project after the fetch", async () => {
    const order: string[] = [];
    const said = await refreshProject(async () => { order.push("fetch"); }, () => order.push("read"));
    expect([said, order]).toEqual([null, ["fetch", "read"]]);
  });

  it("still reads it when the fetch fails, and says so", async () => {
    const read = vi.fn();
    const said = await refreshProject(() => Promise.reject("No network."), read);
    expect(said).toBe("Read again, but nothing was fetched from GitHub. No network.");
    expect(read).toHaveBeenCalledOnce();
  });

  it("only reads where there is nothing to fetch", async () => {
    const read = vi.fn();
    expect(await refreshProject(null, read)).toBeNull();
    expect(read).toHaveBeenCalledOnce();
  });
});
