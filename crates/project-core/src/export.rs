//! Read-only report files (CSV and Markdown) of a ledger's figures. Written only to the app's own data folder, only when the
//! owner asks, and removed by "delete every cost record". The files are not encrypted, and the app says so before it writes one.

use crate::handoff::{CostFigure, Provenance, RunRecord};
use crate::ledger::Ledger;
use std::fs;
use std::path::{Path, PathBuf};

pub const UNENCRYPTED: &str = "This file is not encrypted. Anyone who can read it, or who you send it to, can read the figures in it.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Csv,
    Markdown,
}

impl Format {
    pub fn parse(s: &str) -> Option<Format> {
        match s {
            "csv" => Some(Format::Csv),
            "markdown" | "md" => Some(Format::Markdown),
            _ => None,
        }
    }
    pub fn ext(self) -> &'static str {
        match self {
            Format::Csv => "csv",
            Format::Markdown => "md",
        }
    }
}

/// A CSV cell. Quoted when needed, and a cell that a spreadsheet would read as a formula gets a leading apostrophe.
pub fn csv_cell(s: &str) -> String {
    let guarded = if s.starts_with(['=', '+', '-', '@', '\t', '\r']) {
        format!("'{s}")
    } else {
        s.to_string()
    };
    if guarded.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", guarded.replace('"', "\"\""))
    } else {
        guarded
    }
}

fn num(v: Option<f64>) -> String {
    v.map(|x| format!("{x}")).unwrap_or_default()
}

/// `include_cost` false gives the usage-only report: no cost column and no dollar figure, only tokens and minutes.
/// The CSV stays one table of the ledger's rows; run-record figures are carried by the Markdown report only.
pub fn render_csv(l: &Ledger, include_cost: bool) -> String {
    let mut o = String::from(if include_cost {
        "item,status,pr,tokens,minutes,cost,note\n"
    } else {
        "item,status,pr,tokens,minutes,note\n"
    });
    for r in &l.rows {
        let mut cells = vec![
            csv_cell(&r.item),
            csv_cell(&r.raw_status),
            r.pr.map(|n| n.to_string()).unwrap_or_default(),
        ];
        cells.push(r.tokens.map(|n| n.to_string()).unwrap_or_default());
        cells.push(num(r.minutes));
        if include_cost {
            cells.push(num(r.cost));
        }
        cells.push(csv_cell(&r.note));
        o.push_str(&cells.join(","));
        o.push('\n');
    }
    o
}

pub(crate) fn md_cell(s: &str) -> String {
    s.replace('|', "\\|").replace('\n', " ")
}

fn label(p: Provenance) -> &'static str {
    match p {
        Provenance::Measured => "measured",
        Provenance::Reported => "reported",
        Provenance::Estimated => "estimated",
    }
}

/// One run-record figure as lines: tokens first, then the four classes, then minutes, then (full report only) cost.
fn figure_lines(title: &str, f: &CostFigure, include_cost: bool) -> Vec<String> {
    let lab = label(f.provenance);
    let mark = if f.provenance == Provenance::Estimated {
        "~"
    } else {
        ""
    };
    let mut v = Vec::new();
    let mut count = |name: &str, n: Option<u64>| {
        if let Some(n) = n {
            v.push(format!("- {title} {name} ({lab}): {mark}{n}"));
        }
    };
    count("tokens", f.tokens);
    count("input tokens", f.input);
    count("output tokens", f.output);
    count("cache creation tokens", f.cache_creation);
    count("cache read tokens", f.cache_read);
    if let Some(m) = f.minutes {
        v.push(format!("- {title} minutes ({lab}): {mark}{m}"));
    }
    if include_cost {
        if let Some(c) = f.cost {
            v.push(format!("- {title} cost ({lab}): {mark}${c:.2}"));
        }
    }
    v
}

/// The latest run record's figures, with their provenance. The usage-only report never carries a cost or a price.
fn run_totals(run: &RunRecord, include_cost: bool) -> String {
    let mut lines = Vec::new();
    if let Some(a) = &run.actual {
        lines.extend(figure_lines("Actual", a, include_cost));
    }
    if let Some(p) = &run.planned {
        lines.extend(figure_lines("Planned", p, include_cost));
    }
    if lines.is_empty() {
        return String::new();
    }
    let mut o = format!("\n## Run totals\n\nLatest run record, {}. Each figure carries its own label; `~` marks an estimate.\n\n{}\n", md_cell(&run.created), lines.join("\n"));
    let has_amount = run
        .actual
        .iter()
        .chain(run.planned.iter())
        .any(|f| f.cost.is_some());
    if let (true, true, Some(t)) = (include_cost, has_amount, &run.price_table) {
        o.push_str(&format!(
            "\nAmounts use price table v{}, {}.\n",
            t.version,
            md_cell(&t.updated)
        ));
    }
    o
}

pub fn render_markdown(
    project: &str,
    l: &Ledger,
    run: Option<&RunRecord>,
    budget: Option<f64>,
    generated: &str,
    include_cost: bool,
) -> String {
    let what = if include_cost { "Cost" } else { "Usage" };
    let mut o = format!("# {what} report: {}\n\n> **{UNENCRYPTED}**\n\nLedger: `{}`. Generated {generated}. Ledger figures are as the session wrote them (reported).\n\n", md_cell(project), md_cell(&l.path));
    if include_cost {
        o.push_str("| Item | Status | PR | Tokens | Minutes | Cost | Note |\n| --- | --- | --- | --- | --- | --- | --- |\n");
    } else {
        o.push_str("| Item | Status | PR | Tokens | Minutes | Note |\n| --- | --- | --- | --- | --- | --- |\n");
    }
    for r in &l.rows {
        let mut cells = vec![
            md_cell(&r.item),
            md_cell(&r.raw_status),
            r.pr.map(|n| format!("#{n}")).unwrap_or_default(),
        ];
        cells.push(r.tokens.map(|n| n.to_string()).unwrap_or_default());
        cells.push(num(r.minutes));
        if include_cost {
            cells.push(r.cost.map(|c| format!("${c:.2}")).unwrap_or_default());
        }
        cells.push(md_cell(&r.note));
        o.push_str(&format!("| {} |\n", cells.join(" | ")));
    }
    o.push_str("\n## Totals\n\n");
    if include_cost {
        let total: f64 = l.rows.iter().filter_map(|r| r.cost).sum();
        let known = l.rows.iter().any(|r| r.cost.is_some());
        if known {
            o.push_str(&format!("- Spend (reported): ${total:.2}\n"));
            if let Some(b) = budget {
                o.push_str(&format!(
                    "- Budget: ${b:.2}\n- {}: ${:.2}\n",
                    if b >= total {
                        "Remaining"
                    } else {
                        "Over budget by"
                    },
                    (b - total).abs()
                ));
            }
        } else {
            o.push_str("- No cost figures are recorded in this ledger.\n");
        }
    } else {
        let tokens: Vec<u64> = l.rows.iter().filter_map(|r| r.tokens).collect();
        let minutes: Vec<f64> = l.rows.iter().filter_map(|r| r.minutes).collect();
        if !tokens.is_empty() {
            o.push_str(&format!(
                "- Tokens (reported): {}\n",
                tokens.iter().sum::<u64>()
            ));
        }
        if !minutes.is_empty() {
            o.push_str(&format!(
                "- Minutes (reported): {}\n",
                minutes.iter().sum::<f64>()
            ));
        }
        if tokens.is_empty() && minutes.is_empty() {
            o.push_str("- No token or minute figures are recorded in this ledger.\n");
        }
    }
    if let Some(r) = run {
        o.push_str(&run_totals(r, include_cost));
    }
    o
}

/// The body of one report. When `text_open` is false (the repository is private or unknown and the owner has not turned on "share
/// private items", spec 8.3) item names and notes are replaced by "row N" first, in every format, so the one place that writes an
/// export cannot forget it.
#[allow(clippy::too_many_arguments)] // one flat argument per input the report is built from
pub fn render(
    fmt: Format,
    project: &str,
    l: &Ledger,
    run: Option<&RunRecord>,
    budget: Option<f64>,
    generated: &str,
    include_cost: bool,
    text_open: bool,
) -> String {
    let mut l = l.clone();
    if !text_open {
        crate::share::redact_ledger(&mut l);
    }
    match fmt {
        Format::Csv => render_csv(&l, include_cost),
        Format::Markdown => render_markdown(project, &l, run, budget, generated, include_cost),
    }
}

/// File-name safe: letters, digits and dashes only.
pub(crate) fn slug(s: &str) -> String {
    let t: String = s
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    let t = t
        .split('-')
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join("-");
    if t.is_empty() {
        "project".into()
    } else {
        t
    }
}

pub fn exports_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("exports")
}

/// Write one report into the exports folder and return its full path. Never overwrites: the name carries the time.
pub fn write_report(
    data_dir: &Path,
    project: &str,
    format: Format,
    content: &str,
    secs: i64,
) -> Result<PathBuf, String> {
    let name = format!("{}-cost-{secs}.{}", slug(project), format.ext());
    write_new(&exports_dir(data_dir), &name, content)
}

/// Write a new file into `dir`, creating the folder. An existing file is never overwritten.
pub(crate) fn write_new(dir: &Path, name: &str, content: &str) -> Result<PathBuf, String> {
    fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let path = dir.join(name);
    let mut f = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    std::io::Write::write_all(&mut f, content.as_bytes()).map_err(|e| e.to_string())?;
    Ok(path)
}

/// Delete every exported report. Returns how many files were removed.
pub fn clear(data_dir: &Path) -> usize {
    let Ok(rd) = fs::read_dir(exports_dir(data_dir)) else {
        return 0;
    };
    let mut n = 0;
    for e in rd.flatten() {
        let p = e.path();
        if p.is_file() && fs::remove_file(&p).is_ok() {
            n += 1;
        }
    }
    let _ = fs::remove_dir(exports_dir(data_dir));
    n
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ledger::parse_ledger;

    fn ledger() -> Ledger {
        parse_ledger(
            "L_RUN.md",
            "Status: running\n\n| Item | Status | PR | Cost | Tokens | Minutes | Note |\n|---|---|---|---|---|---|---|\n| =HYPERLINK(\"x\") | merged | #4 | $2.50 | 1.5k | 30 | said \"ok\", twice |\n| B | building | | 1 | | | |\n",
        )
    }

    #[test]
    fn a_report_of_a_repository_that_is_not_shared_has_no_item_names_or_notes() {
        let secret = parse_ledger("L_RUN.md", "Status: running\n\n| Item | Status | PR | Cost | Note |\n|---|---|---|---|---|\n| Launch the secret thing | merged (secret detail) | #4 | $2.50 | confidential note |\n");
        for fmt in [Format::Csv, Format::Markdown] {
            let shut = render(fmt, "p", &secret, None, None, "d", true, false);
            assert!(
                !shut.contains("secret") && !shut.contains("confidential"),
                "{fmt:?}: {shut}"
            );
            assert!(
                shut.contains("row 1") && shut.contains('4') && shut.contains("2.5"),
                "ids, status, pr and cost stay: {shut}"
            );
            let open = render(fmt, "p", &secret, None, None, "d", true, true);
            assert!(
                open.contains("Launch the secret thing") && open.contains("confidential note"),
                "{fmt:?}: {open}"
            );
        }
        // the usage-only report is withheld the same way
        assert!(
            !render(Format::Csv, "p", &secret, None, None, "d", false, false).contains("secret")
        );
    }

    #[test]
    fn csv_quotes_and_defuses_formulas() {
        let c = render_csv(&ledger(), true);
        let lines: Vec<&str> = c.lines().collect();
        assert_eq!(lines[0], "item,status,pr,tokens,minutes,cost,note");
        assert!(
            lines[1].starts_with("\"'=HYPERLINK(\"\"x\"\")\","),
            "{}",
            lines[1]
        );
        assert!(
            lines[1].contains(",4,1500,30,2.5,\"said \"\"ok\"\", twice\""),
            "{}",
            lines[1]
        );
        assert_eq!(csv_cell("plain"), "plain");
        assert_eq!(csv_cell("a,b"), "\"a,b\"");
        for bad in ["=1+1", "+1", "-1", "@x", "\tx"] {
            assert!(
                csv_cell(bad).starts_with("'") || csv_cell(bad).starts_with("\"'"),
                "{bad}"
            );
        }
    }

    #[test]
    fn markdown_says_it_is_unencrypted_and_totals_against_the_budget() {
        let m = render_markdown("my app", &ledger(), None, Some(10.0), "2026-12-15", true);
        assert!(m.contains(UNENCRYPTED));
        assert!(m.contains("- Spend (reported): $3.50"));
        assert!(m.contains("- Remaining: $6.50"));
        assert_eq!(md_cell("a|b\nc"), "a\\|b c");
        assert!(render_markdown("p", &ledger(), None, Some(2.0), "d", true)
            .contains("- Over budget by: $1.50"));
        let none = parse_ledger("L.md", "| Item | Status |\n|---|---|\n| A | queued |\n");
        assert!(render_markdown("p", &none, None, Some(5.0), "d", true)
            .contains("No cost figures are recorded"));
    }

    #[test]
    fn usage_only_csv_has_no_cost_column_or_figure_and_keeps_the_formula_guard() {
        let c = render_csv(&ledger(), false);
        let lines: Vec<&str> = c.lines().collect();
        assert_eq!(lines[0], "item,status,pr,tokens,minutes,note");
        assert!(
            lines[1].starts_with("\"'=HYPERLINK(\"\"x\"\")\","),
            "{}",
            lines[1]
        );
        assert!(
            lines[1].ends_with(",4,1500,30,\"said \"\"ok\"\", twice\""),
            "{}",
            lines[1]
        );
        assert_eq!(lines[2], "B,building,,,,");
        assert!(!c.contains("2.5") && !c.contains('$'), "{c}");
    }

    #[test]
    fn usage_only_markdown_has_no_cost_dollar_total_or_budget_but_totals_tokens_and_minutes() {
        let m = render_markdown("my app", &ledger(), None, Some(10.0), "2026-12-15", false);
        assert!(m.contains(UNENCRYPTED));
        assert!(m.contains("| Item | Status | PR | Tokens | Minutes | Note |"));
        assert!(
            !m.contains("Cost")
                && !m.contains('$')
                && !m.contains("Budget")
                && !m.contains("Spend"),
            "{m}"
        );
        assert!(
            m.contains("- Tokens (reported): 1500\n") && m.contains("- Minutes (reported): 30\n"),
            "{m}"
        );
        let none = parse_ledger("L.md", "| Item | Status |\n|---|---|\n| A | queued |\n");
        assert!(render_markdown("p", &none, None, None, "d", false)
            .contains("No token or minute figures"));
    }

    #[test]
    fn full_markdown_keeps_its_cost_column() {
        let m = render_markdown("my app", &ledger(), None, None, "d", true);
        assert!(m.starts_with("# Cost report: my app"));
        assert!(m.contains("| Item | Status | PR | Tokens | Minutes | Cost | Note |"));
        assert!(m.contains("| #4 | 1500 | 30 | $2.50 |"), "{m}");
    }

    fn fig(tokens: u64, cost: Option<f64>, provenance: Provenance) -> CostFigure {
        CostFigure {
            tokens: Some(tokens),
            minutes: Some(12.0),
            cost,
            provenance,
            input: None,
            output: None,
            cache_creation: None,
            cache_read: None,
        }
    }

    fn record(actual: Option<CostFigure>, planned: Option<CostFigure>, table: bool) -> RunRecord {
        let mut r: RunRecord = serde_json::from_value(serde_json::json!({
            "id": "r1", "project": "/p", "projectName": "p", "created": "2026-12-15T10:00:00Z", "items": [], "onHold": [],
            "limits": {}, "leadPrompt": null, "handoffFile": "h.md"
        }))
        .unwrap();
        r.actual = actual;
        r.planned = planned;
        if table {
            r.price_table = Some(crate::prices::PriceTable {
                version: 3,
                per_million_tokens: 5.0,
                per_hour: 40.0,
                updated: "2026-12-01".into(),
                per_million_input: None,
                per_million_output: None,
                per_million_cache_creation: None,
                per_million_cache_read: None,
            });
        }
        r
    }

    #[test]
    fn run_totals_carry_labels_tokens_first_and_the_estimate_mark() {
        let mut a = fig(1500, Some(2.0), Provenance::Measured);
        a.input = Some(1000);
        a.output = Some(500);
        let r = record(
            Some(a),
            Some(fig(2000, Some(3.0), Provenance::Estimated)),
            true,
        );
        let m = render_markdown("p", &ledger(), Some(&r), None, "d", true);
        assert!(m.contains("## Run totals"), "{m}");
        let at = m
            .find("Actual tokens (measured): 1500")
            .expect("actual tokens");
        let ai = m
            .find("Actual input tokens (measured): 1000")
            .expect("input");
        let am = m.find("Actual minutes (measured): 12").expect("minutes");
        let ac = m.find("Actual cost (measured): $2.00").expect("cost");
        assert!(at < ai && ai < am && am < ac, "{m}");
        assert!(
            m.contains("Planned tokens (estimated): ~2000")
                && m.contains("Planned cost (estimated): ~$3.00"),
            "{m}"
        );
        assert!(m.contains("Amounts use price table v3, 2026-12-01."), "{m}");
        assert!(m.contains("(reported)."), "ledger line stays reported");
        assert!(!m.contains("not measured"));
    }

    #[test]
    fn usage_only_run_totals_never_carry_a_cost_or_price() {
        let r = record(Some(fig(1500, Some(2.0), Provenance::Measured)), None, true);
        let m = render_markdown("p", &ledger(), Some(&r), Some(10.0), "d", false);
        assert!(
            m.contains("Actual tokens (measured): 1500")
                && m.contains("Actual minutes (measured): 12"),
            "{m}"
        );
        assert!(
            !m.contains('$') && !m.contains("price table") && !m.contains("cost"),
            "{m}"
        );
    }

    #[test]
    fn the_price_version_needs_an_amount_and_a_stored_table() {
        let tokens_only = record(Some(fig(1500, None, Provenance::Measured)), None, true);
        assert!(
            !render_markdown("p", &ledger(), Some(&tokens_only), None, "d", true)
                .contains("price table")
        );
        let no_table = record(
            Some(fig(1500, Some(2.0), Provenance::Reported)),
            None,
            false,
        );
        let m = render_markdown("p", &ledger(), Some(&no_table), None, "d", true);
        assert!(
            m.contains("Actual cost (reported): $2.00") && !m.contains("price table"),
            "{m}"
        );
    }

    #[test]
    fn no_run_record_or_an_empty_one_means_no_section() {
        assert!(!render_markdown("p", &ledger(), None, None, "d", true).contains("Run totals"));
        assert!(!render_markdown(
            "p",
            &ledger(),
            Some(&record(None, None, true)),
            None,
            "d",
            true
        )
        .contains("Run totals"));
    }

    #[test]
    fn writes_new_files_only_into_the_exports_folder_and_clear_removes_them() {
        let t = tempfile::tempdir().unwrap();
        let p = write_report(t.path(), "My App!", Format::Csv, "x", 100).unwrap();
        assert_eq!(p, t.path().join("exports").join("my-app-cost-100.csv"));
        assert!(
            write_report(t.path(), "My App!", Format::Csv, "y", 100).is_err(),
            "never overwrites"
        );
        write_report(t.path(), "../../etc", Format::Markdown, "z", 5).unwrap();
        assert!(t.path().join("exports/etc-cost-5.md").exists());
        assert_eq!(clear(t.path()), 2);
        assert_eq!(clear(t.path()), 0);
        assert!(!t.path().join("exports").exists());
        assert_eq!(Format::parse("md"), Some(Format::Markdown));
        assert_eq!(Format::parse("pdf"), None);
    }
}
