// How a row's text is laid out in the details dialog. Display only: nothing here changes what the text says.

/** The core's `parse::MAX_FULL_TEXT`. A longer `fullText` was cut there, with an ellipsis added. */
export const MAX_FULL_TEXT = 8000;
export const wasCut = (fullText: string): boolean => [...fullText].length > MAX_FULL_TEXT;

export type Inline = { t: "text" | "code"; v: string } | { t: "bold"; v: Inline[] };

// `**` is a bold marker only where it opens or closes a word, so the stars of `src/**/*.ts` or `2**10` are kept.
const BOLD = /(?<![^\s([{"'“‘—–:\u0000])\*\*(?=[^\s*/])((?:(?!\*\*).)*?[^\s*/])\*\*(?=$|[\s)\]}.,;:!?"'”’—–\-\u0000])/;

/** Backtick code and `**bold**`. A marker without a partner stays as written. */
export function inline(s: string): Inline[] {
  const out: Inline[] = [];
  const codes: string[] = [];
  // Code is taken out first, so `**` inside it is not read as bold.
  // A span closes on a run of as many backticks as opened it, so it can hold a backtick.
  const held = s.replace(/(?<!`)(`+)(?!`)([\s\S]*?[^`])\1(?!`)/g, (_, _ticks: string, c: string) => `\u0000${codes.push(c) - 1}\u0000`);
  const plain = (t: string, into: Inline[]) =>
    t.split(/\u0000(\d+)\u0000/).forEach((v, n) => {
      if (n % 2) into.push({ t: "code", v: codes[Number(v)] });
      else if (v) into.push({ t: "text", v });
    });
  held.split(BOLD).forEach((part, n) => {
    if (n % 2 === 0) return plain(part, out);
    const v: Inline[] = [];
    plain(part, v);
    out.push({ t: "bold", v });
  });
  return out;
}

/** For each character, whether it is outside brackets, code and bold, so the text may be broken after it. */
function openness(s: string): boolean[] {
  let depth = 0, code = false, bold = false;
  const out: boolean[] = [];
  for (let i = 0; i < s.length; i++) {
    const c = s[i];
    if (c === "`") code = !code;
    else if (!code) {
      if (c === "(" || c === "[") depth++;
      else if (c === ")" || c === "]") depth = Math.max(0, depth - 1);
      else if (c === "*" && s[i + 1] === "*") { bold = !bold; out.push(!bold && depth === 0); i++; }
    }
    out.push(depth === 0 && !code && !bold);
  }
  return out;
}

const HEAD_MIN = 8;
const HEAD_MAX = 90;
const ABBREVIATION = /(?:^|[\s(])(?:e\.g|i\.e|vs|etc|cf|no|approx|incl|fig|sec|st|dr|mr|ms|[A-Za-z]|\d+)\.$/i;

/**
 * A headline and the rest, when the text has a natural one: a bold opening, or a short first clause ending in a colon or a
 * full stop. Otherwise no headline. Joined with a space they are the original, apart from the bold markers of a bold opening.
 */
export function headline(text: string): { head: string | null; body: string } {
  const none = { head: null, body: text };
  const bold = /^\*\*([^*]+)\*\*(?:\s+|$)/.exec(text);
  if (bold) return bold[1].length <= HEAD_MAX * 1.5 ? { head: bold[1], body: text.slice(bold[0].length) } : none;
  const open = openness(text);
  const end = /[:.?!](?= \S)/g;
  for (let m = end.exec(text); m && m.index < HEAD_MAX; m = end.exec(text)) {
    const at = m.index;
    if (!open[at] || at + 1 < HEAD_MIN) continue;
    const head = text.slice(0, at + 1), body = text.slice(at + 2);
    if (m[0] !== ":" && (!/^[A-Z0-9`*(]/.test(body) || ABBREVIATION.test(head))) continue;
    // Too little left over to be worth splitting off.
    return body.length < 24 ? none : { head, body };
  }
  return none;
}

const LONG = 280;

/** Where each item of a "1) … 2) …" or "(1) … (2) …" run starts. Only a run counting up from 1 is one. */
function numbered(s: string, open: boolean[]): number[] {
  for (const re of [/(?<= )\((\d{1,2})\) /g, /(?<= )(\d{1,2})\) /g]) {
    const at: number[] = [];
    for (const m of s.matchAll(re)) if (Number(m[1]) === at.length + 1 && open[m.index - 1]) at.push(m.index);
    if (at.length > 1) return at;
  }
  return [];
}

/** Break a long run into paragraphs at list numbers, semicolons or, failing those, sentences. Joined, they are the input. */
export function paragraphs(text: string): string[] {
  if (text.length <= LONG) return [text];
  const open = openness(text);
  const after = (re: RegExp) => [...text.matchAll(re)].filter((m) => open[m.index]).map((m) => m.index + m[0].length);
  let cuts = numbered(text, open);
  if (!cuts.length) {
    const semis = after(/; /g);
    if (semis.length > 1) cuts = semis;
  }
  if (!cuts.length) {
    let last = 0;
    for (const at of after(/[.?!] (?=[A-Z`*])/g)) {
      if (at - last >= LONG && text.length - at > 80 && !ABBREVIATION.test(text.slice(0, at - 1))) { cuts.push(at); last = at; }
    }
  }
  return [0, ...cuts].map((from, n) => text.slice(from, cuts[n] ?? text.length)).filter(Boolean);
}

/** Take off the leading id that is already shown as a tag, keeping any bold opening around the words after it. */
export function withoutId(text: string, tag: string | null): string {
  if (!tag) return text;
  const sep = String.raw`\s*(?:[—–:|·]|-(?=\s)|\.(?=\s|\*\*|\x60))?\s*`;
  // The id alone in bold or code, with its separator inside or after the markers ("**Q7:** words").
  const wrapped = new RegExp(String.raw`^(\*\*|\x60)${tag}${sep}\1${sep}`).exec(text);
  if (wrapped) return text.slice(wrapped[0].length);
  const m = new RegExp(String.raw`^(\*\*)?${tag}${sep}`).exec(text);
  return m ? (m[1] ?? "") + text.slice(m[0].length) : text;
}

export interface Mention { kind: "id" | "spec" | "pr"; label: string; n?: number }

// Names that look like ids and are not.
const NOT_IDS = /^(?:P[0-3]|(?:UTF|SHA|ISO|MD|X|GPT|ES|H)-?\d+)$/;

/**
 * The ids, spec sections and pull requests a row's text mentions, in order, without repeats. A bare id such as `Q54` counts
 * only when a row has it (`known`), since many words look like one. `prs` are the numbers the scan already found.
 */
export function mentions(text: string, prs: number[], known: Set<string>, own?: string | null): Mention[] {
  const out = new Map<string, Mention>();
  const found = /\b(?:SPEC|Spec|spec)\s+(\d+(?:\.\d+)*)|(?:\bPRs?\s*#?|\b[Pp]ull request\s*#?|#)(\d{1,6})\b|\b([A-Z]{1,5}-\d{1,5}|[A-Z]{1,3}\d{1,5})\b/g;
  for (const m of text.matchAll(found)) {
    if (m[1]) out.set(`spec ${m[1]}`, { kind: "spec", label: `SPEC ${m[1]}` });
    else if (m[2]) out.set(`#${m[2]}`, { kind: "pr", label: `#${m[2]}`, n: Number(m[2]) });
    else if (m[3] !== own && !NOT_IDS.test(m[3]) && (m[3].includes("-") || known.has(m[3]))) out.set(m[3], { kind: "id", label: m[3] });
  }
  for (const n of prs) if (!out.has(`#${n}`)) out.set(`#${n}`, { kind: "pr", label: `#${n}`, n });
  return [...out.values()];
}
