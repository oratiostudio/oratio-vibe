// Made-up data for the Landed tab in a plain browser (`npm run dev`): writes public/mock/landed.json, keyed by the path of
// each project in public/mock/projects.json. Nothing is read from a repository or from GitHub. The output is git-ignored.
import { readFileSync, writeFileSync } from "node:fs";

const at = (name) => new URL(`../public/mock/${name}`, import.meta.url);
const projects = JSON.parse(readFileSync(at("projects.json"), "utf8"));

const hex = (n) => n.toString(16).padStart(40, "0");
const DAY = 86_400;
const START = 1_800_000_000;
const none = { people: "none", bots: "none" };
const unread = { state: "notChecked", flags: [], note: "Open the row to check its files" };
const clean = { state: "checked", flags: [], note: null };

const row = (n, title, o = {}) => ({
  sha: hex(n), url: `https://github.com/example/demo/pull/${n}`, title, when: START - (100 - n) * DAY, commits: 1,
  how: { kind: "pull", number: n, base: null }, agents: [], bot: null, mergedBy: "same", checks: "passed", failedAfterMerge: false,
  review: none, items: [], files: clean, attention: [], ...o,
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
];

const page = { github: "ok", notes: [], defaultBranch: "main", visibility: "public", rows, older: null, itemsChecked: true };
writeFileSync(at("landed.json"), JSON.stringify(Object.fromEntries(projects.map((p) => [p.path, page])), null, 1));
