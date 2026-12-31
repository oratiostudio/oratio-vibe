# Spec: chat about a project (CH1)

Status: built for Claude Code. Asked for by the owner on 2026-12-30; they decided the same day what it does and approved its model call,
now in `AGENTS.md`.

- **Where.** A panel on the right of every screen (along the bottom in a narrow window); desktop app only, hidden under Hide private. A checked-out project's page asks about that project, every other screen about all the projects turned on. It was made always present on 2026-12-30, as the owner asked. It keeps one conversation for each project while the app is open (docs/specs/chat-panel.md). Off for each project until turned on, on its page or under "Choose projects" on Home, which also says which are covered.
- **From Home.** One run about every turned-on project in view (at most 20, with 20 open items and 20 on hold each). It proposes nothing. The Home conversation starts again when a project it drew on is turned off or leaves the view. Added on 2026-12-30: the owner asked for the box and chose "turned-on projects".
- **One run per message.** `claude -p` with the arguments in `chat.rs`: no tools, no MCP servers, no settings of the owner or the project, no saved
  session, an empty folder, 180 seconds, no spending limit, the owner's default model. One run at a time.
- **What is sent.** Put together by the app: the project's name, counts, progress, open item titles (without acceptance checks), items on hold with why in fixed words, how many items were left out, the owner's survey answers, each readiness state with its reason and its fix in the app's words, what GitHub last said about protection and alerts (from the app's record; the settings are not asked again), the
  open survey questions, and the conversation. In a project's own chat, where GitHub lookups are on: the number, merge day and title of the last 30 merged pull requests, read with `gh` when the message is sent, and beside each open item the merged ones its row names, so that the roadmap can be checked against them. The model only lists what looks finished; nothing is marked done. Added on 2026-12-31: the owner asked for it. No code (code comments are left out), file contents, paths or cost amounts. "Show what is
  sent" shows the project's part.
- **Proposals.** Work items open "Add items", which shows the file change first and needs "Edit items" on. Survey answers open the
  questions filled in; each is saved only by Save and recorded as suggested by an AI. A proposal that asks for names is left out.
- **Not kept.** The conversation lives in the page and is gone when the project is closed.

Not built: other AI tools. One is added only where it can be run here and shown to run without tools.
