import { agoText } from "../lib/cache";
import { useNow } from "../lib/useNow";
import type { Note } from "../lib/watch";

const from = (at: number | null, now: number) => (at === null ? "" : `, ${agoText(at, Math.max(now, at))}`);

/** What a project's last looks said, for a card: only that something is wrong, never the error, which can quote a path. */
export function watchProblem(n: Note | undefined, now: number): string | null {
  if (!n) return null;
  if (n.error) return `This project could not be read again. What is shown is from before${from(n.readAt, now)}.`;
  if (n.githubError) return `GitHub could not be read for this project${n.githubAt === null ? "" : `. What is shown of it is from before${from(n.githubAt, now)}`}.`;
  return null;
}

/** On a project's page: how old its GitHub part is, and what went wrong. The failure alone is announced. */
export function WatchNote({ note, useGh, masked }: { note?: Note; useGh: boolean; masked: boolean }) {
  const now = useNow();
  const problem = watchProblem(note, now);
  const why = note?.error ?? note?.githubError;
  return (
    <p className="muted small">
      {!problem && useGh && note?.githubAt != null && <>GitHub {agoText(note.githubAt, Math.max(now, note.githubAt))}</>}
      <span role="status">{problem && <>⚠ {problem}{!masked && why && ` (${why})`}</>}</span>
    </p>
  );
}
