//! Planned and actual cost on a stored run record. The records live in the app's own data folder, never in a project.

use crate::handoff::{render_handoff, CostFigure, RunRecord};
use crate::prices::PriceTable;
use std::fs;
use std::path::{Path, PathBuf};

fn record_path(runs: &Path, id: &str) -> Result<PathBuf, String> {
    if id.is_empty()
        || id.len() > 120
        || !id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err("not a run id".into());
    }
    Ok(runs.join(format!("{id}.json")))
}

fn write(path: &Path, r: &RunRecord) -> Result<(), String> {
    let json = serde_json::to_string_pretty(r).map_err(|e| e.to_string())?;
    fs::write(path, json).map_err(|e| format!("{}: {e}", path.display()))
}

/// Set the planned and/or actual figure on a run record. `None` leaves that figure as it was. Both are validated first.
/// The price table in force is stored with the record the first time a figure is saved, and then kept.
pub fn set_run_cost(
    runs: &Path,
    id: &str,
    planned: Option<CostFigure>,
    actual: Option<CostFigure>,
    prices: Option<&PriceTable>,
) -> Result<RunRecord, String> {
    for f in planned.iter().chain(actual.iter()) {
        f.validate()?;
    }
    let path = record_path(runs, id)?;
    let text = fs::read_to_string(&path).map_err(|_| format!("no run record {id}"))?;
    let mut r: RunRecord =
        serde_json::from_str(&text).map_err(|e| format!("run record {id}: {e}"))?;
    if planned.is_some() {
        r.planned = planned;
    }
    if actual.is_some() {
        r.actual = actual;
    }
    // The price table is money configuration: it is kept with a record only once a figure carries an amount that was priced with it.
    // A figure of tokens or minutes alone (for example measured by the usage reader with cost tracking off) leaves it out.
    let has_amount = r
        .planned
        .iter()
        .chain(r.actual.iter())
        .any(|f| f.cost.is_some());
    if has_amount && r.price_table.is_none() {
        r.price_table = prices.cloned();
    }
    write(&path, &r)?;
    Ok(r)
}

/// Remove planned and actual cost, and the dollar limits, from every run record. Returns how many records held any.
/// A record's hand-off file may carry the dollar limits too (when the owner shared them), so it is written again without
/// them. Time limits and the queue stay as they were.
pub fn clear_run_costs(runs: &Path) -> Result<u32, String> {
    let Ok(rd) = fs::read_dir(runs) else {
        return Ok(0);
    };
    let mut n = 0;
    for e in rd.flatten() {
        let path = e.path();
        if path.extension().is_none_or(|x| x != "json") {
            continue;
        }
        let Ok(text) = fs::read_to_string(&path) else {
            continue;
        };
        let Ok(mut r) = serde_json::from_str::<RunRecord>(&text) else {
            continue;
        };
        let money_limits = r.limits.per_item_usd.is_some() || r.limits.run_usd.is_some();
        if r.planned.is_some() || r.actual.is_some() || money_limits {
            r.planned = None;
            r.actual = None;
            r.price_table = None;
            r.limits.per_item_usd = None;
            r.limits.run_usd = None;
            write(&path, &r)?;
            if money_limits {
                // the hand-off sits next to the record under the same name; a link or a missing file is left alone
                let md = path.with_extension("md");
                if fs::symlink_metadata(&md).is_ok_and(|m| m.is_file()) {
                    fs::write(&md, render_handoff(&r, false))
                        .map_err(|e| format!("{}: {e}", md.display()))?;
                }
            }
            n += 1;
        }
    }
    Ok(n)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::handoff::{Limits, Provenance};

    fn rec(id: &str) -> RunRecord {
        RunRecord {
            brief: None,
            goals: vec![],
            id: id.into(),
            project: "/p".into(),
            project_name: "p".into(),
            created: "t".into(),
            items: vec![],
            on_hold: vec![],
            limits: Limits::default(),
            lead_prompt: None,
            handoff_file: "/h.md".into(),
            oratio_run: None,
            planned: None,
            actual: None,
            notes: None,
            price_table: None,
        }
    }
    fn fig(tokens: u64, p: Provenance) -> CostFigure {
        CostFigure {
            tokens: Some(tokens),
            minutes: None,
            cost: Some(1.5),
            provenance: p,
            input: None,
            output: None,
            cache_creation: None,
            cache_read: None,
        }
    }

    #[test]
    fn records_carry_planned_and_actual_with_provenance() {
        let t = tempfile::tempdir().unwrap();
        write(&t.path().join("r1.json"), &rec("r1")).unwrap();
        let r = set_run_cost(
            t.path(),
            "r1",
            Some(fig(1000, Provenance::Estimated)),
            None,
            None,
        )
        .unwrap();
        assert_eq!(
            r.planned.as_ref().unwrap().provenance,
            Provenance::Estimated
        );
        assert!(r.actual.is_none());
        let r = set_run_cost(
            t.path(),
            "r1",
            None,
            Some(fig(900, Provenance::Reported)),
            None,
        )
        .unwrap();
        assert_eq!(
            (r.planned.unwrap().tokens, r.actual.unwrap().tokens),
            (Some(1000), Some(900))
        );
        let raw = fs::read_to_string(t.path().join("r1.json")).unwrap();
        assert!(raw.contains("\"provenance\": \"reported\""));
    }

    #[test]
    fn old_records_without_cost_still_load_and_stay_clean() {
        let t = tempfile::tempdir().unwrap();
        write(&t.path().join("r1.json"), &rec("r1")).unwrap();
        let raw = fs::read_to_string(t.path().join("r1.json")).unwrap();
        assert!(!raw.contains("planned") && !raw.contains("actual"));
        assert!(serde_json::from_str::<RunRecord>(&raw).is_ok());
    }

    #[test]
    fn bad_figures_and_ids_are_refused_and_nothing_is_written() {
        let t = tempfile::tempdir().unwrap();
        write(&t.path().join("r1.json"), &rec("r1")).unwrap();
        let empty = CostFigure {
            tokens: None,
            minutes: None,
            cost: None,
            provenance: Provenance::Reported,
            input: None,
            output: None,
            cache_creation: None,
            cache_read: None,
        };
        let neg = CostFigure {
            tokens: None,
            minutes: Some(-1.0),
            cost: None,
            provenance: Provenance::Reported,
            input: None,
            output: None,
            cache_creation: None,
            cache_read: None,
        };
        let nan = CostFigure {
            tokens: None,
            minutes: None,
            cost: Some(f64::NAN),
            provenance: Provenance::Reported,
            input: None,
            output: None,
            cache_creation: None,
            cache_read: None,
        };
        for bad in [empty, neg, nan] {
            assert!(set_run_cost(t.path(), "r1", Some(bad), None, None).is_err());
        }
        assert!(set_run_cost(
            t.path(),
            "../r1",
            Some(fig(1, Provenance::Reported)),
            None,
            None
        )
        .is_err());
        assert!(set_run_cost(
            t.path(),
            "missing",
            Some(fig(1, Provenance::Reported)),
            None,
            None
        )
        .is_err());
        assert!(set_run_cost(t.path(), "r1", None, None, None)
            .unwrap()
            .planned
            .is_none());
    }

    #[test]
    fn the_price_table_is_stored_with_the_record_once_and_not_replaced() {
        let t = tempfile::tempdir().unwrap();
        write(&t.path().join("r1.json"), &rec("r1")).unwrap();
        let v1 = PriceTable {
            version: 1,
            per_million_tokens: 10.0,
            per_hour: 60.0,
            updated: "d".into(),
            ..Default::default()
        };
        let v2 = PriceTable {
            version: 2,
            ..v1.clone()
        };
        let r = set_run_cost(
            t.path(),
            "r1",
            Some(fig(1, Provenance::Estimated)),
            None,
            Some(&v1),
        )
        .unwrap();
        assert_eq!(r.price_table.as_ref().map(|p| p.version), Some(1));
        let r = set_run_cost(
            t.path(),
            "r1",
            None,
            Some(fig(2, Provenance::Reported)),
            Some(&v2),
        )
        .unwrap();
        assert_eq!(
            r.price_table.map(|p| p.version),
            Some(1),
            "the record keeps the version its figures were first saved under"
        );
        assert!(set_run_cost(t.path(), "r1", None, None, Some(&v2))
            .unwrap()
            .price_table
            .is_some());
    }

    #[test]
    fn a_figure_without_an_amount_does_not_stamp_the_price_table_on_the_record() {
        let t = tempfile::tempdir().unwrap();
        write(&t.path().join("r1.json"), &rec("r1")).unwrap();
        let v1 = PriceTable {
            version: 1,
            per_million_tokens: 10.0,
            per_hour: 60.0,
            updated: "d".into(),
            ..Default::default()
        };
        let tokens_only = CostFigure {
            tokens: Some(500),
            minutes: Some(3.0),
            cost: None,
            provenance: Provenance::Measured,
            input: None,
            output: None,
            cache_creation: None,
            cache_read: None,
        };
        let r = set_run_cost(t.path(), "r1", None, Some(tokens_only), Some(&v1)).unwrap();
        assert!(
            r.price_table.is_none(),
            "tokens and minutes are usage; no price table is kept for them"
        );
        assert_eq!(r.actual.as_ref().and_then(|f| f.tokens), Some(500));
        // the first figure that does carry an amount stamps it, once
        let r = set_run_cost(
            t.path(),
            "r1",
            Some(fig(1, Provenance::Estimated)),
            None,
            Some(&v1),
        )
        .unwrap();
        assert_eq!(r.price_table.map(|p| p.version), Some(1));
    }

    #[test]
    fn clearing_removes_cost_from_every_record_and_counts_them() {
        let t = tempfile::tempdir().unwrap();
        for id in ["a", "b", "c"] {
            write(&t.path().join(format!("{id}.json")), &rec(id)).unwrap();
        }
        set_run_cost(
            t.path(),
            "a",
            Some(fig(1, Provenance::Estimated)),
            Some(fig(2, Provenance::Reported)),
            None,
        )
        .unwrap();
        set_run_cost(
            t.path(),
            "b",
            None,
            Some(fig(3, Provenance::Measured)),
            None,
        )
        .unwrap();
        assert_eq!(clear_run_costs(t.path()).unwrap(), 2);
        assert_eq!(clear_run_costs(t.path()).unwrap(), 0);
        let a: RunRecord =
            serde_json::from_str(&fs::read_to_string(t.path().join("a.json")).unwrap()).unwrap();
        assert!(a.planned.is_none() && a.actual.is_none());
        assert_eq!(clear_run_costs(&t.path().join("nope")).unwrap(), 0);
    }

    #[test]
    fn clearing_removes_dollar_limits_from_the_record_and_its_hand_off_but_keeps_time_limits() {
        let t = tempfile::tempdir().unwrap();
        let mut r = rec("a");
        r.limits = Limits {
            per_item_minutes: Some(30),
            per_item_usd: Some(12.5),
            run_minutes: None,
            run_usd: Some(99.0),
            ..Limits::default()
        };
        write(&t.path().join("a.json"), &r).unwrap();
        fs::write(t.path().join("a.md"), render_handoff(&r, true)).unwrap();
        assert!(fs::read_to_string(t.path().join("a.md"))
            .unwrap()
            .contains("$99.00"));
        // a record with no money in it, and its hand-off, are not rewritten
        write(&t.path().join("b.json"), &rec("b")).unwrap();
        fs::write(t.path().join("b.md"), "untouched").unwrap();

        assert_eq!(clear_run_costs(t.path()).unwrap(), 1);
        let a: RunRecord =
            serde_json::from_str(&fs::read_to_string(t.path().join("a.json")).unwrap()).unwrap();
        assert_eq!(
            a.limits,
            Limits {
                per_item_minutes: Some(30),
                per_item_usd: None,
                run_minutes: None,
                run_usd: None,
                ..Limits::default()
            }
        );
        let md = fs::read_to_string(t.path().join("a.md")).unwrap();
        assert!(!md.contains('$') && !md.contains("dollar"), "{md}");
        assert!(md.contains("30 minutes"));
        assert_eq!(
            fs::read_to_string(t.path().join("b.md")).unwrap(),
            "untouched"
        );
        assert_eq!(clear_run_costs(t.path()).unwrap(), 0);
    }

    #[test]
    fn token_classes_round_trip_old_figures_load_and_clearing_drops_them() {
        let dir = tempfile::tempdir().unwrap();
        let mut f = fig(900, Provenance::Measured);
        f.input = Some(100);
        f.output = Some(200);
        f.cache_creation = Some(600);
        f.cache_read = Some(5000);
        let back: CostFigure = serde_json::from_str(&serde_json::to_string(&f).unwrap()).unwrap();
        assert_eq!(back, f);
        // a figure saved before the classes existed has none of the keys, and a figure without them writes none
        let old: CostFigure = serde_json::from_str(
            r#"{"tokens":5,"minutes":null,"cost":null,"provenance":"reported"}"#,
        )
        .unwrap();
        assert_eq!(
            (old.input, old.output, old.cache_creation, old.cache_read),
            (None, None, None, None)
        );
        assert!(!serde_json::to_string(&old).unwrap().contains("cacheRead"));
        // stored on a record, then cleared with the rest of the cost figures
        fs::write(
            dir.path().join("r1.json"),
            serde_json::to_string(&rec("r1")).unwrap(),
        )
        .unwrap();
        let r = set_run_cost(dir.path(), "r1", None, Some(f), None).unwrap();
        assert_eq!(r.actual.as_ref().and_then(|a| a.cache_read), Some(5000));
        assert_eq!(clear_run_costs(dir.path()).unwrap(), 1);
        let text = fs::read_to_string(dir.path().join("r1.json")).unwrap();
        assert!(!text.contains("cacheRead") && !text.contains("cacheCreation"));
    }
}
