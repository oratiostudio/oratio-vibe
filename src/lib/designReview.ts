// The Design review page: key user flows, the screens of each change and the owner's approval (docs/specs/companion.md, section 11).
import { titleOf } from "./format";
import { HIDDEN_TEXT } from "./org";
import type { Project } from "./types";

export type Unread = "link" | "tooLong" | "unreadable";
export interface Flow { name: string; who: string | null; goal: string | null; steps: string[]; /** The file says more than is shown. */ more: boolean; line: number }
export interface Flows { found: boolean; unread: Unread | null; flows: Flow[]; more: boolean }
/** `changed`: the screens are not the ones that were approved. `unknown`: the record could not be read. */
export type ScreensState = "open" | "approved" | "changed" | "unknown";
export interface ScreensChange { item: string; state: ScreensState }
export interface Review { flows: Flows; changes: ScreensChange[]; unread: Unread | null; /** Entries whose name is no item id. */ others: number }
export type Skip = "link" | "tooLarge" | "notPng" | "name" | "tooMany" | "unreadable";
export interface Screens { images: { name: string; src: string }[]; skipped: { name: string; why: Skip }[]; /** What an approval is given for; null when there is nothing to approve. */ digest: string | null; state: ScreensState }

export const STATE_TEXT: Record<ScreensState, string> = {
  open: "Not approved", approved: "✓ Approved", changed: "⚠ Changed since you approved: needs approval again", unknown: "Approval not known: the record could not be read",
};
export const WHY_SKIPPED: Record<Skip, string> = {
  link: "it is a link", tooLarge: "it is too large, by itself or together with the images before it", notPng: "it is not a whole, still PNG image", name: "its name is too long or has characters that cannot be shown", tooMany: "a change has at most 10 images", unreadable: "it could not be opened",
};
const WHY_UNREAD: Record<Unread, string> = { link: "it is a link, or is reached through one", tooLong: "it is too long", unreadable: "it is not a text file that can be opened" };
const WHY_FOLDER: Record<Unread, string> = { link: "it is a link, or is reached through one", tooLong: "it holds too many entries", unreadable: "it could not be opened" };

/** What is wrong with the flows as a whole, or null. */
export function flowsNote({ found, unread, flows }: Flows): string | null {
  if (unread) return `docs/FLOWS.md was not read: ${WHY_UNREAD[unread]}.`;
  if (!found) return "This project has no docs/FLOWS.md yet. Copy the template below into a new file of that name and fill it in.";
  return flows.length ? null : "docs/FLOWS.md names no flow: it has no heading that starts with “## ”.";
}

export function screensNote({ unread, changes }: Review): string | null {
  if (unread) return `docs/screens was not read: ${WHY_FOLDER[unread]}.`;
  return changes.length ? null : "No screens yet. Put PNG images of a change into docs/screens, in a folder named by the item's id, such as docs/screens/CA8/board.png.";
}

/** Whether a new read shows other screens than the ones on the page. They are not put in their place unseen. */
export const isOther = (shown: Screens, now: Screens): boolean => shown.digest !== now.digest;

/** What the owner may approve: every image of the set was drawn. */
export const approvable = ({ digest, images, state }: Screens, drawn: ReadonlySet<string>): string | null =>
  (state === "open" || state === "changed") && images.every((i) => drawn.has(i.name)) ? digest : null;

export const missingOf = (f: Flow): string[] => [f.who === null && "who", f.goal === null && "goal", !f.steps.length && "steps"].filter((m) => m !== false);

/** The words of the item that a folder of screens is named after. */
export function itemTitle(p: Project, id: string, masked: boolean): string {
  const it = p.items.find((i) => i.rowId === id);
  if (!it) return "No item of this project has this id";
  return masked ? HIDDEN_TEXT : titleOf(it);
}

/** An image counts as seen only once it is wholly decoded: a load event alone does not say that it is. */
export const whenDecoded = (image: { decode(): Promise<void> }, drawn: () => void, broken: () => void): Promise<void> => image.decode().then(drawn, broken);
