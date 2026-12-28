import { useEffect, useState } from "react";
import { Checkbox, FormControl } from "@primer/react";
import { api } from "../lib/api";
import { isShared, SHARE_CHANGED, SHARE_LABEL, shareCaption, useShareChanges, type Visibility } from "../lib/sharePrivate";

/** Per-repository switch for item text in MCP, command-line and export output, and for the project brief and the guidance notes wherever an agent gets them. Sits beside the cost switch. */
export function SharePrivateSwitch({ projectPath, visibility }: { projectPath: string; visibility: Visibility }) {
  const [on, setOn] = useState(false);
  const [err, setErr] = useState<string | null>(null);
  // the switch is on more than one view
  const changes = useShareChanges();
  useEffect(() => { api.sharePrivate().then((l) => setOn(isShared(l, projectPath)), () => setOn(false)); }, [projectPath, changes]);
  const set = async (v: boolean) => {
    try { await api.setSharePrivate(projectPath, v); setOn(v); setErr(null); window.dispatchEvent(new Event(SHARE_CHANGED)); } catch (e) { setErr(String((e as Error)?.message ?? e)); }
  };
  return (
    <div className="box sharebox">
      <FormControl>
        <Checkbox checked={on} onChange={(e) => set(e.target.checked)} />
        <FormControl.Label>{SHARE_LABEL}</FormControl.Label>
        <FormControl.Caption>{shareCaption(visibility, on)}</FormControl.Caption>
      </FormControl>
      {err && <p className="muted small">{err}</p>}
    </div>
  );
}
