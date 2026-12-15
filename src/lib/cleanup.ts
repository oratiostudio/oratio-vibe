import type { CleanupCandidate, CleanupRequest } from "./types";

const key = (c: CleanupCandidate) => `${c.kind}\u0000${c.target}`;
export const candidateKey = key;

/** What the owner has to tick before this candidate can run: its warning, or the live-check acknowledgement. */
export function ackText(c: CleanupCandidate): string | null {
  if (c.warning) return c.warning;
  if (c.processAck) return "This system cannot check whether a program is running in the worktree. I have checked that nothing is using it.";
  return null;
}

/** The requests for the selected candidates. Selected candidates that need an acknowledgement go in only with `ack` true when ticked. */
export function buildRequests(all: CleanupCandidate[], selected: Set<string>, acked: Set<string>): CleanupRequest[] {
  return all.filter((c) => selected.has(key(c))).map((c) => ({ kind: c.kind, target: c.target, ack: acked.has(key(c)) }));
}

/** Selected candidates whose acknowledgement is still missing: the dialog's confirm button stays off while this is not empty. */
export function missingAcks(all: CleanupCandidate[], selected: Set<string>, acked: Set<string>): CleanupCandidate[] {
  return all.filter((c) => selected.has(key(c)) && ackText(c) !== null && !acked.has(key(c)));
}
