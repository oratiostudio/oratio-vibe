import { useEffect, useState } from "react";
import { api, isDesktop } from "./api";

/** Any failure to find out reads as off, without a message. */
export const readRunnerOn = (read: () => Promise<boolean>): Promise<boolean> => Promise.resolve().then(read).then((on) => on === true, () => false);

/** Whether the background runner is on, asked again whenever `again` changes. */
export function useRunnerOn(again: unknown): boolean {
  // a browser has sample data only, so Live stays reachable there
  const [on, setOn] = useState(!isDesktop);
  useEffect(() => {
    if (!isDesktop) return;
    let live = true;
    void readRunnerOn(api.runnerOn).then((v) => { if (live) setOn(v); });
    return () => { live = false; };
  }, [again]);
  return on;
}
