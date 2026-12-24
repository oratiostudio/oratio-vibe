import { agoText } from "../lib/cache";
import { useNow } from "../lib/useNow";
import type { Note } from "../lib/watch";

const from = (at: number | null, now: number) => (at === null ? "" : `, ${agoText(at, Math.max(now, at))}`);

/** What is wrong, and apart from it how old that makes what is shown: the age changes every minute, the problem does not. */
function problemOf(n: Note | undefined, now: number): { what: string; age: string } | null {
  if (n?.error) return { what: "This project could not be read again.", age: `What is shown is from before${from(n.readAt, now)}.` };
  if (n?.githubError) return { what: "GitHub could not be read for this project.", age: n.githubAt === null ? "" : `What is shown of it is from before${from(n.githubAt, now)}.` };
  if (n?.recordError) return { what: "What landed since could not be saved to the record.", age: "The app tries again." };
  return null;
}

/** What a project's last looks said, for a card: only that something is wrong, never the error, which can quote a path. */
export function watchProblem(n: Note | undefined, now: number): string | null {
  const x = problemOf(n, now);
  return x && [x.what, x.age].filter(Boolean).join(" ");
}

/** On a project's page: how old its GitHub part is, and what went wrong. The failure alone is announced, once: it is without the age. */
export function WatchNote({ note, useGh, masked }: { note?: Note; useGh: boolean; masked: boolean }) {
  const now = useNow();
  const problem = problemOf(note, now);
  const why = note?.error ?? note?.githubError ?? note?.recordError;
  return (
    <p className="muted small">
      {!problem && useGh && note?.githubAt != null && <>GitHub {agoText(note.githubAt, Math.max(now, note.githubAt))}</>}
      <span role="status">{problem && <>⚠ {problem.what}{!masked && why && ` (${why})`}</>}</span>
      {problem && <> {problem.age}</>}
    </p>
  );
}
