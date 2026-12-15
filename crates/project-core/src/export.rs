//! Read-only report files (CSV and Markdown) of a ledger's figures. Written only to the app's own data folder, only when the
//! owner asks, and removed by "delete every cost record". The files are not encrypted, and the app says so before it writes one.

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
    let guarded = if s.starts_with(['=', '+', '-', '@', '\t', '\r']) { format!("'{s}") } else { s.to_string() };
    if guarded.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", guarded.replace('"', "\"\""))
    } else {
        guarded
    }
}

fn num(v: Option<f64>) -> String {
    v.map(|x| format!("{x}")).unwrap_or_default()
}

pub fn render_csv(l: &Ledger) -> String {
    let mut o = String::from("item,status,pr,cost,tokens,minutes,note\n");
    for r in &l.rows {
        let cells = [
            csv_cell(&r.item),
            csv_cell(&r.raw_status),
            r.pr.map(|n| n.to_string()).unwrap_or_default(),
            num(r.cost),
            r.tokens.map(|n| n.to_string()).unwrap_or_default(),
            num(r.minutes),
            csv_cell(&r.note),
        ];
        o.push_str(&cells.join(","));
        o.push('\n');
    }
    o
}

fn md_cell(s: &str) -> String {
    s.replace('|', "\\|").replace('\n', " ")
}

pub fn render_markdown(project: &str, l: &Ledger, budget: Option<f64>, generated: &str) -> String {
    let mut o = format!("# Cost report: {}\n\n> **{UNENCRYPTED}**\n\nLedger: `{}`. Generated {generated}. Figures are as the session wrote them in the ledger (reported), not measured.\n\n", md_cell(project), md_cell(&l.path));
    o.push_str("| Item | Status | PR | Cost | Tokens | Minutes | Note |\n| --- | --- | --- | --- | --- | --- | --- |\n");
    for r in &l.rows {
        o.push_str(&format!(
            "| {} | {} | {} | {} | {} | {} | {} |\n",
            md_cell(&r.item), md_cell(&r.raw_status), r.pr.map(|n| format!("#{n}")).unwrap_or_default(), r.cost.map(|c| format!("${c:.2}")).unwrap_or_default(),
            r.tokens.map(|n| n.to_string()).unwrap_or_default(), num(r.minutes), md_cell(&r.note)
        ));
    }
    let total: f64 = l.rows.iter().filter_map(|r| r.cost).sum();
    let known = l.rows.iter().any(|r| r.cost.is_some());
    o.push_str("\n## Totals\n\n");
    if known {
        o.push_str(&format!("- Spend (reported): ${total:.2}\n"));
        if let Some(b) = budget {
            o.push_str(&format!("- Budget: ${b:.2}\n- {}: ${:.2}\n", if b >= total { "Remaining" } else { "Over budget by" }, (b - total).abs()));
        }
    } else {
        o.push_str("- No cost figures are recorded in this ledger.\n");
    }
    o
}

/// File-name safe: letters, digits and dashes only.
fn slug(s: &str) -> String {
    let t: String = s.chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '-' }).collect();
    let t = t.split('-').filter(|p| !p.is_empty()).collect::<Vec<_>>().join("-");
    if t.is_empty() { "project".into() } else { t }
}

pub fn exports_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("exports")
}

/// Write one report into the exports folder and return its full path. Never overwrites: the name carries the time.
pub fn write_report(data_dir: &Path, project: &str, format: Format, content: &str, secs: i64) -> Result<PathBuf, String> {
    let dir = exports_dir(data_dir);
    fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let path = dir.join(format!("{}-cost-{secs}.{}", slug(project), format.ext()));
    let mut f = fs::OpenOptions::new().write(true).create_new(true).open(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    std::io::Write::write_all(&mut f, content.as_bytes()).map_err(|e| e.to_string())?;
    Ok(path)
}

/// Delete every exported report. Returns how many files were removed.
pub fn clear(data_dir: &Path) -> usize {
    let Ok(rd) = fs::read_dir(exports_dir(data_dir)) else { return 0 };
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
    fn csv_quotes_and_defuses_formulas() {
        let c = render_csv(&ledger());
        let lines: Vec<&str> = c.lines().collect();
        assert_eq!(lines[0], "item,status,pr,cost,tokens,minutes,note");
        assert!(lines[1].starts_with("\"'=HYPERLINK(\"\"x\"\")\","), "{}", lines[1]);
        assert!(lines[1].contains(",4,2.5,1500,30,\"said \"\"ok\"\", twice\""), "{}", lines[1]);
        assert_eq!(csv_cell("plain"), "plain");
        assert_eq!(csv_cell("a,b"), "\"a,b\"");
        for bad in ["=1+1", "+1", "-1", "@x", "\tx"] {
            assert!(csv_cell(bad).starts_with("'") || csv_cell(bad).starts_with("\"'"), "{bad}");
        }
    }

    #[test]
    fn markdown_says_it_is_unencrypted_and_totals_against_the_budget() {
        let m = render_markdown("my app", &ledger(), Some(10.0), "2026-12-15");
        assert!(m.contains(UNENCRYPTED));
        assert!(m.contains("- Spend (reported): $3.50"));
        assert!(m.contains("- Remaining: $6.50"));
        assert_eq!(md_cell("a|b\nc"), "a\\|b c");
        assert!(render_markdown("p", &ledger(), Some(2.0), "d").contains("- Over budget by: $1.50"));
        let none = parse_ledger("L.md", "| Item | Status |\n|---|---|\n| A | queued |\n");
        assert!(render_markdown("p", &none, Some(5.0), "d").contains("No cost figures are recorded"));
    }

    #[test]
    fn writes_new_files_only_into_the_exports_folder_and_clear_removes_them() {
        let t = tempfile::tempdir().unwrap();
        let p = write_report(t.path(), "My App!", Format::Csv, "x", 100).unwrap();
        assert_eq!(p, t.path().join("exports").join("my-app-cost-100.csv"));
        assert!(write_report(t.path(), "My App!", Format::Csv, "y", 100).is_err(), "never overwrites");
        write_report(t.path(), "../../etc", Format::Markdown, "z", 5).unwrap();
        assert!(t.path().join("exports/etc-cost-5.md").exists());
        assert_eq!(clear(t.path()), 2);
        assert_eq!(clear(t.path()), 0);
        assert!(!t.path().join("exports").exists());
        assert_eq!(Format::parse("md"), Some(Format::Markdown));
        assert_eq!(Format::parse("pdf"), None);
    }
}
