import { useState } from "react";

/** Display preference for screen sharing. Not cost data, so it sits outside the cost prefix. */
export const HIDE_PRIVATE_KEY = "pe.ui.hidePrivate";

export function useHidePrivate() {
  const [hidden, set] = useState<boolean>(() => { try { return localStorage.getItem(HIDE_PRIVATE_KEY) === "1"; } catch { return false; } });
  const setHidden = (v: boolean) => { set(v); try { localStorage.setItem(HIDE_PRIVATE_KEY, v ? "1" : "0"); } catch { /* the choice just does not persist */ } };
  return { hidden, setHidden };
}
