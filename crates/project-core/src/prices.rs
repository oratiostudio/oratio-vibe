//! The price table: unit prices for tokens and hours, kept as an append-only list of versions so a report can be
//! reproduced and a cost recomputed when prices change. Dollar figures stay approximate; tokens and minutes come first.

use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PriceTable {
    /// 1, 2, 3, ...: a new version is added on every edit, old ones are kept.
    pub version: u32,
    pub per_million_tokens: f64,
    pub per_hour: f64,
    pub updated: String,
}

pub fn prices_file(data_dir: &Path) -> PathBuf {
    data_dir.join("prices.json")
}

/// Every version, oldest first. A missing or unreadable file is an empty history.
pub fn load_history(data_dir: &Path) -> Vec<PriceTable> {
    fs::read_to_string(prices_file(data_dir)).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

pub fn current(history: &[PriceTable]) -> Option<&PriceTable> {
    history.iter().max_by_key(|p| p.version)
}

/// Append a new version. Both prices must be finite and zero or more.
pub fn add_version(data_dir: &Path, per_million_tokens: f64, per_hour: f64, updated: &str) -> Result<PriceTable, String> {
    if ![per_million_tokens, per_hour].iter().all(|v| v.is_finite() && *v >= 0.0) {
        return Err("prices must be zero or more".into());
    }
    let mut h = load_history(data_dir);
    let t = PriceTable { version: current(&h).map_or(1, |c| c.version + 1), per_million_tokens, per_hour, updated: updated.to_string() };
    h.push(t.clone());
    fs::create_dir_all(data_dir).map_err(|e| e.to_string())?;
    let json = serde_json::to_string_pretty(&h).map_err(|e| e.to_string())?;
    fs::write(prices_file(data_dir), json).map_err(|e| e.to_string())?;
    Ok(t)
}

/// Approximate amount for the given usage at a table's prices.
pub fn compute_cost(tokens: Option<u64>, minutes: Option<f64>, t: &PriceTable) -> f64 {
    tokens.unwrap_or(0) as f64 / 1e6 * t.per_million_tokens + minutes.unwrap_or(0.0) / 60.0 * t.per_hour
}

/// Delete the price history. Returns how many versions it held.
pub fn clear(data_dir: &Path) -> usize {
    let n = load_history(data_dir).len();
    let _ = fs::remove_file(prices_file(data_dir));
    n
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_append_and_old_ones_are_kept() {
        let t = tempfile::tempdir().unwrap();
        assert!(current(&load_history(t.path())).is_none());
        let a = add_version(t.path(), 10.0, 60.0, "2026-12-15").unwrap();
        let b = add_version(t.path(), 12.0, 60.0, "2026-12-20").unwrap();
        assert_eq!((a.version, b.version), (1, 2));
        let h = load_history(t.path());
        assert_eq!(h.len(), 2);
        assert_eq!(current(&h).unwrap().per_million_tokens, 12.0);
        assert_eq!(h[0].per_million_tokens, 10.0);
    }

    #[test]
    fn bad_prices_are_refused_and_nothing_is_written() {
        let t = tempfile::tempdir().unwrap();
        assert!(add_version(t.path(), -1.0, 0.0, "x").is_err());
        assert!(add_version(t.path(), f64::NAN, 0.0, "x").is_err());
        assert!(add_version(t.path(), 1.0, f64::INFINITY, "x").is_err());
        assert!(!prices_file(t.path()).exists());
    }

    #[test]
    fn cost_is_tokens_and_hours_at_the_table_prices_and_clear_reports_versions() {
        let t = tempfile::tempdir().unwrap();
        let p = add_version(t.path(), 10.0, 60.0, "d").unwrap();
        assert!((compute_cost(Some(2_000_000), Some(30.0), &p) - 50.0).abs() < 1e-9);
        assert_eq!(compute_cost(None, None, &p), 0.0);
        assert_eq!(clear(t.path()), 1);
        assert_eq!(clear(t.path()), 0);
    }
}
