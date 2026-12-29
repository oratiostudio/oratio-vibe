import { useCallback, useEffect, useRef, useState } from "react";
import { Button, Label } from "@primer/react";
import { api, isDesktop } from "../lib/api";
import { ago } from "../lib/format";
import { HIDDEN_TEXT } from "../lib/org";
import { FILE_OF, headingOf, PROPOSALS_CHANGED, proposalRow, type Proposal } from "../lib/proposals";
import type { Project } from "../lib/types";
import { useCopy } from "./ui";

/** What AI tools proposed for this project. Shown only while something waits or could not be read. */
export function Proposals({ p, masked }: { p: Project; masked: boolean }) {
  const [list, setList] = useState<Proposal[]>([]);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const head = useRef<HTMLHeadingElement>(null);
  const live = useRef(true);
  const say = (e: unknown) => { if (live.current) setError(String((e as Error)?.message ?? e)); };
  const read = useCallback(() => api.proposals(p.path).then((l) => { if (live.current) { setList(l); setError(null); } }, say), [p.path]);
  useEffect(() => {
    live.current = true;
    if (p.remoteOnly || !isDesktop) return;
    const again = () => { void read(); };
    again();
    window.addEventListener("focus", again);
    return () => { live.current = false; window.removeEventListener("focus", again); };
  }, [p, read]);
  const discard = (id: string) => {
    setBusy(true);
    api.discardProposal(id).then(() => { head.current?.focus(); window.dispatchEvent(new Event(PROPOSALS_CHANGED)); return read(); }).catch(say).finally(() => { if (live.current) setBusy(false); });
  };
  if (!list.length && error === null) return null;
  return (
    <section className="panel notes" aria-label="Proposed by an AI tool">
      <div className="ph"><h2 ref={head} tabIndex={-1}>Proposed by an AI tool</h2></div>
      <p className="pnote">These count as nothing yet. To confirm one, copy its row and paste it into the project&apos;s own file, then discard it here. The app writes nothing into the project.</p>
      {error !== null && <p className="pnote" role="alert">The proposals could not be read or changed{!masked && `: ${error}`}</p>}
      <ProposalList list={list} masked={masked} busy={busy} onDiscard={discard} />
    </section>
  );
}

/** Texts are plain text: an AI wrote them. */
export function ProposalList({ list, named = false, masked, busy, onDiscard }: { list: Proposal[]; /** Say of which project each is. */ named?: boolean; masked: boolean; busy: boolean; onDiscard: (id: string) => void }) {
  const c = useCopy();
  const [refused, setRefused] = useState<string | null>(null);
  const copy = (x: Proposal) => c.copy(x.id, proposalRow(x)).then(() => setRefused(null), () => setRefused(x.id));
  return (
    <>
      <ul className="hrows declog">
        {list.map((x) => (
          <li key={x.id}>
            <p><Label variant="attention">Proposed {x.kind}</Label> {named && !masked && `${x.name}: `}<b>{masked ? HIDDEN_TEXT : x.text}</b></p>
            {x.answer !== null && <p>{x.kind === "risk" ? "Mitigation" : "Proposed answer"}: {masked ? HIDDEN_TEXT : x.answer}</p>}
            <p className="muted small">Proposed {ago(x.created)}</p>
            {!masked && (
              <>
                <details><summary>Show the row and its table heading</summary><p className="muted small">For {FILE_OF[x.kind]}, or your own file for it. {x.kind === "decision" ? "The row says that you decided it today." : "The row says that the risk is open."} The ID is yours to give. A table with other columns needs the row changed to fit.</p><pre className="starterbox" tabIndex={0}>{`${headingOf(x.kind)}\n${proposalRow(x)}`}</pre></details>
                {refused === x.id && <p className="muted small" role="alert">Copying was refused. Open &quot;Show the row&quot; and copy it by hand.</p>}
                <p className="noteacts">
                  <Button aria-label={`Copy row: ${x.text}`} onClick={() => copy(x)}>{c.done === x.id ? "Copied ✓" : "Copy row"}</Button>
                  <Button disabled={busy} aria-label={`Discard: ${x.text}`} onClick={() => onDiscard(x.id)}>Discard</Button>
                </p>
              </>
            )}
          </li>
        ))}
      </ul>
      {masked && list.length > 0 && <p className="pnote">Turn off &quot;Hide private&quot; to read, copy or discard them.</p>}
    </>
  );
}
