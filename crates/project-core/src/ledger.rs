//! Read a run ledger: the Markdown file a lead prompt keeps while it works a queue. Read-only, and
//! forgiving: anything that does not look like a ledger is reported as `parsed: false`, never guessed.

use crate::git::{find_bin, run_timeout};
use crate::parse::{any, is_separator, norm, pr_refs, split_row};
use crate::queue::walk;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::sync::OnceLock;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LedgerRow {
    pub item: String,
    /// queued | building | inReview | merged | parked | blocked | needsDecision | unknown
    pub status: String,
    /// The status cell as written.
    pub raw_status: String,
    pub pr: Option<u32>,
    /// open | draft | merged | closed, from `gh`, when asked for.
    pub pr_state: Option<String>,
    pub note: String,
    /// Optional `Cost` column, in the ledger's currency (a leading `$` is ignored).
    #[serde(default)]
    pub cost: Option<f64>,
    /// Optional `Tokens` column (`12,345`, `12k` and `1.2M` are read).
    #[serde(default)]
    pub tokens: Option<u64>,
    /// Optional `Minutes` column.
    #[serde(default)]
    pub minutes: Option<f64>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Ledger {
    pub path: String,
    /// running | paused | finished, from the `Status:` line.
    pub status: Option<String>,
    pub rows: Vec<LedgerRow>,
    pub before: Option<u32>,
    pub after: Option<u32>,
    /// False when no queue table was found: show the file as a link instead.
    pub parsed: bool,
    /// When the file was last changed, in seconds since 1970 (0 when unknown). A row carries no date of its own,
    /// so this is the nearest thing to "how long has this been waiting".
    #[serde(default)]
    pub modified: i64,
}

impl Ledger {
    /// Remove the cost, token and minute figures from every row, and hide money and token amounts written in the free text
    /// (item, status and note). Used wherever the owner has not allowed them to leave the app. The free-text pass is a
    /// pattern match, so it is best effort: an amount written in an unusual way can get through.
    pub fn strip_cost(&mut self) {
        for r in self.rows.iter_mut() {
            r.cost = None;
            r.tokens = None;
            r.minutes = None;
            r.item = redact_amounts(&r.item);
            r.raw_status = redact_amounts(&r.raw_status);
            r.note = redact_amounts(&r.note);
        }
    }
}

pub const AMOUNT_HIDDEN: &str = "[amount hidden]";

/// Replace money amounts (`$40`, `€1,200.50`, `12.5k USD`, `USD 40`, `40 €`, `40 dollars`), token counts (`1.5M tokens`, `2k input tokens`) and minute amounts
/// (`45 minutes`, `1.5 hours`, `30 min`) with a marker. Token and time words match only straight after a number, so
/// phrases such as "design tokens", "token budget" or "a few minutes later" are left alone.
pub fn redact_amounts(s: &str) -> String {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| {
        Regex::new(r"(?i)(?:[$€£¥]|\b(?:usd|eur|gbp))\s?\d(?:[\d.,]*\d)?(?:\s?[km]\b)?|\b\d(?:[\d.,]*\d)?(?:\s?[km])?(?:\$\B|\s?[€£¥](?:\s?\d(?:[\d.,]*\d)?(?:\s?[km]\b)?)?)|\b\d(?:[\d.,]*\d)?\s?[km]?\s?(?:usd|eur|gbp)\b(?:\s?\d(?:[\d.,]*\d)?(?:\s?[km]\b)?)?|\b\d[\d,]*(?:\.\d+)?\s?[km]?\s?(?:dollars?|euros?|pounds?|cents?|(?:(?:input|output|cached) )?tokens)\b|\b\d[\d,]*(?:\.\d+)?\s?(?:minutes?|mins?|hours?|hrs?)\b").unwrap()
    });
    re.replace_all(s, AMOUNT_HIDDEN).into_owned()
}

/// File-name patterns for a ledger (`*` is a wildcard, case-insensitive).
pub const DEFAULT_PATTERNS: &[&str] = &["*_RUN.md", "*RUN_LEDGER*.md"];

pub fn glob_match(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.to_lowercase().chars().collect();
    let t: Vec<char> = text.to_lowercase().chars().collect();
    fn go(p: &[char], t: &[char]) -> bool {
        match p.first() {
            None => t.is_empty(),
            Some('*') => (0..=t.len()).any(|i| go(&p[1..], &t[i..])),
            Some(c) => t.first() == Some(c) && go(&p[1..], &t[1..]),
        }
    }
    go(&p, &t)
}

/// Ledger files in a project: every `.md` whose file name matches one of the patterns.
pub fn find_ledgers(root: &Path, patterns: &[&str]) -> Vec<String> {
    let mut out = Vec::new();
    walk(root, root, 0, &mut |rel, _| {
        let name = rel.rsplit('/').next().unwrap_or(rel);
        if patterns.iter().any(|p| glob_match(p, name)) {
            out.push(rel.to_string());
        }
    });
    out.sort();
    out
}

fn classify(raw: &str) -> &'static str {
    // judge the first clause only: "merged; docs PR open" is merged, "built; review running" is not
    let first = raw.split([';', '(', ',', '.', '—']).next().unwrap_or(raw);
    let n = norm(first);
    if any(&n, &["decision", "needs decision", "needs owner"]) {
        "needsDecision"
    } else if any(&n, &["parked", "park", "abandoned", "dropped", "skipped"]) {
        "parked"
    } else if any(&n, &["blocked", "on hold", "waiting"]) {
        "blocked"
    } else if any(&n, &["merged", "shipped", "landed"])
        || (n.split_whitespace().count() <= 3
            && any(&n, &["done", "complete", "completed", "finished"]))
    {
        // "done" alone means finished, but "fix round 1 done" is only one step of a longer story
        "merged"
    } else if any(
        &n,
        &["in review", "review", "pr open", "ci pending", "pr opened"],
    ) {
        "inReview"
    } else if any(&n, &["not started", "not yet started", "not begun"]) {
        // checked before the building words, which include "started"
        "queued"
    } else if any(
        &n,
        &[
            "building",
            "build",
            "built",
            "in progress",
            "working",
            "running",
            "started",
            "claimed",
            "planning",
            "gating",
            "integrating",
            "wip",
        ],
    ) {
        "building"
    } else if any(
        &n,
        &["queued", "queue", "todo", "pending", "next", "not started"],
    ) {
        "queued"
    } else {
        "unknown"
    }
}

/// A number as a ledger writes it: `$1,234.50`, `12k`, `1.2M`, `~45`. Anything else is `None`, never a guess.
fn parse_amount(cell: &str) -> Option<f64> {
    let t = cell
        .trim()
        .trim_start_matches(['~', '$', '£', '€'])
        .replace([',', '_', ' '], "");
    if t.is_empty() {
        return None;
    }
    let (num, mult) = match t.chars().last()? {
        'k' | 'K' => (&t[..t.len() - 1], 1e3),
        'm' | 'M' => (&t[..t.len() - 1], 1e6),
        _ => (&t[..], 1.0),
    };
    let v: f64 = num.parse().ok()?;
    (v.is_finite() && v >= 0.0).then_some(v * mult)
}

fn percent_after(text: &str, word: &str) -> Option<u32> {
    let re = Regex::new(&format!(r"(?i){word}[^0-9\n]{{0,30}}(\d{{1,3}})\s*%")).ok()?;
    re.captures(text)
        .and_then(|c| c[1].parse().ok())
        .filter(|n| *n <= 100)
}

pub fn parse_ledger(path: &str, text: &str) -> Ledger {
    static ST: OnceLock<Regex> = OnceLock::new();
    let st = ST.get_or_init(|| Regex::new(r"(?im)^\W*status\W*:\W*([a-z][^.;(,—\n]*)").unwrap());
    // the first clause of the line: "in progress — 2 of 5 merged" reads "in progress", "running. Started 12-14" reads "running"
    let status = st.captures(text).map(|c| c[1].trim().to_lowercase());

    let lines: Vec<&str> = text.lines().collect();
    let mut rows = Vec::new();
    let mut parsed = false;
    let mut i = 0;
    let mut in_code = false;
    while i < lines.len() {
        let l = lines[i];
        if l.trim_start().starts_with("```") {
            in_code = !in_code;
        }
        if in_code || !l.trim_start().starts_with('|') {
            i += 1;
            continue;
        }
        // one table block
        let start = i;
        while i < lines.len() && lines[i].trim_start().starts_with('|') {
            i += 1;
        }
        if parsed {
            continue; // the first table that has a status column is the queue; later ones repeat it
        }
        let header = split_row(lines[start]);
        let col = |names: &[&str]| header.iter().position(|c| any(&norm(c), names));
        let Some(status_col) = col(&["status", "state", "result"]) else {
            continue;
        };
        let item_col = (0..header.len())
            .find(|ix| {
                *ix != status_col
                    && any(
                        &norm(&header[*ix]),
                        &["item", "unit", "task", "title", "work", "name"],
                    )
            })
            .or_else(|| (0..header.len()).find(|ix| *ix != status_col));
        let Some(item_col) = item_col else { continue };
        let pr_col = col(&["pr", "pull request", "pull requests"]);
        let note_col = col(&["note", "notes", "comment", "reason"]);
        let cost_col = col(&["cost", "spend", "spent"]);
        let tokens_col = col(&["tokens", "token"]);
        let minutes_col = col(&["minutes", "mins", "min"]);
        for row in &lines[start + 1..i] {
            let cells = split_row(row);
            if is_separator(&cells) {
                continue;
            }
            let item = cells.get(item_col).map(|c| c.trim()).unwrap_or("");
            if item.is_empty() {
                continue;
            }
            let raw = cells
                .get(status_col)
                .map(|c| c.trim().to_string())
                .unwrap_or_default();
            let pr = pr_col
                .and_then(|c| cells.get(c))
                .and_then(|c| pr_refs(c).first().copied())
                .or_else(|| pr_refs(row).first().copied());
            rows.push(LedgerRow {
                item: crate::parse::clean(item),
                status: classify(&raw).to_string(),
                raw_status: crate::parse::clean(&raw),
                pr,
                pr_state: None,
                note: note_col
                    .and_then(|c| cells.get(c))
                    .map(|c| crate::parse::clean(c))
                    .unwrap_or_default(),
                cost: cost_col
                    .and_then(|c| cells.get(c))
                    .and_then(|c| parse_amount(c)),
                tokens: tokens_col
                    .and_then(|c| cells.get(c))
                    .and_then(|c| parse_amount(c))
                    .map(|v| v.round() as u64),
                minutes: minutes_col
                    .and_then(|c| cells.get(c))
                    .and_then(|c| parse_amount(c)),
            });
        }
        parsed = !rows.is_empty();
    }
    Ledger {
        path: path.to_string(),
        status,
        rows,
        before: percent_after(text, "before"),
        after: percent_after(text, "after"),
        parsed,
        modified: 0,
    }
}

/// Resolve each row's pull request to a live state with `gh pr view` (read-only, at most 30 lookups).
fn add_pr_states(root: &Path, rows: &mut [LedgerRow]) {
    let Some(gh) = find_bin("gh") else { return };
    let mut cache: HashMap<u32, Option<String>> = HashMap::new();
    for r in rows.iter_mut() {
        let Some(n) = r.pr else { continue };
        if cache.len() >= 30 && !cache.contains_key(&n) {
            continue;
        }
        let state = cache
            .entry(n)
            .or_insert_with(|| {
                let out = run_timeout(&gh, root, &["pr", "view", &n.to_string(), "--json", "state,isDraft", "--jq", r#"if .state=="OPEN" then (if .isDraft then "draft" else "open" end) else (.state|ascii_downcase) end"#], 12).ok()?;
                let s = out.trim().to_string();
                (!s.is_empty()).then_some(s)
            })
            .clone();
        r.pr_state = state;
    }
}

/// Read and parse a ledger. `rel` is relative to `root`, or an absolute path; it must be a `.md` file
/// no larger than 1 MB.
pub fn read_ledger(root: &Path, rel: &str, use_gh: bool) -> Result<Ledger, String> {
    if !rel.to_lowercase().ends_with(".md") {
        return Err("a ledger must be a .md file".into());
    }
    let full = if Path::new(rel).is_absolute() {
        Path::new(rel).to_path_buf()
    } else {
        root.join(rel)
    };
    let meta = fs::metadata(&full).map_err(|e| format!("{rel}: {e}"))?;
    if !meta.is_file() || meta.len() > 1_000_000 {
        return Err(format!("{rel}: not a readable ledger (a file under 1 MB)"));
    }
    let text = fs::read_to_string(&full).map_err(|e| format!("{rel}: {e}"))?;
    let mut l = parse_ledger(rel, &text);
    l.modified = meta
        .modified()
        .ok()
        .and_then(|m| m.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs() as i64);
    if use_gh && root.join(".git").exists() {
        add_pr_states(root, &mut l.rows);
    }
    Ok(l)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "# Run ledger: export work\n\nStatus: running. Started 2026-12-14.\n\n## Queue\n\n| Item | Status | PR | Note |\n|---|---|---|---|\n| Add CSV export | merged | #41 | docs updated |\n| Add PDF export | in review | PR 42 | CI pending |\n| Sync engine | building | | |\n| Billing | needs decision | | pick a provider |\n| Old idea | parked (two failed fixes) | | |\n| Search | queued | | |\n| Odd | ¯\\_(ツ)_/¯ | | |\n\n## Later\n\n| Item | Status |\n|---|---|\n| Repeat | merged |\n\nProgress before: 12% after: 19%\n";

    #[test]
    fn stripping_cost_also_hides_amounts_written_in_free_text() {
        for (text, want) in [
            ("cost $40 so far.", "cost [amount hidden] so far."),
            (
                "USD 400 a month, 400$ now, 40 €",
                "[amount hidden] a month, [amount hidden] now, [amount hidden]",
            ),
            // a number before an amount does not leave the amount behind
            ("for PR 12 $400", "for PR 12 [amount hidden]"),
            ("for PR 12 USD 400", "for PR [amount hidden]"),
            (
                "12 €400 and 1.200,50 €",
                "[amount hidden] and [amount hidden]",
            ),
            // a dollar sign that is not money
            (
                "chmod 755 $DIR, 1.2.3 $VERSION",
                "chmod 755 $DIR, 1.2.3 $VERSION",
            ),
            ("Fix #12 $PATH in 2.0 ${TAG}", "Fix #12 $PATH in 2.0 ${TAG}"),
            ("2026-12-24 $ cargo test", "2026-12-24 $ cargo test"),
            ("1.2M input tokens", "[amount hidden]"),
            (
                "spent €1,200.50 and £3k",
                "spent [amount hidden] and [amount hidden]",
            ),
            (
                "about 12.5k USD, 40 dollars",
                "about [amount hidden], [amount hidden]",
            ),
            (
                "used 1.5M tokens (900 tokens cached)",
                "used [amount hidden] ([amount hidden] cached)",
            ),
            (
                "12k tokens, 1,200 tokens, 3.5M tokens",
                "[amount hidden], [amount hidden], [amount hidden]",
            ),
            (
                "took 45 minutes, 1.5 hours, 30 min, 2 hrs",
                "took [amount hidden], [amount hidden], [amount hidden], [amount hidden]",
            ),
            (
                "update the design tokens; token budget; a few minutes later; an hour or so",
                "update the design tokens; token budget; a few minutes later; an hour or so",
            ),
            (
                "PR #41 took 3 tries, see $HOME and v2.0",
                "PR #41 took 3 tries, see $HOME and v2.0",
            ),
        ] {
            assert_eq!(redact_amounts(text), want);
        }
        let mut l = parse_ledger("A_RUN.md", "Status: running\n\n| Item | Status | Cost | Tokens | Minutes | Note |\n|---|---|---|---|---|---|\n| Ship the $5 plan | merged ($2 over) | $2.50 | 1.5k | 30 | cost $2.50, 1.5k tokens |\n");
        l.strip_cost();
        let r = &l.rows[0];
        assert_eq!((r.cost, r.tokens, r.minutes), (None, None, None));
        assert_eq!(r.item, "Ship the [amount hidden] plan");
        assert_eq!(r.raw_status, "merged ([amount hidden] over)");
        assert_eq!(r.note, "cost [amount hidden], [amount hidden]");
        assert_eq!(r.status, "merged");
    }

    #[test]
    fn parses_the_queue_table_and_status_line() {
        let l = parse_ledger("RUN.md", SAMPLE);
        assert!(l.parsed);
        assert_eq!(l.status.as_deref(), Some("running"));
        let st: Vec<&str> = l.rows.iter().map(|r| r.status.as_str()).collect();
        assert_eq!(
            st,
            vec![
                "merged",
                "inReview",
                "building",
                "needsDecision",
                "parked",
                "queued",
                "unknown"
            ]
        );
        assert_eq!(l.rows[0].pr, Some(41));
        assert_eq!(l.rows[1].pr, Some(42));
        assert_eq!(l.rows[3].note, "pick a provider");
        assert_eq!(l.rows[4].raw_status, "parked (two failed fixes)");
        assert_eq!((l.before, l.after), (Some(12), Some(19)));
        assert!(
            !l.rows.iter().any(|r| r.item == "Repeat"),
            "only the first status table is the queue"
        );
    }

    #[test]
    fn a_units_table_in_a_free_form_ledger_still_reads() {
        let md = "# Dev Lead run ledger\n\nStatus: finished (both merged)\n\n| Unit | Builder | Branch | Status | Commit |\n| --- | --- | --- | --- | --- |\n| A Export | sub-agent | `agent/export` | built; review running | `1111111` |\n| B Import | sub-agent | b | PR example-org/example-repo#233 opened | `2222222` |\n";
        let l = parse_ledger("L.md", md);
        assert!(l.parsed);
        assert_eq!(l.status.as_deref(), Some("finished"));
        assert_eq!(l.rows[0].item, "A Export");
        assert_eq!(l.rows[0].status, "building");
        assert_eq!(l.rows[1].pr, Some(233));
        assert_eq!(classify("fix round 1 done (findings 1, 2)"), "unknown");
        assert_eq!(classify("Done"), "merged");
        assert_eq!(classify("merged 2026-12-05"), "merged");
    }

    #[test]
    fn a_multi_word_status_line_and_not_started_rows_read_correctly() {
        let md = "Status: in progress — 2 of 3 merged\n\n| Item | Status |\n|---|---|\n| A | merged |\n| B | not started |\n| C | started |\n";
        let l = parse_ledger("L.md", md);
        assert_eq!(l.status.as_deref(), Some("in progress"));
        let st: Vec<&str> = l.rows.iter().map(|r| r.status.as_str()).collect();
        assert_eq!(st, vec!["merged", "queued", "building"]);
    }

    #[test]
    fn optional_cost_tokens_and_minutes_columns_are_read() {
        let md = "Status: running\n\n| Item | Status | Cost | Tokens | Minutes |\n|---|---|---|---|---|\n| A | merged | $1,234.50 | 1.2M | 45 |\n| B | building | ~3 | 12,345 | |\n| C | queued | n/a | lots | -5 |\n";
        let l = parse_ledger("L.md", md);
        assert_eq!(
            (l.rows[0].cost, l.rows[0].tokens, l.rows[0].minutes),
            (Some(1234.5), Some(1_200_000), Some(45.0))
        );
        assert_eq!(
            (l.rows[1].cost, l.rows[1].tokens, l.rows[1].minutes),
            (Some(3.0), Some(12_345), None)
        );
        assert_eq!(
            (l.rows[2].cost, l.rows[2].tokens, l.rows[2].minutes),
            (None, None, None)
        );
        let plain = parse_ledger("L.md", SAMPLE);
        assert!(plain
            .rows
            .iter()
            .all(|r| r.cost.is_none() && r.tokens.is_none() && r.minutes.is_none()));
    }

    #[test]
    fn no_queue_table_means_not_parsed() {
        let l = parse_ledger(
            "L.md",
            "# Notes\n\nStatus: running\n\nJust prose.\n\n| A | B |\n|---|---|\n| 1 | 2 |\n",
        );
        assert!(!l.parsed);
        assert!(l.rows.is_empty());
        assert_eq!(l.status.as_deref(), Some("running"));
    }

    #[test]
    fn globs_and_discovery() {
        assert!(glob_match("*_RUN.md", "DEVLEAD_T4_run.md"));
        assert!(!glob_match("*_RUN.md", "RUN.md"));
        assert!(glob_match("*run ledger*", "My Run Ledger 2.md"));
        let t = tempfile::tempdir().unwrap();
        fs::create_dir_all(t.path().join("build-log")).unwrap();
        fs::write(t.path().join("build-log/A_RUN.md"), SAMPLE).unwrap();
        fs::write(t.path().join("README.md"), "x").unwrap();
        assert_eq!(
            find_ledgers(t.path(), DEFAULT_PATTERNS),
            vec!["build-log/A_RUN.md".to_string()]
        );
        let l = read_ledger(t.path(), "build-log/A_RUN.md", false).unwrap();
        assert_eq!(l.rows.len(), 7);
        assert!(l.modified > 1_700_000_000, "the file's change time is read");
        assert!(read_ledger(t.path(), "README.txt", false).is_err());
    }
}
