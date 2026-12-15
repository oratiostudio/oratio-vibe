import { createContext, useContext, useState, type ReactNode } from "react";
import { fmtUsage } from "./run";

/** Display preference, not cost data, so it is not under the cost prefix and is not removed by "delete every cost record". */
export const HIDE_KEY = "pe.ui.hideAmounts";
export const MASK = "••••";

export const usdText = (n: number, hidden: boolean) => (hidden ? MASK : `$${n.toFixed(2)}`);
export const usageText = (u: { cost?: number | null; tokens?: number | null; minutes?: number | null }, hidden: boolean) => (hidden ? (fmtUsage(u) ? MASK : "") : fmtUsage(u));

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
