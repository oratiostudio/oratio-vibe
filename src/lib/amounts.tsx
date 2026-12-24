import { createContext, useContext, useState, type ReactNode } from "react";
import { fmtUsage } from "./run";
import type { ModelUse } from "./types";

/** Display preference, not cost data, so it is not under the cost prefix and is not removed by "delete every cost record". */
export const HIDE_KEY = "pe.ui.hideAmounts";
export const MASK = "••••";

export const usdText = (n: number, hidden: boolean) => (hidden ? MASK : `$${n.toFixed(2)}`);
export const usageText = (u: { cost?: number | null; tokens?: number | null; minutes?: number | null }, hidden: boolean) => (hidden ? (fmtUsage(u) ? MASK : "") : fmtUsage(u));

/** The usage reader's result line. While amounts are hidden it carries no counts (tokens, cache reads, messages) at all. */
export function usageReadText(u: { messages: number; sessions: number; cacheRead: number; filesSkipped: number; input?: number; output?: number; cacheCreation?: number; byModel?: ModelUse[] }, tokens: number | null, hidden: boolean): string {
  if (hidden) return `Usage read.${u.filesSkipped ? " Some files were skipped (too large or too many)." : ""}`;
  const n = (v: number) => v.toLocaleString();
  const split = u.input !== undefined && u.output !== undefined && u.cacheCreation !== undefined ? ` (input ${n(u.input)}, output ${n(u.output)}, cache creation ${n(u.cacheCreation)})` : "";
  return `Read ${u.messages} messages in ${u.sessions} ${u.sessions === 1 ? "session" : "sessions"}: ${tokens?.toLocaleString()} tokens${split}, plus ${u.cacheRead.toLocaleString()} cache reads not counted.${byModelText(u.byModel ?? [])}${u.filesSkipped ? ` ${u.filesSkipped} files skipped (too large or too many).` : ""}`;
}

/** " By model: claude-x 1,200, no name 30." Most tokens first; cache reads are not counted. */
const byModelText = (all: ModelUse[]): string => {
  const rows = all.map((m) => ({ name: m.model ?? "no name", tokens: m.input + m.output + m.cacheCreation })).sort((a, b) => b.tokens - a.tokens);
  return rows.length ? ` By model: ${rows.map((r) => `${r.name} ${r.tokens.toLocaleString()}`).join(", ")}.` : "";
};

/** The price line under a run's cost: no version, date or prices while amounts are hidden. */
export function priceUsedText(t: { version: number; updated: string } | null | undefined, hidden: boolean): string | null {
  if (!t) return null;
  return hidden ? "This run's amounts use a saved price table." : `This run's amounts use price table v${t.version} (${t.updated.slice(0, 10)}).`;
}

/** The current prices as text, or a mask while hidden. */
export function pricesText(cur: { version: number; perMillionTokens: number; perHour: number } | null, hidden: boolean): string {
  if (!cur) return "not set";
  return hidden ? MASK : `v${cur.version}: $${cur.perMillionTokens} per million tokens, $${cur.perHour} per hour`;
}

const Ctx = createContext<{ hidden: boolean; setHidden: (v: boolean) => void }>({ hidden: false, setHidden: () => {} });

const initial = (): boolean => { try { return localStorage.getItem(HIDE_KEY) === "1"; } catch { return false; } };

/** Hide-amounts switch for presenting or screen sharing. Every figure drawn through `useAmounts` honours it. */
export function AmountsProvider({ children }: { children: ReactNode }) {
  const [hidden, set] = useState(initial);
  const setHidden = (v: boolean) => { set(v); try { localStorage.setItem(HIDE_KEY, v ? "1" : "0"); } catch { /* the choice just does not persist */ } };
  return <Ctx.Provider value={{ hidden, setHidden }}>{children}</Ctx.Provider>;
}

export function useAmounts() {
  const { hidden, setHidden } = useContext(Ctx);
  return { hidden, setHidden, usd: (n: number) => usdText(n, hidden), usage: (u: Parameters<typeof usageText>[0]) => usageText(u, hidden) };
}
