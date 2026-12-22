/// <reference types="vite/client" />
import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { ProjectList, projectStatus, RunningNow } from "../components/HomePanels";
import { Sidebar } from "../components/Sidebar";
import type { Item, Project, State } from "./types";
import css from "../styles.css?raw";

const item = (text: string, state: State): Item => ({ id: "i0", text, state, kind: "checkbox", file: "ROADMAP.md", line: 1, section: "", refs: [], tag: null, hash: "h", rowId: null });
const proj = (name: string, o: Partial<Project> = {}) => ({
  path: `/r/${name}`, name, items: [], counts: { done: 0, partial: 0, todo: 0, blocked: 0 }, percent: 0, prs: [], branches: [], dirty: 0,
  manifest: { state: "absent" }, ...o,
}) as unknown as Project;
const common = { scanning: false, unread: 0, hidePrivate: false, onOpen: () => {} };

describe("sidebar", () => {
  const nav = (o: Partial<Parameters<typeof Sidebar>[0]> = {}) =>
    renderToStaticMarkup(createElement(Sidebar, { view: "projects", current: true, counts: { projects: 1, org: 3 }, onSelect: () => {}, ...o }));

  it("lists the views that exist, with counts where there is data", () => {
    const html = nav();
    expect([...html.matchAll(/<span>([^<]+)<\/span>/g)].map((m) => m[1])).toEqual(["Home", "Organization", "Live", "Agents", "Timeline"]);
    expect(html).toContain('aria-label="Home, 1 thing needs you"');
    expect(html).toContain('aria-label="Organization, 3 projects"');
  });
  it("shows no count for zero and no current page inside a project", () => {
    const html = nav({ counts: { projects: 0, org: 0 }, current: false });
    expect(html).not.toContain("navcount");
    expect(html).not.toContain("aria-current");
  });
});

describe("Home panels", () => {
  it("says one line about each project", () => {
    expect(projectStatus(proj("a"), false)).toBe("No task list");
    const todo = proj("a", { items: [item("Share a link", "todo")] });
    expect(projectStatus(todo, false)).toBe("Next: Share a link");
    expect(projectStatus(todo, true)).toBe("Next: Private item");
    expect(projectStatus(proj("a", { items: [item("x", "blocked")], counts: { done: 0, partial: 0, todo: 0, blocked: 1 } }), false)).toBe("1 blocked");
    expect(projectStatus(proj("a", { items: [item("x", "done")] }), false)).toBe("All done");
  });
  it("lists a few projects and says how many are below", () => {
    const html = renderToStaticMarkup(createElement(ProjectList, { ...common, projects: "abcdefgh".split("").map((n) => proj(n)) }));
    expect(html.match(/<button/g)).toHaveLength(6);
    expect(html).toContain("2 more in the full list below");
  });
  it("masks running items of a private project", () => {
    const rows = [{ p: proj("vault"), text: "Ship the llama", kind: "item" as const }];
    const html = renderToStaticMarkup(createElement(RunningNow, { ...common, hidePrivate: true, rows }));
    expect(html).not.toContain("llama");
    expect(html).toContain("Private item");
  });
  it("does not call an unfinished read empty", () => {
    const render = (o: object) => renderToStaticMarkup(createElement(RunningNow, { ...common, rows: [], ...o }));
    expect(render({ scanning: true })).toContain("Reading projects");
    expect(render({ unread: 1 })).toContain("in what has been read");
    expect(render({})).toContain("Nothing is marked in progress");
  });
});

/** Text contrast of the theme tokens in styles.css. */
describe("theme tokens", () => {
  const block = (name: string) => {
    const from = css.indexOf(`/* theme:${name} */`);
    const body = css.slice(from, css.indexOf("}", from));
    return Object.fromEntries([...body.matchAll(/(--[\w-]+):\s*(#[0-9a-f]{6,8});/gi)].map((m) => [m[1], m[2]]));
  };
  const rgb = (hex: string, under = [0, 0, 0]) => {
    const [r, g, b, a = 255] = hex.slice(1).match(/../g)!.map((x) => parseInt(x, 16));
    return [r, g, b].map((c, i) => (c * a + under[i] * (255 - a)) / 255);
  };
  const lum = (c: number[]) => {
    const [r, g, b] = c.map((x) => (x / 255 <= 0.04045 ? x / 255 / 12.92 : ((x / 255 + 0.055) / 1.055) ** 2.4));
    return 0.2126 * r + 0.7152 * g + 0.0722 * b;
  };
  const ratio = (a: number[], b: number[]) => (Math.max(lum(a), lum(b)) + 0.05) / (Math.min(lum(a), lum(b)) + 0.05);

  it("uses the same dark values for Dark and for System", () => {
    expect(Object.keys(block("dark")).length).toBeGreaterThan(20);
    expect(block("system-dark")).toEqual(block("dark"));
  });
  it.each(["light", "dark"])("keeps %s text at 4.5:1 or more", (name) => {
    const t = block(name);
    const low: string[] = [];
    const check = (label: string, fg: number[], bg: number[]) => { if (!(ratio(fg, bg) >= 4.5)) low.push(`${label} ${ratio(fg, bg).toFixed(2)}`); };
    const grounds = ["--bgColor-default", "--surface", "--bgColor-muted"].map((k) => [k, rgb(t[k])] as const);
    for (const fg of ["default", "muted", "accent", "success", "attention", "danger", "done"]) {
      for (const [k, bg] of grounds) check(`${fg} on ${k}`, rgb(t[`--fgColor-${fg}`]), bg);
    }
    for (const [k, bg] of grounds) check(`accent on accent-muted over ${k}`, rgb(t["--fgColor-accent"]), rgb(t["--bgColor-accent-muted"], bg));
    check("on emphasis", rgb(t["--fgColor-onEmphasis"]), rgb(t["--bgColor-accent-emphasis"]));
    for (const s of ["rest", "hover", "active"]) check(`primary button ${s}`, rgb(t["--button-primary-fgColor-rest"]), rgb(t[`--button-primary-bgColor-${s}`]));
    // Primer's disabled primary button is green, so the disabled state (Scan while scanning) has tokens too.
    check("primary button disabled", rgb(t["--button-primary-fgColor-disabled"]), rgb(t["--button-primary-bgColor-disabled"]));
    expect(low).toEqual([]);
  });
});
