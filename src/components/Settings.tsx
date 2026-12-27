import { Checkbox } from "@primer/react";
import { isDesktop } from "../lib/api";
import { RunnerLimits } from "./RunnerLimits";

interface Props {
  useGh: boolean;
  /** GitHub PRs can be read only once a folder is chosen. */
  canGh: boolean;
  hideAmounts: boolean;
  hidePrivate: boolean;
  onGh: (on: boolean) => void;
  onAmounts: (on: boolean) => void;
  onPrivate: (on: boolean) => void;
}

/** The settings that used to sit in the top bar, with a line on what each one does. */
export function Settings({ useGh, canGh, hideAmounts, hidePrivate, onGh, onAmounts, onPrivate }: Props) {
  return (
    <div className="settings">
      <h1>Settings</h1>
      <section className="panel" aria-labelledby="set-read">
        <div className="ph"><h2 id="set-read">Reading</h2></div>
        <label className="setrow">
          <span className="settext"><span className="setlabel">GitHub PRs</span><span className="setcap">{canGh ? "Read open pull requests and checks from GitHub with the GitHub CLI." : "Choose a folder and scan it first."}</span></span>
          <Checkbox checked={useGh} disabled={!canGh} onChange={(e) => onGh(e.target.checked)} />
        </label>
      </section>
      <section className="panel" aria-labelledby="set-privacy">
        <div className="ph"><h2 id="set-privacy">Privacy</h2></div>
        <label className="setrow">
          <span className="settext"><span className="setlabel">Hide amounts</span><span className="setcap">Hide money amounts on every page, for when you share your screen.</span></span>
          <Checkbox checked={hideAmounts} onChange={(e) => onAmounts(e.target.checked)} />
        </label>
        <label className="setrow">
          <span className="settext"><span className="setlabel">Hide private</span><span className="setcap">Hide the names of private repositories and what is in them.</span></span>
          <Checkbox checked={hidePrivate} onChange={(e) => onPrivate(e.target.checked)} />
        </label>
      </section>
      {isDesktop && <RunnerLimits />}
    </div>
  );
}
