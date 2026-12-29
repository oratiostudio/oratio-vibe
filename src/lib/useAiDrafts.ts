import { useCallback, useEffect, useState } from "react";
import type { AiDrafts } from "./aiDrafts";
import { api, isDesktop } from "./api";
import { PROPOSALS_CHANGED } from "./proposals";

/** What AI tools drafted. Another program writes it, so it is read again when the window comes to the front, and each minute. Local only. */
export function useAiDrafts(): { state: AiDrafts | null; set: (s: AiDrafts) => void; read: () => Promise<void> } {
  const [state, set] = useState<AiDrafts | null>(null);
  const read = useCallback(() => api.aiDrafts().then(set, (e) => set({ on: false, drafts: [], propose: false, proposed: [], error: String(e?.message ?? e) })), []);
  useEffect(() => {
    void read();
    if (!isDesktop) return;
    const again = () => { void read(); };
    const every = setInterval(again, 60_000);
    window.addEventListener("focus", again);
    window.addEventListener(PROPOSALS_CHANGED, again);
    return () => { clearInterval(every); window.removeEventListener("focus", again); window.removeEventListener(PROPOSALS_CHANGED, again); };
  }, [read]);
  return { state, set, read };
}
