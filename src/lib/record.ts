// Pure rules of the permanent record's export form.
import type { AuditRange } from "./types";

/** Local midnight at the start of a `YYYY-MM-DD` day, plus `add` days, in seconds since the Unix epoch. */
function midnight(day: string, add: number): number {
  const [y, m, d] = day.split("-").map(Number);
  return new Date(y, m - 1, d + add).getTime() / 1000;
}

/** The range for the export, both days included, in this computer's time zone. `null` leaves that side open. */
export function auditRange(fromDay: string | null, toDay: string | null, timeZone = Intl.DateTimeFormat().resolvedOptions().timeZone || "UTC"): AuditRange {
  return {
    fromDay, toDay, timeZone,
    fromSecs: fromDay ? midnight(fromDay, 0) : null,
    toSecs: toDay ? midnight(toDay, 1) : null,
  };
}
