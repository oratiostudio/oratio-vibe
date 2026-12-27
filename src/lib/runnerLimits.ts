/** The runner's job limits as `runner.json` writes them (docs/specs/lead-runner.md, C5). */
export interface JobLimits { tokens: number; usd: number; turns: number; minutes: number }

export type LimitsView =
  | { state: "missing"; path: string }
  | { state: "invalid"; path: string }
  | { state: "byHand"; path: string; why: string }
  | { state: "ok"; path: string; enabled: boolean; limits: JobLimits };

export const FIELDS: { key: keyof JobLimits; label: string; help: string; min: number; max: number; whole: boolean }[] = [
  { key: "tokens", label: "Tokens", help: "Cache reads are not counted.", min: 1, max: Number.MAX_SAFE_INTEGER, whole: true },
  { key: "usd", label: "Estimated dollars", help: "An estimate, never a bill.", min: 0.01, max: 1_000_000, whole: false },
  { key: "turns", label: "Turns", help: "Model messages.", min: 1, max: Number.MAX_SAFE_INTEGER, whole: true },
  { key: "minutes", label: "Minutes of agent time", help: "At most a week.", min: 1, max: 7 * 24 * 60, whole: true },
];

export type Draft = Record<keyof JobLimits, string>;

export const draftOf = (l: JobLimits): Draft => ({ tokens: String(l.tokens), usd: String(l.usd), turns: String(l.turns), minutes: String(l.minutes) });

/** The typed limits, or what is wrong with the first bad one. */
export function parseLimits(draft: Draft): { limits: JobLimits } | { error: string } {
  const limits = { tokens: 0, usd: 0, turns: 0, minutes: 0 };
  for (const f of FIELDS) {
    const text = draft[f.key].trim();
    const n = Number(text);
    if (!text || !Number.isFinite(n) || n < f.min || n > f.max || (f.whole && !Number.isInteger(n))) {
      const upTo = f.max === Number.MAX_SAFE_INTEGER ? "or more" : `to ${f.max}`;
      return { error: `${f.label}: give ${f.whole ? "a whole number" : "a number"}, ${f.min} ${upTo}.` };
    }
    limits[f.key] = n;
  }
  return { limits };
}
