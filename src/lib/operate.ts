/** The Operate page: a fixed checklist for a project that runs a service, and the owner's marks (docs/specs/companion.md, section 20). `operate.rs` reads and writes them. */

export type OperateGroup = "monitoring" | "backup" | "incident";
export const OPERATE_GROUPS: readonly { id: OperateGroup; label: string }[] = [
  { id: "monitoring", label: "Monitoring" }, { id: "backup", label: "Backup" }, { id: "incident", label: "Incident" },
];
/** `item`: the new work item that would do it. `done`: null is not done. `earlier`: the mark that was made for other words than it has now. */
export interface OperateLine { id: string; group: OperateGroup; text: string; item: string; done: { seq: number; at: string; note: string | null } | null; earlier: number | null }
/** `lines` is empty while off. */
export interface OperatePage { on: boolean; lines: OperateLine[]; unsure: boolean }

/** As in `operate.rs`. */
export const MAX_NOTE = 200;
