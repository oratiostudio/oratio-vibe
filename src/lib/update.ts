/** What `update_look_cmd` answers (`src-tauri/src/update.rs`). */
export interface Incoming { branch: string; from: string; head: string; target: string; count: number; subjects: string[] }

const commits = (n: number) => `${n} ${n === 1 ? "commit" : "commits"}`;

export function incomingText(i: Incoming, masked: boolean): string {
  const where = masked ? "this branch" : `${i.branch}, from ${i.from}`;
  const more = !masked && i.count > i.subjects.length ? ` The newest ${i.subjects.length} are listed.` : "";
  return `${commits(i.count)} will come into ${where}.${more}`;
}

export const updatedText = (n: number): string => (n ? `Pulled: ${commits(n)} came in.` : "This folder is already up to date with its branch on GitHub.");
