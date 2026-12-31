# Spec: a chat beside every tab, which proposes changes (CH3)

Status: **step 1 built (the panel), steps 2 to 5 not built**. Asked for by the owner on 2026-12-30. It builds on the chat of `docs/specs/chat.md` (CH1, CH2).

## 1. Goal

One chat that stays while the owner moves between tabs, knows what they are looking at, and helps them change it: items, goals, the
brief, discovery, and starting a hand-off. Every change is shown first and made by the owner's click.

## 2. Not part of this

- The chat does not edit files, run commands or use tools. It writes text; the app turns some of it into previews.
- It does not commit, push, open pull requests or approve a queue.
- A hand-off is never continued inside the chat: it is a new session of the coding agent.
- Conversations are not saved to disk.

## 3. The panel

- Docked on the right of every screen and always there, as the owner decided later on 2026-12-30. It replaced the boxes at the top of the
  project page and of Home, and the button that opened it.
- Its conversation stays while the owner changes tabs or projects, one conversation for each project and one for Home, until the app closes.
  Turning a project's chat off drops its conversation and Home's.
- A line above the box says what is included: the project, the tab, and the item that is open. The owner can take the tab and item out.
- Under Hide private it is not shown. It is desktop only.

## 4. What it is told

As today (names, progress, item titles, holds, survey answers, readiness with its fixes, open questions, the conversation), plus:

- the name of the tab and the title of the open item;
- **only for a project with "Let it read the documents" on** (a second switch, off at first): the text of the documents a proposal would
  change, at most 20,000 characters each, read by the app and put inside the data block. Which documents: the goals file, the design
  document that says what the product will not do, and `DISCOVERY.md`. No code, no other file, and nothing reached through a link.

This switch changes two promises made today: "no file contents" for the chat, and `discovery.rs`, which says nothing on the Discovery page
goes into a prompt. With the switch off, both hold.

## 5. Proposals

One run returns text and, at its end, proposal lines. The app checks each like anything an AI suggests. A proposal it cannot use is not
offered.

| Proposal | Opens | Writes through | New |
|---|---|---|---|
| Add items | "Add items" | `project_files::edit` | No (built) |
| Answer the survey | The questions | The survey record | No (built) |
| Change an item or its "Done when" check | The item's preview | `project_files::edit` | Only the proposal |
| Change a goal's check, or what the product will not do | That preview | `project_files::edit` | Only the proposal |
| Change a section of `DISCOVERY.md` | A preview of that section | A new write in `project_files.rs` | Rule, write and proposal |
| Hand off | A new session, prompt shown first | `openInClaude` | Only the proposal |

- The first four need "Edit items" on, as now.
- A preview shows the old and new text. A file that changed since it was read is refused.
- A hand-off fills the same preview "Plan next" shows. Where it would skip what Hand to agent checks (holds, the gate of UX4), it says so.

## 6. Rules and safety

- `AGENTS.md` needs the owner's approval for: the second switch and what it sends, and the `DISCOVERY.md` write.
- Item titles and documents can be written by others and reach the model. Its answer is untrusted: shown as plain text, proposals
  checked, nothing done without a click. This is why it gets no tools.
- One run at a time, as now. No spending limit, as the owner decided for CH1.

## 7. Steps

Each is its own pull request.

| Step | What | Done when |
|---|---|---|
| 1 | The docked panel with today's chat | A conversation is still there after changing tab and project, with a test |
| 2 | It is told the tab and item; proposals to change items, goals and "will not do" | Each proposal opens its preview, and a test shows nothing is written without the click |
| 3 | The hand-off proposal | It starts a session only from the shown prompt, with a test |
| 4 | The documents switch | With it off no file text is sent, with a test |
| 5 | The `DISCOVERY.md` change | The write follows the rules of the other writes, each refusal tested |

The "Next step" line (UX3) and the regrouping (UX2) are apart from this and already on the roadmap.

## 8. What the owner decided, 2026-12-30

- The chat may read the three documents, only for a project the owner turns that on for (step 4).
- The panel replaces the box at the top of the project page. Home keeps its box.

Still open: whether the order of section 7 is right. The `DISCOVERY.md` write of step 5 needs its own approval when it is built.
