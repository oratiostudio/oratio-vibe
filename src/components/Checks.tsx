import { CHECK_STATES, type CheckState, type GithubLook } from "../lib/checks";

/** The result of a commit's checks, always with its word. */
export function Checks({ state }: { state: CheckState }) {
  const m = CHECK_STATES[state];
  return <span className="checks" data-tone={m.tone}><span aria-hidden="true">{m.glyph}</span> {m.word}</span>;
}

/** The default branch on GitHub, unnamed: this computer's idea of which one it is can be old. And what was merged into it and waits for its result. Nothing here is private. */
export function BranchChecks({ look }: { look: GithubLook }) {
  const n = look.merged.length;
  return (
    <p className="small pv-github">
      <span>Default branch on GitHub: <Checks state={look.branch} /></span>
      {n > 0 && <span>Merged {look.merged.map((m) => `#${m.number}`).join(", ")}: {look.branch === "failed" ? "the branch is not green" : "waiting for the branch's checks"}</span>}
    </p>
  );
}
