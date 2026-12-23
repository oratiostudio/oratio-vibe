// Made-up data for the Landed tab in a plain browser (`npm run dev`): writes public/mock/landed.json and record.json,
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
writeFileSync(at("landed.json"), byProject(page));
writeFileSync(at("record.json"), byProject(saved));
