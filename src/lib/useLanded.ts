import { api } from "./api";
import { committedStamp, landedStamp, LIFETIME_MS, MOVING_MS, pages } from "./cache";
import { landedProblem, refreshPage } from "./landed";
import type { Landed, Project } from "./types";
import { useCached } from "./useCached";

/** What landed, read once for the Landed and Spot checks views. Every read saves what it saw to the record. */
export function useLanded(p: Project, useGh: boolean, active: boolean) {
  const key = `landed:${useGh}:${p.path}`;
  const moving = p.prs.length > 0 || !!pages.get<Landed>(key)?.value?.rows.some((r) => r.checks === "pending");
  const { entry, refresh } = useCached<Landed>(key, {
    scope: p.path,
    stamp: landedStamp(p),
    local: committedStamp(p),
    lifetime: moving ? MOVING_MS : LIFETIME_MS,
    active,
    merge: refreshPage,
    // the read was saved to the record even when its list is not shown: say what came of that
    keep: (shown, rejected) => ({ ...shown, record: rejected.record }),
    read: (ask) => api.landed(p, useGh, null, ask.fresh).then((value) => ({ value, problem: landedProblem(value.github) })),
  });
  return { key, entry, refresh };
}
