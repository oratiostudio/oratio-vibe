import type { ApprovedItem, HeldItem, Item, LedgerStatus, Project, RunRecord } from "./types";

/** Items of the project's queue in the owner's order, as full items. */
export function queueItems(p: Project, order: string[]): Item[] {
  const by = new Map(p.items.map((i) => [i.id, i]));
  return order.map((id) => by.get(id)).filter((i): i is Item => !!i);
}

export function moveId(order: string[], id: string, delta: -1 | 1): string[] {
  const at = order.indexOf(id);
  const to = at + delta;
  if (at < 0 || to < 0 || to >= order.length) return order;
  const next = [...order];
  [next[at], next[to]] = [next[to], next[at]];
  return next;
}

/** The first `n` ids of the order. */
export function topN(order: string[], n: number): string[] {
  return order.slice(0, Math.max(0, Math.floor(n)));
}

/** What is sent to the hand-off: the included items in the owner's order, and everything on hold. */
export function buildApproval(p: Project, order: string[], included: Set<string>): { items: ApprovedItem[]; onHold: HeldItem[] } {
  const items = queueItems(p, order)
    .filter((i) => included.has(i.id))
    .map((i) => ({ id: i.id, text: i.text, hash: i.hash, file: i.file, line: i.line, section: i.section }));
  const by = new Map(p.items.map((i) => [i.id, i]));
  const onHold = p.queue.onHold.flatMap((h) => {
    const i = by.get(h.id);
    return i ? [{ id: h.id, text: i.text, reason: h.reason }] : [];
  });
  return { items, onHold };
}

/**
 * Approved items whose tracker row is no longer there as approved. Ids shift between scans, so rows are
 * matched by file and text hash: a row that was edited or finished no longer matches.
 */
export function changedSince(p: Project, rec: RunRecord): ApprovedItem[] {
  return rec.items.filter((a) => !p.items.some((i) => i.file === a.file && i.hash === a.hash));
}

export const LEDGER_META: Record<LedgerStatus, { glyph: string; label: string; lane: "now" | "next" | "blocked" | "done" }> = {
  queued: { glyph: "○", label: "Queued", lane: "next" },
  building: { glyph: "▶", label: "Building", lane: "now" },
  inReview: { glyph: "◐", label: "In review", lane: "now" },
  merged: { glyph: "✓", label: "Merged", lane: "done" },
  parked: { glyph: "⏸", label: "Parked", lane: "blocked" },
  blocked: { glyph: "■", label: "Blocked", lane: "blocked" },
  needsDecision: { glyph: "?", label: "Needs decision", lane: "blocked" },
  unknown: { glyph: "·", label: "Unclear", lane: "next" },
};

/** A ledger row says "in review" but its pull request is already merged (or closed): the ledger is behind. */
export function ledgerBehind(status: LedgerStatus, prState: string | null): string | null {
  if (prState === "merged" && status !== "merged") return "its pull request is already merged";
  if (prState === "closed" && status !== "parked" && status !== "merged") return "its pull request was closed";
  return null;
}

export function resumePrompt(leadPrompt: string | null, ledgerPath: string): string {
  const lead = leadPrompt ? `Follow the operating prompt \`${leadPrompt}\` in this repository.` : "Work carefully, one item at a time.";
  return `${lead} Resume the run recorded in the ledger \`${ledgerPath}\`: read it, check its branches and pull requests still exist, and continue from where each item stopped. Ask before anything outward-facing.`;
}
