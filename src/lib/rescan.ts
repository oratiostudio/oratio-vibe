/** Minimum gap between automatic rescans when the window regains focus. */
export const RESCAN_INTERVAL_MS = 30_000;

/**
 * Whether to rescan automatically now. `lastScanMs` is when the last scan started or finished (0 if none yet).
 * Never while a scan is running or the window is hidden, and at most once per interval.
 */
export function shouldRescan(lastScanMs: number, nowMs: number, scanning: boolean, hidden: boolean, intervalMs = RESCAN_INTERVAL_MS): boolean {
  if (scanning || hidden) return false;
  return nowMs - lastScanMs >= intervalMs;
}
