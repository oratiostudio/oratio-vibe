// Made-up data for the Landed, Spot checks and Graph views in a plain browser (`pnpm run dev`): writes public/mock/landed.json, record.json, spot.json, graph.json, guardrails.json, compare.json and briefing.json, launches.json,
// keyed by the path of each project in public/mock/projects.json. Nothing is read from a repository or from GitHub. The
// output is git-ignored.
import { readFileSync, writeFileSync } from "node:fs";

const at = (name) => new URL(`../public/mock/${name}`, import.meta.url);
const projects = JSON.parse(readFileSync(at("projects.json"), "utf8"));

const hex = (n) => n.toString(16).padStart(40, "0");
const iso = (secs) => new Date(secs * 1000).toISOString().replace(/\.\d+Z$/, "Z");
const DAY = 86_400;
// yesterday, so that nothing is in the future
const START = Math.floor(Date.now() / 1000) - DAY;
const none = { people: "none", bots: "none" };
const unread = { state: "notChecked", flags: [], note: "Open the row to check its files" };
const clean = { state: "checked", flags: [], note: null };

const row = (n, title, o = {}) => ({
  sha: hex(n), url: `https://github.com/example/demo/pull/${n}`, title, when: START - (99 - n) * DAY, commits: 1,
  how: { kind: "pull", number: n, base: null }, agents: [], bot: null, mergedBy: "same", checks: "passed", failedAfterMerge: false,
  cancelledAfterMerge: false, review: none, items: [], files: clean, attention: [], ...o,
});
const direct = (n, title, o = {}) => row(n, title, {
  url: `https://github.com/example/demo/commit/${hex(n)}`, how: { kind: "direct", number: null, base: null },
  mergedBy: "notApplicable", ...o, attention: ["straight", ...(o.attention ?? [])],
});
const claude = [{ agent: "claude", role: "authored", confidence: "high" }];

const rows = [
  row(99, "Add export to CSV", { agents: claude, items: [{ itemId: "i0", rowId: "EX-1", text: "EX-1 Export a report", state: "done", by: "id" }] }),
  row(91, "Green pull request, red merge", { failedAfterMerge: true, attention: ["failedAfterMerge"] }),
  row(98, "Rework the build", { checks: "failed", files: { state: "checked", flags: [{ kind: "check-file", path: ".github/workflows/ci.yml" }, { kind: "skipped-test", path: "src/a.test.ts" }], note: null }, attention: ["checksFailed", "riskyFiles"] }),
  direct(97, "Quick fix on the default branch", { checks: "none", attention: ["noChecks"] }),
  row(96, "Bump a dependency", { bot: "dependabot", checks: "pending", mergedBy: "another", review: { people: "approved", bots: "commented" } }),
  row(95, "Tidy the settings page", { review: { people: "changesRequested", bots: "none" }, files: { state: "partial", flags: [], note: "Only the first 100 changed files were checked" } }),
  row(94, "Work merged into a side branch first", { how: { kind: "otherBranch", number: 94, base: "develop" }, url: `https://github.com/example/demo/commit/${hex(94)}`, mergedBy: "unknown", review: { people: "unknown", bots: "unknown" }, files: unread, attention: ["straight"] }),
  row(93, "Nothing could be read about this one", { how: { kind: "unknown", number: null, base: null }, url: null, mergedBy: "unknown", checks: "unknown", review: { people: "unknown", bots: "unknown" }, files: unread }),
  row(92, "Superseded run", { checks: "cancelled", attention: ["checksCancelled"] }),
].sort((a, b) => b.when - a.when);

// the saved record: what is listed, one older change GitHub no longer shows, a correction and an approval
const change = (r, o = {}) => ({
  kind: "change", recordedAt: iso(r.when + 3600), sha: r.sha, also: [], title: r.title, when: r.when, commits: r.commits,
  how: r.how, agents: r.agents, bot: r.bot, mergedBy: r.mergedBy, checks: r.checks,
  failedAfterMerge: r.how.kind === "pull" ? r.failedAfterMerge : null, cancelledAfterMerge: r.how.kind === "pull" ? r.cancelledAfterMerge : null,
  reviewPeople: r.review.people, reviewBots: r.review.bots, items: r.items.map((i) => ({ id: i.rowId, by: i.by })),
  files: r.files.state === "notChecked" ? null : { state: r.files.state, flags: Object.fromEntries(r.files.flags.map((f) => [f.kind, 1])) },
  partOf: null, attention: r.attention, corrections: [], ...o,
});
const approval = {
  kind: "approval", runId: "demo-1", approvedAt: iso(START - 3 * DAY), items: [{ id: "EX-1", hash: "0123456789abcdef" }], held: 1,
  limits: { perItemMinutes: 30, runMinutes: null, perItemTokens: null, runTokens: 500_000 }, imported: false,
};
const entries = [
  ...rows.map((r) => change(r, r.sha === hex(99) ? { corrections: [{ at: iso(r.when + 7200), changes: { checks: { old: "pending", new: "passed" } } }] } : {})),
  approval,
  change(row(40, "An older change, now past what GitHub lists here")),
].sort((a, b) => (b.when ?? Date.parse(b.approvedAt) / 1000) - (a.when ?? Date.parse(a.approvedAt) / 1000));

const status = {
  file: "(mock data: nothing is saved in a browser)", changes: entries.length - 1, approvals: 1, since: iso(START - 60 * DAY),
  damaged: 1, damagedLines: [4], unknownKinds: 0, truncated: false, warning: null,
};
const page = { github: "ok", notes: [], defaultBranch: "main", visibility: "public", rows, older: null, itemsChecked: true, record: status };
const saved = { status, entries, total: entries.length, next: null };
const byProject = (value) => JSON.stringify(Object.fromEntries(projects.map((p) => [p.path, value])), null, 1);
// spot checks: what the app's core would pick from the same changes, with one verdict given
const session = (n, o = {}) => ({
  at: iso(START - n * DAY), id: hex(n).slice(-16), from: "item", tool: "claude", result: "started", promptSha256: hex(n), handoffSha256: null, baseCommit: hex(90 - n),
  branch: "main", sessionId: `00000000-0000-4000-8000-${hex(n).slice(-12)}`, runId: null, items: ["EX-1"], changes: [], ...o,
});
const tie = (r, named) => ({ sha: r.sha, title: r.title, number: r.how.number, when: r.when, named });
const sessions = [
  session(1, { from: "run", runId: "demo-1", items: ["EX-1", "EX-2"], changes: [tie(rows[0], true), tie(rows[2], false)] }),
  session(2, { from: "worktree", tool: "codex", sessionId: null, branch: "claude/work" }),
  session(3, { from: "project", tool: "claude-desktop", sessionId: null, items: [], result: "failed" }),
  session(4, { from: "run", tool: null, sessionId: null, result: "copied" }),
];
writeFileSync(at("launches.json"), byProject({ status: { ...status, launches: sessions.length }, sessions, total: sessions.length, next: null, strangers: 1 }));
const spotFlags = (c) => [...c.attention.filter((a) => a !== "riskyFiles"), ...Object.keys(c.files?.flags ?? {})];
const spotUnknown = (c) => [
  c.how.kind === "unknown" && "how", c.checks === "unknown" && "checks", c.checks === "pending" && "checksPending",
  c.files === null ? "files" : c.files.state !== "checked" && "filesPartial",
].filter(Boolean);
const picks = rows.map((r) => {
  const c = change(r), flags = spotFlags(c), unknown = spotUnknown(c);
  const verdicts = r.sha === hex(97) ? [{ at: iso(START), sha: r.sha, verdict: "fail", note: "It changed the login page, which nobody asked for.", rate: 10, why: "flagged", flags, unknown }] : [];
  return { change: { ...c, verdicts }, why: flags.length ? "flagged" : unknown.length ? "unclear" : "sample", rate: 10, flags, unknown, waiting: !verdicts.length, url: r.url };
});
const spot = {
  on: true, rate: 10, since: iso(START - 30 * DAY), from: null, lastLanded: rows[0].when, queue: picks.filter((p) => p.waiting), done: picks.filter((p) => !p.waiting), passed: 0, failed: 1,
  notPicked: 4, unread: [{ from: START - 20 * DAY, to: START - 18 * DAY }], status,
};
// the graph: the project's own rows that can start, and made-up work on the ones after them
const graphOf = (p) => {
  const row = (i, o = {}) => ({ from: "row", state: i.state, waits: false, reason: null, place: "approve", by: null, ...o });
  const pull = (number, place, checks, o = {}) => ({ from: "pull", number, draft: false, checks, place, by: "number", ...o });
  const branch = (name, by = null) => ({ from: "branch", name, worktree: true, runner: false, place: "build", by });
  const session = (pid, status, by, waitingFor = null) => ({ from: "session", branch: "claude/work", pid, name: `Session ${pid}`, status, waitingFor, place: "build", by });
  const job = (id, state, place, pr = null, stoppedAt = null) => ({ from: "job", id, state, pr, stoppedAt, place, by: pr && "number" });
  const work = [
    ["build", [branch("claude/work", "words"), session(1, "waiting", "words", "permission to run a command")]],
    ["build", [branch("queue/draft", "branch"), pull(41, "build", "failed", { draft: true, by: "branch" })]],
    ["pullOpen", [pull(42, "pullOpen", "unknown")]],
    ["checks", [pull(43, "checks", "failed"), job(6, "building", "build", 43)]],
    ["checks", [pull(44, "checks", "pending")]],
    ["review", [pull(45, "review", "passed"), session(2, "busy", "number")]],
    ["merge", [{ from: "merged", number: 46, branch: "pending", place: "merge", by: "number" }]],
  ];
  const ready = p.queue.ready.map((e) => p.items.find((i) => i.id === e.id));
  const pieces = ready.map((i, n) => (work[n]
    ? { key: `row:${n}`, itemId: i.id, place: work[n][0], signs: [row(i, { place: null }), ...work[n][1]] }
    : { key: `row:${n}`, itemId: i.id, place: "approve", signs: [row(i, n % 3 ? {} : { waits: true, reason: "depends on a held item: Pick a name" })] }));
  const loose = [
    ["branch:claude/other", "build", [branch("claude/other")]],
    ["session:3", "build", [session(3, "busy", null)]],
    ["pull:47", "merge", [{ from: "merged", number: 47, branch: "failed", place: "merge", by: null }]],
    ["job:7", "approve", [job(7, "queued", "approve")]],
    ["job:8", null, [job(8, "needs decision", null)]],
  ].map(([key, place, signs]) => ({ key, itemId: null, place, signs }));
  return { pieces: [...pieces, ...loose], held: 2, oldBranches: 1 };
};
writeFileSync(at("graph.json"), JSON.stringify(Object.fromEntries(projects.map((p) => [p.path, graphOf(p)])), null, 1));
writeFileSync(at("spot.json"), byProject(spot));
const briefed = projects.map((p, n) => {
  const list = n % 3 === 2 ? [] : rows.slice(0, 5 - (n % 3) * 3).map(({ sha, title, when, how, attention }) => ({ sha, title, when, how, attention, verdict: null }));
  return {
    path: p.path, changes: list, times: list.map((c) => c.when), total: list.length, flagged: list.filter((c) => c.attention.length).length, readTo: n % 4 === 3 ? null : START,
    whole: n % 5 !== 4, current: n % 2 === 0, error: null,
  };
});
writeFileSync(at("briefing.json"), JSON.stringify(briefed, null, 1));
const guard = (id, state, detail = "") => ({ id, state, detail });
writeFileSync(at("guardrails.json"), JSON.stringify({
  github: "ok", note: null, slug: "example/app", branch: "main", youBypass: true, admin: true, checks: ["Test (Linux)", "Test (Windows)"], warning: null,
  answers: [
    guard("protected", "yes", "Blocks force pushes and deletion"), guard("pullRequest", "yes"), guard("checks", "yes", "2 checks"),
    guard("noBypass", "no", "This gh login can merge a pull request without meeting the rules. Named in the bypass lists: administrators"),
    guard("secretScanning", "yes"), guard("pushProtection", "no"), guard("dependencyAlerts", "unknown", "GitHub did not say; it tells only administrators"),
  ],
  changes: [{ at: new Date(START * 1000 - 86_400_000).toISOString(), id: "pushProtection", from: "yes", to: "no" }],
}, null, 1));
const count = (tool, changes, o) => ({
  tool, changes, weak: 0, byPull: changes, wayKnown: changes, passed: changes, checked: changes, noChecks: 0, broke: 0, afterKnown: changes,
  reviewed: 0, reviewKnown: changes, spotPassed: 0, spotFailed: 0, ...o,
});
writeFileSync(at("compare.json"), JSON.stringify(projects.map((p, n) => ({
  path: p.path, several: n % 2, bots: 3, readTo: START, askedAt: START, whole: n % 3 !== 2, error: null,
  severalModels: n % 2,
  models: [count(null, 5), count("Claude Opus 5.6", 14, { passed: 13 }), count("Claude Sonnet 5.6", 9, { broke: 1 })],
  tools: [count(null, 6, { byPull: 2, checked: 2, passed: 1, noChecks: 4 }), count("claude", 24, { passed: 22, broke: 1, spotPassed: 3, spotFailed: 1 }), count("codex", 4, { weak: 2, passed: 3 })],
})), null, 1));
writeFileSync(at("landed.json"), byProject(page));
writeFileSync(at("record.json"), byProject(saved));
