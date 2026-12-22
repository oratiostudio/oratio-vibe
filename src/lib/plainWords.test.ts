import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it, vi } from "vitest";
import { AuditLog } from "../components/AuditLog";
import { LiveLanes } from "../components/LiveLanes";
import { AgentBadge } from "../components/ui";
import { api } from "./api";
import { stateMark } from "./live";
import { LEDGER_META } from "./run";

// Primer imports CSS, which the node test environment cannot load
vi.mock("@primer/react", () => ({ Label: ({ children }: { children: unknown }) => createElement("span", null, children as string) }));

describe("plain words", () => {
  const badge = (agentic: boolean) => renderToStaticMarkup(createElement(AgentBadge, { agentic, signals: [] }));

  it("says whether AI agents are used, without jargon", () => {
    expect(badge(true)).toContain("Uses AI agents");
    expect(badge(false)).toContain("No AI agents seen");
    expect(badge(true) + badge(false)).not.toMatch(/agentic|plain repo/i);
  });

  it("uses the same words where the desktop app is needed", async () => {
    await expect(api.saveProgrammes([])).rejects.toThrow("Saving project groups needs the desktop app");
    await expect(api.manifestStarter("/x", false)).rejects.toThrow("Drafting the project file needs the desktop app");
  });

  it("calls a parked job set aside", () => {
    expect([stateMark("parked").word, LEDGER_META.parked.label]).toEqual(["Set aside", "Set aside"]);
  });

  it("offers Retry for a stopped job", () => {
    const lanes = [{ job: { job: { id: 3, repository: "o/a", itemId: "i1", state: "parked", pr: null, updatedAt: 0 }, createdAt: 0, feed: null }, masked: false }];
    const html = renderToStaticMarkup(createElement(LiveLanes, { lanes, now: 0, useGh: false, hideAmounts: false, send: () => {} }));
    expect(html).toContain('aria-label="Retry job 3"');
    expect(html).toContain("▷ Retry");
  });

  it("says when no changes are recorded", () => {
    expect(renderToStaticMarkup(createElement(AuditLog, { entries: [], truncated: false, masked: () => false }))).toContain("No changes recorded yet.");
  });
});
