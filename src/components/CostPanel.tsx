import { useState } from "react";
import { Button, Checkbox, Flash, FormControl, Label } from "@primer/react";
import { confirmConsent, EXPOSURE_PATHS, forgetCostData, loadConsent, NO_SWITCHES, setProjectCost, type Forgotten, type SwitchId } from "../lib/cost";

const NOTICE = "Cost tracking records and displays budget and spend figures. These are sensitive. This app keeps them on this computer only and sends them nowhere. They can still leave your computer if you commit them to a repository, give them to an AI session, return them through the MCP server, or export a file. Choose below what is allowed.";

function Paths({ allow }: { allow: Record<SwitchId, boolean> | null }) {
  return (
    <ul className="costpaths">
      {EXPOSURE_PATHS.map((x) => (
        <li key={x.id}>
          <b>{x.title}</b>{x.switch && allow && <> · <Label variant={allow[x.switch] ? "attention" : "secondary"}>{allow[x.switch] ? "allowed" : "off"}</Label></>}
          <div className="muted small">{x.detail}</div>
        </li>
      ))}
    </ul>
  );
}

/** The marker every screen that shows an amount carries, with a way to see what leaves the machine and to turn cost off. */
export function CostMarker({ projectPath, onChange }: { projectPath: string; onChange: () => void }) {
  const [open, setOpen] = useState(false);
  const c = loadConsent(localStorage);
  return (
    <span className="costmarker">
      <Label variant="attention">Cost data on</Label>{" "}
      <button className="linkbtn" aria-expanded={open} onClick={() => setOpen(!open)}>{open ? "Hide" : "What leaves this machine?"}</button>
      {open && (
        <div className="box costbox">
          <p className="small">{NOTICE}</p>
          <Paths allow={c?.allow ?? NO_SWITCHES} />
          <Button size="small" onClick={() => { setProjectCost(localStorage, projectPath, false); onChange(); }}>Turn cost data off for this project</Button>
        </div>
      )}
    </span>
  );
}

/** Off by default. Turning it on first shows the notice, with every switch off, and needs an explicit confirm. */
export function CostSetup({ projectPath, onChange }: { projectPath: string; onChange: () => void }) {
  const [step, setStep] = useState<"idle" | "notice">("idle");
  const [allow, setAllow] = useState<Record<SwitchId, boolean>>({ ...NO_SWITCHES });
  const [gone, setGone] = useState<Forgotten | null>(null);
  const [sure, setSure] = useState(false);
  const consent = loadConsent(localStorage);

  const enable = () => {
    if (!consent) { setStep("notice"); return; }
    setProjectCost(localStorage, projectPath, true); onChange();
  };
  const confirm = () => { confirmConsent(localStorage, allow); setProjectCost(localStorage, projectPath, true); setStep("idle"); onChange(); };
  const forget = () => { setGone(forgetCostData(localStorage)); setSure(false); onChange(); };

  return (
    <div className="costsetup">
      <p className="muted small">
        Cost tracking is <b>off</b> for this project. Ledger figures are hidden. <Button size="small" onClick={enable}>Turn on cost tracking…</Button>
      </p>
      {step === "notice" && (
        <div className="box costbox" role="dialog" aria-label="Before you turn on cost tracking">
          <h3 className="h2">Before you turn on cost tracking</h3>
          <p>{NOTICE}</p>
          <Paths allow={null} />
          <fieldset className="costswitches">
            <legend className="small">Allowed paths (all off until you choose)</legend>
            {EXPOSURE_PATHS.filter((x) => x.switch).map((x) => (
              <FormControl key={x.id}>
                <Checkbox checked={allow[x.switch!]} onChange={(e) => setAllow({ ...allow, [x.switch!]: e.target.checked })} />
                <FormControl.Label>{x.title}</FormControl.Label>
              </FormControl>
            ))}
          </fieldset>
          <div className="actions">
            <Button variant="primary" size="small" onClick={confirm}>I understand: turn on for this project</Button>
            <Button size="small" onClick={() => setStep("idle")}>Cancel</Button>
          </div>
        </div>
      )}
      {consent && (
        <p className="muted small">
          {!sure
            ? <button className="linkbtn" onClick={() => setSure(true)}>Delete every cost record this app holds…</button>
            : <>This removes the confirmed notice and cost tracking for all projects. Ledger files in your projects are not touched. <Button size="small" variant="danger" onClick={forget}>Delete</Button> <Button size="small" onClick={() => setSure(false)}>Cancel</Button></>}
        </p>
      )}
      {gone && <Flash variant={gone.keys ? "success" : "default"}>{gone.keys ? `Deleted: ${gone.lines.join("; ")}.` : "Nothing to delete: the app holds no cost records."}</Flash>}
    </div>
  );
}
