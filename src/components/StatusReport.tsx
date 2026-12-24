import { useRef, useState } from "react";
import { api } from "../lib/api";
import { auditRange, daysOf, rangeText, type RangeChoice } from "../lib/record";
import type { Project, StatusMoney, StatusReported } from "../lib/types";
import { RangeFields } from "./LandedRecord";

const n = (count: number, one: string) => `${count} ${one}${count === 1 ? "" : "s"}`;

/** What was saved, in words. */
export const reportedText = (r: StatusReported): string =>
  `${n(r.projects, "project")} in the report.${r.withheld ? ` Texts were left out for ${r.withheld === r.projects ? (r.projects === 1 ? "it" : "all of them") : n(r.withheld, "project")}.` : ""}`;

/** "Export status report" for one project or a group. `money` is given only where amounts may be shown. */
export function StatusReport({ projects, group = null, missing = 0, money = null, useGh, masked }: {
  projects: Project[]; group?: string | null; missing?: number; money?: StatusMoney | null; useGh: boolean; masked: boolean;
}) {
  const [open, setOpen] = useState(false);
  const [choice, setChoice] = useState<RangeChoice>("month");
  const [withMoney, setWithMoney] = useState(false);
  const [done, setDone] = useState<(StatusReported & { range: string; amounts: boolean }) | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const days = daysOf(choice);
  const backwards = !!days.from && !!days.to && days.from > days.to;
  /** Goes up with every change of the choice, so an answer to an older one is not shown under the new one. */
  const asking = useRef(0);
  const clear = () => { asking.current++; setBusy(false); setDone(null); setError(null); };
  const go = () => {
    if (busy || backwards || !projects.length) return;
    clear(); setBusy(true);
    const mine = asking.current, asked = daysOf(choice), amounts = withMoney && !!money;
    api.exportStatus(projects, { group, range: auditRange(asked.from || null, asked.to || null), missing, money: amounts ? money : null }, useGh).then(
      (r) => { if (mine === asking.current) { setDone({ ...r, range: rangeText(asked), amounts }); setBusy(false); } },
      (e) => { if (mine === asking.current) { setError(String(e?.message ?? e)); setBusy(false); } },
    );
  };
  return (
    <div className="ld-export small">
      <button type="button" className="linkbtn" aria-expanded={open} onClick={() => setOpen(!open)}>{open ? "Close status report" : "Export status report…"}</button>
      {open && (
        <div className="box costbox">
          <p>Progress, what landed, spot checks, work in progress, stuck work, decisions and risks, as Markdown. Each section says its period and what was not read. <b>The file is not encrypted.</b> It has the names of the projects. Other texts of a private, internal or unknown-visibility repository are left out unless "Share this repository's item text" is on for it (Plan, then Hand to agent).</p>
          <RangeFields days={days} onPick={(c) => { setChoice(c); clear(); }} />
          {money && <label><input type="checkbox" checked={withMoney} onChange={(e) => { setWithMoney(e.target.checked); clear(); }} /> Include spend and budget</label>}
          {backwards && <p role="alert">⚠ The first day is after the last.</p>}
          {!projects.length && <p className="muted">No project of this group was found, so there is nothing to report.</p>}
          <div className="ld-range"><button type="button" className="act" aria-disabled={busy || backwards || !projects.length} onClick={go}>Export Markdown</button></div>
          <div role="status">
            {done && <>
              <p>{masked ? "Saved in the exports folder of the app's data folder. The path is hidden." : <>Saved: <code>{done.path}</code></>}</p>
              <p>Range: {done.range}. {reportedText(done)}{group !== null && (done.amounts ? " Spend and budget are in it." : " Spend and budget are not in it.")}</p>
              <p className="muted">Deleting the cost records also deletes this file.</p>
            </>}
          </div>
          {error && <p role="alert">⚠ {masked ? "The report could not be written." : error}</p>}
        </div>
      )}
    </div>
  );
}
