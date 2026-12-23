import { CHECK_STATES, type CheckState, type GithubLook } from "../lib/checks";

/** The result of a commit's checks, always with its word. */
export function Checks({ state }: { state: CheckState }) {
  const m = CHECK_STATES[state];
  return <span className="checks" data-tone={m.tone}><span aria-hidden="true">{m.glyph}</span> {m.word}</span>;
}

/** The default branch on GitHub, and what was merged into it and waits for its result. Numbers only, so nothing here is private. */
export function BranchChecks({ look, branch }: { look: GithubLook; branch: string | null }) {
  const n = look.merged.length;
  return (
    <p className="small pv-github">
      <span>{branch ?? "Default branch"} on GitHub: <Checks state={look.branch} /></span>
      {n > 0 && <span>Merged {look.merged.map((m) => `#${m.number}`).join(", ")}: {look.branch === "failed" ? "the branch is not green" : "waiting for the branch's checks"}</span>}
    </p>
  );
}
