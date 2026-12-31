/// <reference types="vite/client" />
import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { FlightList, RunningNow } from "../components/HomePanels";
import { Sidebar } from "../components/Sidebar";
import type { Project } from "./types";
import css from "../styles.css?raw";

const proj = (name: string, o: Partial<Project> = {}) => ({
  path: `/r/${name}`, name, items: [], counts: { done: 0, partial: 0, todo: 0, blocked: 0 }, percent: 0, prs: [], branches: [], dirty: 0,
  manifest: { state: "absent" }, ...o,
}) as unknown as Project;
const common = { scanning: false, unread: 0, hidePrivate: false, onOpen: () => {} };

describe("sidebar", () => {
  const nav = (o: Partial<Parameters<typeof Sidebar>[0]> = {}) =>
    renderToStaticMarkup(createElement(Sidebar, { view: "home", current: true, runnerOn: true, counts: { home: 1, org: 3, program: 1, projects: 2 }, onSelect: () => {}, ...o }));

  it("lists the views that exist, with counts where there is data", () => {
    const html = nav();
    expect([...html.matchAll(/<span class="navlabel">([^<]+)<\/span>/g)].map((m) => m[1])).toEqual(["Oratio Vibe", "Home", "Organization", "Program", "Projects", "Live", "Advanced"]);
    expect(html).toContain('aria-label="Home, 1 thing needs you"');
    expect(html).toContain('aria-label="Organization, 3 organizations"');
    expect(html).toContain('aria-label="Program, 1 project group"');
    expect(html).toContain('aria-label="Projects, 2 projects"');
  });
  it("shows no count for zero and no current page inside a project", () => {
    const html = nav({ counts: { home: 0, org: 0 }, current: false });
    expect(html).not.toContain("navcount");
    expect(html).not.toContain("aria-current");
  });
});

describe("Home panels", () => {
  it("masks running items of a private project", () => {
    const rows = [{ p: proj("vault"), text: "Ship the llama", kind: "item" as const }];
    const html = renderToStaticMarkup(createElement(FlightList, { hidePrivate: true, onOpen: () => {}, rows }));
    expect(renderToStaticMarkup(createElement(RunningNow, { ...common, hidePrivate: true, rows }))).toContain('aria-label="Items in progress: 1. Show the list"');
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
    // An ordinary button must stand out from what it sits on: its text at 4.5:1, its outline at 3:1.
    for (const s of ["rest", "hover", "active"]) check(`button text ${s}`, rgb(t["--fgColor-default"]), rgb(t[`--button-default-bgColor-${s}`]));
    for (const [k, bg] of grounds) { const r = ratio(rgb(t["--button-default-borderColor-rest"]), bg); if (!(r >= 3)) low.push(`button outline on ${k} ${r.toFixed(2)}`); }
    // Primer's disabled primary button is green, so the disabled state (Scan while scanning) has tokens too.
    check("primary button disabled", rgb(t["--button-primary-fgColor-disabled"]), rgb(t["--button-primary-bgColor-disabled"]));
    expect(low).toEqual([]);
  });
});

describe("control sizes", () => {
  const sources = import.meta.glob("../{App.tsx,components/*.tsx}", { query: "?raw", import: "default", eager: true }) as Record<string, string>;
  const tags = Object.entries(sources).flatMap(([file, text]) => [...text.matchAll(/<(Button|IconButton|Select|TextInput|SegmentedControl|button|select|input)\b(?:=>|[^>])*>/g)].map((m) => ({ file, name: m[1], tag: m[0] })));
  it("uses one size for every button, menu and field", () => {
    expect(tags.length).toBeGreaterThan(100);
    expect(tags.filter((t) => /^[A-Z]/.test(t.name) && /\bsize=/.test(t.tag)).map((t) => `${t.file}: ${t.tag}`)).toEqual([]);
    // a bare menu or button would fall back to the browser's own look
    expect(tags.filter((t) => t.name === "select" || (t.name === "button" && !/className=|aria-current=|aria-pressed=/.test(t.tag))).map((t) => `${t.file}: ${t.tag}`)).toEqual([]);
    expect(css).toMatch(/--control-medium-size: var\(--control\)/);
    for (const c of ["TextInput", "SegmentedControl"]) expect(css).toMatch(new RegExp(`\\[data-component="${c}"\\] \\{[^}]*height: var\\(--control\\)`));
  });
  it("keeps a hit area that covers a card inside that card", () => {
    // `.pick` and `.opens` stretch over the nearest positioned ancestor: without a `.pickable` card that is the whole window
    for (const [file, text] of Object.entries(sources)) if (/className="[^"]*\b(pick|opens)\b/.test(text)) expect(text, file).toMatch(/className="[^"]*\bpickable\b/);
  });
});
