# Spec: a hosted MCP server

Status: design only. This is CP6 of [the Claude projects spec](claude-projects.md). Nothing here is built. CP7 to CP9 need the owner's
decision first (section 12).

## 1. The problem, and whether a server is the answer

A cloud thread of a Claude project cannot use the local MCP server `project-explorer`, because that server scans folders on the owner's
computer. MCP tools reach a cloud thread only through the connectors on the owner's Claude account, and
[a connector](https://support.claude.com/en/articles/11175166) is a server on the public internet that Claude's own servers call.

There are cheaper ways to get part of the same answer:

| Way | A cloud thread gets | It costs |
|---|---|---|
| `/vibe-next` reads `ROADMAP.md` (works today) | One repository, and an order that can differ from the app's | Nothing |
| The thread builds and runs `project-cli queue .` | The app's own order for one repository. Item text may be withheld in the cloud, but the file and line are there | A Rust build in each environment, and only for repositories that can be built or given the program there |
| A thread on the owner's computer (works today) | Everything the app knows | The computer has to be awake |
| A hosted server | The next item of every repository it may read, and which rows wait for another repository, from any Claude surface | A service to run, secure and pay for |

**Recommendation:** decide on CP7 after the owner has worked with [the setup guide](../claude-project-guide.md) for a while. If the threads
work in one repository, the first two rows are enough. The server earns its cost when threads need an order across several repositories.

## 2. Goal and non-goals

The goal is one question answered well from a cloud thread: what is next, and what does it wait for?

- No tool writes, approves, starts or stops anything. Drafts of new projects are not offered.
- No cost, token or minute figures, not even as an option.
- No code and no file contents beyond the rows of tracker files.
- Not a copy of the app: no sessions, worktrees, runner jobs, readiness answers or anything else that exists only on the owner's computer.
- The desktop app does not talk to the server, so it still makes no network requests of its own.

## 3. Where the data comes from

| Source | For | Against |
|---|---|---|
| **GitHub, read by the server (recommended)** | Always the default branch as it is now. Nothing leaves the owner's computer | Sees nothing that is not pushed. Needs a GitHub App |
| A snapshot the app uploads | Has local facts too | The app would make network requests and send private text to a server, and the answer is as old as the last upload |

For each repository it may read, the server asks GitHub for these things and nothing else: who can see it, its default branch and the commit
it is at, its manifest (`.agentic/project.toml`), its tracker files, the numbers of its open pull requests and whether each comes from a
fork, and the names of its branches with whether each is merged. The last two tell whether someone is already on a row. It reads files from
the default branch only, and takes tracker files from the same fixed list as `crates/project-core/src/remote.rs`, plus the `.md` files the
manifest names after the same path checks and size limits.

It signs in to GitHub as the GitHub App itself, with a token for one installation that lasts an hour. In CP8 it also uses the signed-in
person's own GitHub token, to ask what that person may see.

It runs the same parser and the same queue rules as the app (`parse.rs`, `queue.rs`, and the rule in `scan.rs` that a row with an open pull
request is in progress), and reads the tracker files in the app's order: found by name first, then those the manifest names. So the same
rows and the same claims give the same order. An unmerged branch on GitHub claims a row as a local one does in the app. A merged branch
claims nothing. A row that waits for another repository is held as in the desktop app, while the local MCP server does not hold it yet. Each
answer carries `scannedAt` and the commit it was read from. It can still differ from the app's answer, and that is expected:

- The owner's folder has changes or branches that are not on GitHub, or is behind.
- GitHub has a branch of someone else that the folder does not have. The server holds its row, and the app shows it as ready.
- The runner has a job on a row and has not pushed its branch yet.
- The app finds tracker files by name in the whole folder. The server knows only the fixed list and what the manifest names,
  and reads smaller files and fewer of them. It names a file that it left out.

Parsed rows are kept in memory for at most 60 seconds. Who may see them is not kept: it is checked on every call (section 6). Nothing read
from a repository is written to disk.

## 4. Tools

| Tool | Answers |
|---|---|
| `list_projects` | The repositories this person can ask about, with counts |
| `next_item` | The first ready row, with file, line, hash and why it is ready |
| `get_queue` | What is ready, in order, and what is on hold and why |
| `get_item` | One row by its id or hash |
| `whats_needed_from_owner` | Rows that wait for a person |

They have the names and the main arguments of the local server's tools, and a row has the same fields, so `/vibe-next` can use either. Three
things differ:

- What exists only on the owner's computer is left out: in `list_projects` the folder, the branch it is on, its changed files and the signs
  of AI use, and in `get_queue` how far the folder is behind.
- `get_queue` takes `limit` and `cursor` like the other lists. The local one returns everything at once.
- What a private repository gives is less (section 6).

Each tool has a `title` and `readOnlyHint: true`, returns 20 rows unless asked for more and never more than 200, and says how many there are in
all.

Everything else on the local server stays local: it needs the owner's computer (`get_jobs`, `get_cleanup_candidates`, `get_project_needs`), it
writes (`draft_project`, `suggest_answer`, `suggest_items`, `propose_decision_or_risk`), or nobody has needed it from the cloud yet (`search_items`, `get_dependencies` and
the rest; what a row waits for is already in `get_queue`). Another read-only tool can be added later with its own two privacy tests.

Pull request titles are never returned. Anyone on the internet can open one on a public repository, and a title is a good place for an
instruction to an agent.

A person who has both servers sees two tools with one name under two server names. `/vibe-next` takes the local one when it is there, because it
knows more. CP9 teaches it the hosted one's name.

## 5. Sign-in

CP7 has no sign-in. It serves only a list of public repositories fixed in the server's settings, starting with this one, so it tells nobody
anything that GitHub does not show to everyone. A repository outside the list gets "unknown", whatever it is.

CP8 adds sign-in, as [the MCP rules for authorization](https://modelcontextprotocol.io/specification/latest/basic/authorization) and
[Claude's rules for connectors](https://claude.com/docs/connectors/building/authentication) ask:

1. The owner adds the connector in Claude and is sent to the server's own sign-in page.
2. That page sends them to GitHub, where they approve a GitHub App and choose which repositories it may read.
3. The server gives Claude a token of its own. **GitHub's token never goes to Claude**, and the server accepts no token but its own.

| Question | Answer |
|---|---|
| Who may ask? | Only GitHub accounts on a list in the server's settings: at first the owner alone |
| What may the GitHub App read? | Metadata, contents and pull requests, read-only, and only on the repositories chosen |
| How does Claude identify itself? | With its published client document (CIMD). Clients cannot register themselves, and only Claude's own return addresses are accepted |
| How long does access last? | Claude's token: one hour. It is renewed while in use, with a new renewal token each time. After 30 days without use, or 90 days in all, the owner signs in again |
| How is it taken away? | On the server's page ("Sign out everywhere"), by revoking or uninstalling the GitHub App, or by taking the account off the list. Each works on the next call: every call of a signed-in person asks GitHub first whether the approval still stands, also about a public repository |
| What does a token look like inside? | A random value with no meaning. The server stores only its hash, so ending it takes effect at once |

Accounts and repositories are known by GitHub's number everywhere: on the list, in the sharing settings and in memory. A name can be given up and
taken by someone else, and must not take the access along.

The step to GitHub and back carries a value that works once and is tied to the browser that saw the consent page, so nobody can finish a
sign-in that another person started. The server's own page has a short session in a cookie that other sites cannot use, and every change on it
needs a one-time value from the page.

PKCE with S256 is required. Claude's client document is compared with its one known address before anything else happens, and no other address
is ever fetched for it. A token is bound to this server's address, and one meant for another server is refused. Using a renewal token
twice ends the whole sign-in, because one of the two uses was not the owner's.

A fixed key typed into the connector would be less work, but it does not expire, and whoever copies it has the same access. It is not
offered.

## 6. Private repositories

The rules are those of `crates/project-core/src/share.rs`, and stricter in three places: the server never relies on the manifest alone to call a
repository public, it leaves out branch names, and it leaves out the names of repositories that a row blocks or waits for (rule 5).

1. **Public** means that GitHub says so on this call and the manifest does not say otherwise. Unknown, internal, unreadable or no answer in time
   all count as private.
2. A **private** repository is seen only by a signed-in person whose own GitHub access includes it, checked with GitHub on this call.
   To anyone else it does not exist: the answer is the same "unknown" as for a name that was never used.
3. Even then its item text, headings, hold reasons and branch names are left out, unless that person has turned on sharing for that repository.
   A branch is often named after its item, so "claimed by branch …" becomes "claimed by a branch". Counts, row ids, hashes, priority,
   `file:line`, states and pull request numbers stay, as on the local server.
4. Sharing is off until it is turned on, for each person and each repository, on the server's own page and never through a tool. A setting that
   is missing or cannot be read means off. The switch in the desktop app is separate, and the page says so.
5. An answer about a public repository never names a private one, not even as something a row waits for or blocks, unless rule 2 lets
   that person see it and rule 3 has its text open. The local server names such a repository in `whats_needed_from_owner` and withholds only the
   row's text.
6. If GitHub cannot be asked, there is no answer about a private repository. An old one is never used instead.

Sharing sends the text to Claude, as it does on the local server. The page says that before the switch is turned on.

## 7. Threats

| Threat | What stops it | What is left |
|---|---|---|
| A stolen token | One hour of life, bound to this server, read-only, ended at once by the owner. Never in an address or a log | Whoever has it can read what the owner can, until it ends |
| One owner sees another's data | Every call starts from the signed-in account and asks GitHub what it may see. Rows kept in memory are stored under repository and commit and are handed out only after that check. A test with two accounts | A mistake in that one check, so it lives in one function that every tool goes through |
| Another program poses as Claude at sign-in | Only Claude's client document and return addresses. A consent page that names what is asked for, for each client, before GitHub is shown | Someone who tricks the owner into approving on the real page |
| An instruction inside a row | Text is returned as data in its own field, on one plain line, with a note that says so. No tool can act on it. Only the default branch is read, so a row had to be merged first | The thread that reads it has other tools. `/vibe-next` and the project's instructions tell it to report such text, which is a request and not a barrier |
| A branch name or pull request title as an instruction | Titles are never returned. Of a pull request from a fork only the number is returned | A branch name in the repository itself, chosen by someone with write access |
| Another site changes a setting, or finishes a sign-in, through the owner's browser | The one-time values and the cookie of section 5 | A flaw in the page itself, so it has no script from elsewhere |
| A name on GitHub is given up and taken by someone else | Accounts and repositories are known by number, not by name | None known |
| The server is made to call another address | It calls GitHub, and reads Claude's one client document. A repository name must be a plain `owner/name`, and redirects are not followed to another host | None known |
| The server itself is broken into | GitHub's tokens encrypted at rest with a key kept apart from the database. The app's rights are read-only and cover only chosen repositories | Whoever controls the server can read those repositories, and all their contents, until the owner removes the GitHub App. This is the largest risk of CP8 |
| Too many calls | A limit for each account, and in CP7 for each address and in all. At most 20 repositories for one answer, and 10 seconds | A slow or refused answer |

**What logs keep:** the time, the tool's name, whether it worked, how long it took, and a random id for the account, for 30 days. Never item
text, repository names, arguments, tokens or network addresses. Error messages follow the same rule. The limit for each address in CP7 is
counted in memory only.

## 8. Hosting

**Recommendation: in oratio-cloud**, as the Claude projects spec proposes. This repository is a desktop app and a command-line tool with no
server, no accounts and no secrets, and its promise is that it makes no network requests of its own. A server here would put all of that beside
it. What oratio-cloud offers today was not checked for this spec.

- The rules stay here. `project-core` keeps the parser, the queue and the sharing rules, and the server uses them pinned to a commit. That
  needs a function that takes files already read, instead of asking `gh`. It writes nothing and makes no request, so it is a change to
  `project-core` within its rules.
- The server has its own process, address, database and secrets, apart from other services beside it.
- It answers over HTTPS on port 443 with Streamable HTTP, and keeps no session between calls.
- To stop it: switch it off. The app, the command line, the local server and `/vibe-next` do not depend on it.

## 9. What only the owner can do

- Register the GitHub App (before CP7), install it, and keep its key and client secret in the host's secret store.
- The address with its certificate, the hosting account and its bill.
- A short privacy page: what is read, what is kept, for how long, and how to end it.
- Add the connector to their own Claude account, and sign in.

## 10. Tests

- Every tool has a test on a public and on a private repository. The private one has marked words in its item text, headings, hold reasons,
  branch names, manifest and in its own name, and none of them may appear in an
  answer, an error or a log line. The one exception is its name in an answer to the person who may see it. A tool without both tests fails the build.
- Visibility: public, private, internal, no answer, an odd answer, and a repository made private between two calls.
- Two accounts, one repository each: neither can see, count or guess the other's.
- Sharing: missing, damaged, on, and turned off again between two calls.
- A renamed account, and a repository name that someone else took over: neither gets the old one's access or sharing.
- Sign-in: a client document at another address, a return from GitHub in another browser, and a change on the page without its one-time value.
- Tokens: expired, ended, for another server, a renewal token used twice, and a GitHub App that was removed.
- The same rows with the same claims give the same order as the app's own queue: one set of example repositories runs through both. It has a
  merged branch, an unmerged one, an open pull request and a row that waits for another repository.
- A row with an instruction in it comes back as text in its own field.

## 11. Steps

| Step | What | Done when |
|---|---|---|
| CP7 | The five tools for a fixed list of public repositories, no sign-in | A cloud thread gets the next item, the example repositories give the same order as in the app, and no text of a private repository appears in the tests |
| CP8 | Sign-in, private repositories, the page with sharing and "Sign out everywhere", and a security review by someone who did not build it | A private item is seen only by its owner, only with sharing on, and not after access is taken away in any of the ways in section 5 |
| CP9 | Connect it to Claude projects | The guide's steps work from an empty project, and `/vibe-next` uses the server when the local one is not there |

## 12. Questions for the owner

Asked on 2026-12-28 about CP7 and CP8, the owner answered: not yet. The questions stay open.

| Before | Question | Recommendation |
|---|---|---|
| CP7 | Build it at all? | Not yet. First work with the setup guide, and build it when threads need an order across several repositories |
| CP7 | Where does it live? | In oratio-cloud, with the rules kept here |
| CP7 | Which repositories may it serve? | This one only at first |
| CP8 | May private repositories be served at all? | Only after CP7 has been used, and after a separate security review. Until then, use a thread on the owner's computer |
| CP8 | How does an owner sign in? | With GitHub, as in section 5 |
| CP8 | Who may sign in? | The owner alone. Other people are a new decision, with its own privacy page and support |

## 13. Not known yet

- Whether Claude keeps a connector without sign-in working in cloud threads for as long as a thread runs. CP7 tries it.
- What it costs to run. That depends on the host.
- Claude follows the MCP authorization rules of 2025-11-25 and older ones, and a newer version exists. CP8 checks again which one to build for.
