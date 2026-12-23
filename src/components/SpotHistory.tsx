import { HIDDEN_TEXT } from "../lib/org";
import { localDay } from "../lib/record";
import { flagText, SPOT_WORD, unknownText } from "../lib/spot";
import type { SpotVerdict } from "../lib/types";

/** What was said about a change, newest first. An earlier verdict stays readable; the newest one stands. */
export function SpotHistory({ sha, verdicts, masked }: { sha: string; verdicts: SpotVerdict[]; masked: boolean }) {
  return (
    <ul>
      {[...verdicts].reverse().map((v, i) => (
        <li key={`${v.at} ${verdicts.length - i}`}>
          {SPOT_WORD[v.verdict]}, {localDay(new Date(v.at))}{verdicts.slice(verdicts.length - i).some((x) => x.sha === v.sha) && " (replaced by a later one)"}
          {v.sha !== sha && <>, on commit <code>{v.sha.slice(0, 7)}</code>, now part of this change</>}
          {v.flags.length > 0 && <>. Flagged then: {v.flags.map((f) => flagText(f).toLowerCase()).join(", ")}</>}
          {v.unknown.length > 0 && <>. {v.unknown.map(unknownText).join(". ")}</>}
          {v.note && <p className="sc-note">{masked ? HIDDEN_TEXT : v.note}</p>}
        </li>
      ))}
    </ul>
  );
}
