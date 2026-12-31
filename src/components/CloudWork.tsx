import { useEffect, useState } from "react";
import { Button, Flash, Label } from "@primer/react";
import { api, isDesktop } from "../lib/api";
import { itemView } from "../lib/board";
import { pullChecks, type GithubLook } from "../lib/checks";
import { draftPulls, fetchedText, isAway, tiedItems } from "../lib/cloud";
import { ago } from "../lib/format";
import { given, type Graph } from "../lib/graph";
import { HIDDEN_TEXT } from "../lib/org";
import type { Item, Project, Sel } from "../lib/types";
import { Checks } from "./Checks";

type Common = { p: Project; look?: GithubLook | null; sel: Sel | null; onSel: (s: Sel) => void; masked: boolean };

/** Open draft pull requests, with the items they are for: how work by a cloud agent shows before it is done. */
export function DraftPulls(props: Common) {
  const { p, look } = props;
  const [drawn, setDrawn] = useState<{ p: Project; graph: Graph } | null>(null);
  const [failed, setFailed] = useState(false);
  const any = draftPulls(p).length > 0;
  useEffect(() => {
    if (!any) return;
    let current = true;
    api.graphs([given(p, look, null)]).then(
      ([graph]) => { if (current) { setDrawn({ p, graph }); setFailed(false); } },
      () => { if (current) setFailed(true); },
    );
    return () => { current = false; };
  }, [p, look, any]);
  // the ids in a graph are those of its own scan
  return <DraftList {...props} tied={drawn?.p === p ? tiedItems(p, drawn.graph) : null} failed={failed} />;
}

export function DraftList({ p, look, sel, onSel, masked, tied, failed }: Common & { /** Null until it is worked out. */ tied: Map<number, Item[]> | null; failed: boolean }) {
  const drafts = draftPulls(p);
  if (!drafts.length) return null;
  return (
    <section aria-label="Draft pull requests">
      <h2 className="h2">⑂ Under way in draft pull requests</h2>
      <p className="muted small">A cloud agent works outside this computer, so its work shows here once it opens a draft pull request. “Not here” means that this folder has no branch of that name: a cloud agent, another computer or the lead runner has it.</p>
      {failed && <p className="small" role="alert">⚠ Which items they are for could not be worked out.</p>}
      <div className="list">
        {drafts.map((x) => {
          const items = tied?.get(x.number) ?? [];
          return (
            <div key={x.number}>
              <button className={`row${sel?.t === "pr" && sel.n === x.number ? " on" : ""}`} onClick={() => onSel({ t: "pr", n: x.number })}>
                <b>#{x.number}</b> <span className="grow">{masked ? HIDDEN_TEXT : x.title}</span><Label>draft</Label>{isAway(p, x) && <Label>not here</Label>}<Checks state={pullChecks(look, x.number)} />
                {!masked && <span className="muted">{x.author}</span>}{x.updatedAt && <span className="muted">{ago(Date.parse(x.updatedAt) / 1000)}</span>}
              </button>
              {items.map((i) => <div key={i.id} className="linkrow small">For <button type="button" className="linkbtn" onClick={() => onSel({ t: "item", id: i.id })}>{itemView(i, masked).full}</button></div>)}
              {tied && !items.length && <p className="muted small">Tied to no item.</p>}
            </div>
          );
        })}
      </div>
    </section>
  );
}

/** The one place that fetches, and only when it is clicked. */
export function FetchButton({ p, onDone }: { p: Project; onDone: () => void }) {
  const [busy, setBusy] = useState(false);
  const [msg, setMsg] = useState<{ ok: boolean; text: string } | null>(null);
  if (!isDesktop || !p.git || p.remoteOnly) return null;
  const click = () => {
    setBusy(true);
    setMsg(null);
    api.fetchProject(p.path)
      .then((f) => { setMsg({ ok: true, text: fetchedText(f) }); onDone(); }, (e) => setMsg({ ok: false, text: String((e as Error)?.message ?? e) }))
      .finally(() => setBusy(false));
  };
  return (
    <div>
      <Button onClick={click} disabled={busy}>{busy ? "Fetching…" : "Fetch from GitHub"}</Button>
      <p className="muted small">Git fetch: only looks. Downloads what is new on GitHub, so that the comparison with the default branch is up to date. It changes none of your branches, tags or files. The app fetches only when you click this or Refresh on the project's page.</p>
      <div role="status">{msg && <Flash variant={msg.ok ? "success" : "danger"} className="actionflash">{msg.text}</Flash>}</div>
    </div>
  );
}
