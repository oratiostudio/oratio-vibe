/// <reference types="vite/client" />
import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { Detail } from "../components/Detail";
import css from "../styles.css?raw";
import { arrowStep } from "./board";
import { headline, inline, MAX_FULL_TEXT, mentions, paragraphs, wasCut, withoutId } from "./prose";
import type { Item, Project } from "./types";

describe("inline markers", () => {
  it("reads code and bold, and leaves a lone marker alone", () => {
    expect(inline("a `x ** y` and **b `c`** end")).toEqual([
      { t: "text", v: "a " }, { t: "code", v: "x ** y" }, { t: "text", v: " and " },
      { t: "bold", v: [{ t: "text", v: "b " }, { t: "code", v: "c" }] }, { t: "text", v: " end" },
    ]);
    for (const s of ["2 ** 8 is big", "a ` b", "src/**/*.ts"]) expect(inline(s)).toEqual([{ t: "text", v: s }]);
  });
});

describe("markers that are part of the text", () => {
  const plain = (s: string) => [{ t: "text", v: s }];
  it("keeps stars that are not bold", () => {
    for (const s of ["match **/*.ts and lib/**/x here", "from src/**/a to src/**/b now", "2**10 is less than 3**2 today"]) expect(inline(s)).toEqual(plain(s));
    expect(inline("run **now**, then (**later**)").filter((x) => x.t === "bold")).toHaveLength(2);
  });
  it("keeps a backtick held by a longer code span", () => {
    expect(inline("type ``a`b`` here")).toEqual([{ t: "text", v: "type " }, { t: "code", v: "a`b" }, { t: "text", v: " here" }]);
  });
  it("takes off an id with its separator inside the markers, leaving none behind", () => {
    for (const s of ["**Q7:** words", "**Q7.** words", "**Q7 —** words", "**Q7** — words", "`Q7`: words"]) expect(withoutId(s, "Q7")).toBe("words");
    expect(withoutId("**Q7: Title** words", "Q7")).toBe("**Title** words");
  });
});

describe("headline", () => {
  it("takes a bold opening, or a short first clause", () => {
    expect(headline("**Export view.** The rest of it.")).toEqual({ head: "Export view.", body: "The rest of it." });
    expect(headline("Owner decision: choose where the files are kept.")).toEqual({ head: "Owner decision:", body: "choose where the files are kept." });
    expect(headline("Add an export view. It writes one file per project.")).toEqual({ head: "Add an export view.", body: "It writes one file per project." });
  });
  it.each([
    "Short one. Tiny.",
    "Use a flag, e.g. The one already there, for this and nothing else at all",
    "Fix the parser (see: the notes) so that rows are read in full every time",
    "Run `a: b` through the parser so that rows are read in full every time",
    "Read https://example.invalid/a.b and then keep going without any other break",
    `${"a very long first sentence ".repeat(5)}ends here. Then more follows after it.`,
  ])("does not force one on %s", (s) => expect(headline(s)).toEqual({ head: null, body: s }));
});

describe("paragraphs", () => {
  const long = (s: string) => `${s} ${"and more words ".repeat(20)}`;
  it.each([
    [long("Do these: first thing; second thing; third thing;"), 4],
    [long("Steps (1) read it (2) write it (3) check it"), 4],
    [long("Steps 1) read it 2) write it"), 3],
    ["This is a plain sentence that goes on for a while. ".repeat(14), 3],
    [long("One; two"), 1],
    [long("Keep (a; b; c; d) together"), 1],
    ["short; one; two; three", 1],
  ])("breaks without losing a character: %s", (s, n) => {
    expect(paragraphs(s)).toHaveLength(n);
    expect(paragraphs(s).join("")).toBe(s);
  });
});

describe("ids and mentions", () => {
  it("takes off the id shown as a tag, keeping bold around the rest", () => {
    expect(withoutId("PX-03 — Add export", "PX-03")).toBe("Add export");
    expect(withoutId("**PX-03** — Add export", "PX-03")).toBe("Add export");
    expect(withoutId("**PX-03 — Add export.** More", "PX-03")).toBe("**Add export.** More");
    expect(withoutId("Add PX-03", null)).toBe("Add PX-03");
  });
  it("lists ids, spec sections and pull requests once each", () => {
    const m = mentions("PX-03 needs HD-043, Q54 and SPEC 8.3 (PR 12, #12), P1, UTF-8, V8, HD-043", [12, 14], new Set(["Q54"]), "PX-03");
    expect(m.map((x) => x.label)).toEqual(["HD-043", "Q54", "SPEC 8.3", "#12", "#14"]);
  });
  it("knows when the long form was cut", () => {
    expect(wasCut("a".repeat(MAX_FULL_TEXT))).toBe(false);
    expect(wasCut(`${"a".repeat(MAX_FULL_TEXT)}…`)).toBe(true);
  });
  it("steps on plain arrow keys outside fields only", () => {
    const key = (k: string, o = {}) => ({ key: k, altKey: false, ctrlKey: false, metaKey: false, shiftKey: false, ...o });
    expect([arrowStep(key("ArrowLeft"), false), arrowStep(key("ArrowRight"), false), arrowStep(key("ArrowUp"), false)]).toEqual([-1, 1, 0]);
    expect(arrowStep(key("ArrowLeft", { metaKey: true }), false)).toBe(0);
    expect(arrowStep(key("ArrowRight"), true)).toBe(0);
  });
});

describe("item details", () => {
  const item = (id: string, text: string, o: Partial<Item> = {}): Item => ({
    id, text, state: "todo", kind: "checkbox", file: "ROADMAP.md", line: 3, section: "Roadmap › Phase two", refs: [], tag: null, hash: "h", ...o,
  });
  const full = "PX-03 — Feed the llama: use `feed()` **daily** <img src=x>, see HD-043 and SPEC 8, then LASTWORD";
  const items = [item("a", "PX-03 — Feed the llama: use…", { rowId: "PX-03", refs: [9], fullText: full }), item("b", "HD-043 — Water", { rowId: "HD-043" })];
  const open = (masked = false, list = items) => renderToStaticMarkup(createElement(Detail, {
    p: { path: "/r/vault", name: "vault", items: list, codeTodos: [], prs: [], branches: [], sources: [], queue: { ready: [], onHold: [] } } as unknown as Project,
    wts: [], sel: { t: "item", id: "a" }, onSelect: () => {}, onClose: () => {}, masked, useGh: false,
  }));

  it("shows the whole text with code and bold as elements, and nothing as HTML", () => {
    const html = open();
    expect(html).toContain("LASTWORD");
    expect(html).toContain('<h2 class="dhead">Feed the llama:</h2>');
    expect(html).toContain("<code>feed()</code> <strong>daily</strong> &lt;img src=x&gt;");
  });
  it("links mentions that have a target and lists the rest", () => {
    const html = open();
    expect(html).toMatch(/<button type="button" class="chip" title="HD-043 — Water">HD-043<\/button>/);
    expect(html).toContain('<span class="chip">SPEC 8</span>');
    expect(html).toMatch(/<span class="chip" title="Not an open pull request[^"]*">#9<\/span>/);
  });
  it("shows none of the long form of a masked item", () => {
    const html = open(true);
    for (const w of ["LASTWORD", "llama", "HD-043", "SPEC 8", "ROADMAP.md", "Phase two"]) expect(html).not.toContain(w);
    expect(html).toContain("Private item");
  });
  it("lets the keyboard reach the scrolling body", () => {
    expect(open()).toContain('<div class="dbody" tabindex="0" role="group" aria-label="Details text">');
  });
  it("says when the text was cut", () => {
    expect(open()).not.toContain("shortened at 8,000");
    expect(open(false, [item("a", "x…", { fullText: `${"y".repeat(MAX_FULL_TEXT)}…` })])).toContain("shortened at 8,000 characters");
  });
  it("puts the actions in the bar under the body, and only the body scrolls", () => {
    expect(open()).toMatch(/<div class="dfoot"><div class="actions">/);
    expect(css).toMatch(/^\.dbody \{[^}]*overflow-y: auto/m);
    expect(css).toMatch(/^\.detail \{[^}]*width: min\(960px, 94vw\)[^}]*max-height: 90vh/m);
  });
});
