import { Select, TextInput } from "@primer/react";
import { useState } from "react";
import type { RunnerCandidate, RunnerCandidates, RunnerControl } from "../lib/types";
import { api } from "../lib/api";
import { listingNote } from "../lib/live";

type Listing = Extract<RunnerCandidates, { type: "candidates" }>;

/** The one item about to be approved, in full, with what the approval binds to. Nothing is sent until confirmed. */
export function ApprovalConfirm({ listing, item, onConfirm, onCancel, busy }: {
  listing: Listing; item: RunnerCandidate; onConfirm: (control: RunnerControl) => void; onCancel: () => void; busy: boolean;
}) {
  const { repository, file, branch, prompt } = listing;
  return (
    <div role="group" aria-label="Confirm the approval">
      <p className="small"><b>Approve this item for the runner?</b></p>
      <blockquote style={{ whiteSpace: "pre-line" }}>{item.text}</blockquote>
      <p className="muted small">
        {repository} · {file} line {item.line} on {branch}{item.section && ` · ${item.section}`} · dev-lead prompt {prompt.slice(0, 12)}
      </p>
      <p className="muted small">
        The approval covers the text above and that prompt as they are now; if either changes, the job waits for you. It queues one job, which starts only while <code>project-runner run</code> runs.
      </p>
      <p className="controls">
        <button type="button" className="act" disabled={busy || !item.digest} onClick={() => item.digest && onConfirm({ type: "approve", repository, file, itemId: item.itemId, digest: item.digest })}>
          ✓ Approve and queue
        </button>
        <button type="button" className="act" disabled={busy} onClick={onCancel}>Cancel</button>
      </p>
    </div>
  );
}

/** The unfinished rows of one tracker file. Choosing one only opens the confirmation. */
export function ApprovalList({ listing, onChoose, busy }: { listing: Listing; onChoose: (item: RunnerCandidate) => void; busy: boolean }) {
  return (
    <>
      {!listing.items.length && <p className="muted small">No unfinished items in {listing.file}.</p>}
      <ul className="links small" aria-label="Unfinished items">
        {listing.items.map((item) => (
          <li key={item.itemId}>
            <span className="muted">line {item.line}</span> <span style={{ whiteSpace: "pre-line" }}>{item.text}</span>{" "}
            {item.digest ? (
              <button type="button" className="act" disabled={busy} aria-label={`Approve the item on line ${item.line}`} onClick={() => onChoose(item)}>Approve…</button>
            ) : (
              <span className="muted">⚠ Cannot be approved: the row is longer than 240 characters, its check is longer than 300, ends in a colon or cannot be read, or they hold hidden characters.</span>
            )}
          </li>
        ))}
      </ul>
      {listing.truncated && <p className="muted small">Later items are not shown.</p>}
    </>
  );
}

/**
 * What was read, only while its repository is the one selected. The runner's list can change under the panel,
 * and another repository's items must not show under this one's "Hide private" answer.
 */
export const listingFor = (listing: Listing | null, repository: string): Listing | null =>
  listing?.repository === repository ? listing : null;

/** Approving an item: choose a listed repository, read its tracker on the default branch, confirm one row. */
export function ApproveItem({ repositories, masked, send, busy }: {
  repositories: string[]; masked: (repository: string) => boolean; send: (control: RunnerControl) => void; busy: boolean;
}) {
  const [picked, setPicked] = useState("");
  const [file, setFile] = useState("ROADMAP.md");
  const [listing, setListing] = useState<Listing | null>(null);
  const [chosen, setChosen] = useState<RunnerCandidate | null>(null);
  const [reading, setReading] = useState(false);
  const [note, setNote] = useState<string | null>(null);
  const repository = repositories.includes(picked) ? picked : (repositories[0] ?? "");
  // Another repository or file: what was read no longer belongs to what is named.
  const forget = () => { setListing(null); setChosen(null); setNote(null); };

  const read = () => {
    forget();
    setReading(true);
    api.runnerCandidates(repository, file.trim())
      .then((r) => { if (r.type === "candidates") setListing(r); else setNote(listingNote(r)); }, (e) => setNote(e instanceof Error ? e.message : String(e)))
      .finally(() => setReading(false));
  };
  // Read again afterwards, so nothing stale stays on screen to be approved.
  const confirm = (control: RunnerControl) => { forget(); send(control); };

  if (!repository) return <p className="muted small">The runner's list has no repository, so there is nothing to approve.</p>;
  const hidden = masked(repository);
  const current = listingFor(listing, repository);
  return (
    <section className="lane" aria-label="Approve an item">
      <p className="controls small">
        <label>Repository{" "}
          <Select value={repository} disabled={reading} onChange={(e) => { setPicked(e.target.value); forget(); }}>
            {repositories.map((r) => <Select.Option key={r} value={r}>{r}</Select.Option>)}
          </Select>
        </label>
        <label>Task list file{" "}
          <TextInput value={file} disabled={reading} onChange={(e) => { setFile(e.target.value); forget(); }} />
        </label>
        <button type="button" className="act" disabled={hidden || reading || busy || !file.trim()} onClick={read}>Read items</button>
      </p>
      {hidden && <p className="muted small">🔒 Turn off “Hide private” to read and approve this repository's items.</p>}
      {reading && <p className="muted small">Reading the default branch…</p>}
      {note && <p className="small" role="alert">⚠ {note}</p>}
      {!hidden && current && (chosen
        ? <ApprovalConfirm listing={current} item={chosen} onConfirm={confirm} onCancel={() => setChosen(null)} busy={busy} />
        : <ApprovalList listing={current} onChoose={setChosen} busy={busy} />)}
    </section>
  );
}
