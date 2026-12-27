//! The runner's job limits, read and changed from the app's Settings page (docs/specs/lead-runner.md, C5).
//!
//! Only the `limits` of a `runner.json` the owner already wrote are changed, on the owner's click: the file is never
//! created, so the app cannot turn the runner on or add a repository. What the runner itself would not accept is
//! neither changed nor written.

use project_runner::limits::Limits;
use project_runner::settings::{self, Off};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fs;
use std::io::Write;
use std::path::Path;

/// As `runner.json` writes them: dollars, not millionths.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JobLimits {
    pub tokens: u64,
    pub usd: f64,
    pub turns: u64,
    pub minutes: u64,
}

impl Default for JobLimits {
    fn default() -> Self {
        let d = Limits::default();
        JobLimits {
            tokens: d.tokens,
            usd: d.usd_micros as f64 / 1e6,
            turns: d.turns,
            minutes: d.minutes,
        }
    }
}

#[derive(Debug, PartialEq, Serialize)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum LimitsView {
    /// There is no `runner.json`.
    Missing { path: String },
    /// The runner does not accept the file, so it is off.
    Invalid { path: String },
    /// The app cannot change it, and why.
    ByHand { path: String, why: &'static str },
    Ok {
        path: String,
        enabled: bool,
        limits: JobLimits,
    },
}

/// The file's text and whether it turns the runner on, when the runner accepts it.
fn accepted(data_dir: &Path) -> Result<(Value, bool), Off> {
    let enabled = match settings::load(data_dir) {
        Ok(_) => true,
        // Told only after every other check has passed.
        Err(Off::Disabled) => false,
        Err(why) => return Err(why),
    };
    let text =
        fs::read_to_string(settings::settings_file(data_dir)).map_err(|_| Off::Unreadable)?;
    let value =
        serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|_| Off::Malformed)?;
    Ok((value, enabled))
}

fn limits_of(value: &Value) -> JobLimits {
    let d = JobLimits::default();
    let l = &value["limits"];
    JobLimits {
        tokens: l["tokens"].as_u64().unwrap_or(d.tokens),
        usd: l["usd"].as_f64().unwrap_or(d.usd),
        turns: l["turns"].as_u64().unwrap_or(d.turns),
        minutes: l["minutes"].as_u64().unwrap_or(d.minutes),
    }
}

/// Larger whole numbers are rounded on their way through the page.
const EXACT: u64 = (1 << 53) - 1;

pub fn read(data_dir: &Path) -> LimitsView {
    let file = settings::settings_file(data_dir);
    let path = file.display().to_string();
    let link = fs::symlink_metadata(&file).is_ok_and(|m| m.file_type().is_symlink());
    match accepted(data_dir) {
        Ok(_) if link => LimitsView::ByHand {
            path,
            why: "it is a link",
        },
        Ok((value, enabled)) => {
            let limits = limits_of(&value);
            if limits.tokens.max(limits.turns) > EXACT {
                return LimitsView::ByHand {
                    path,
                    why: "it holds a number too large to show exactly",
                };
            }
            LimitsView::Ok {
                path,
                enabled,
                limits,
            }
        }
        Err(Off::Missing) => LimitsView::Missing { path },
        Err(_) => LimitsView::Invalid { path },
    }
}

/// Change the limits. `seen` is what the owner was shown: a file whose limits changed since is left alone.
pub fn write(data_dir: &Path, seen: JobLimits, limits: JobLimits) -> Result<LimitsView, String> {
    let file = settings::settings_file(data_dir);
    let meta = fs::symlink_metadata(&file).map_err(|_| "There is no runner.json to change")?;
    if !meta.is_file() {
        return Err("runner.json is a link or not a file, so it was left as it is".into());
    }
    let (mut value, _) = accepted(data_dir)
        .map_err(|_| "The runner does not accept runner.json, so it was left as it is")?;
    if limits_of(&value) != seen {
        return Err(
            "The limits in runner.json changed since they were read. Read them again".into(),
        );
    }
    // JSON has no such number: it would be written as `null`, which means the default.
    if !limits.usd.is_finite() {
        return Err("A limit is out of range".into());
    }
    // Only what changed: a limit left to its default stays left to it.
    let new = json!(limits);
    let old = json!(seen);
    for key in ["tokens", "usd", "turns", "minutes"] {
        if new[key] != old[key] {
            value["limits"][key] = new[key].clone();
        }
    }
    let text = serde_json::to_string_pretty(&value).map_err(|e| e.to_string())? + "\n";

    // The runner itself checks the new file, in a folder of its own, before it takes the old one's place.
    let trial = data_dir.join(format!(".runner-limits-{}", std::process::id()));
    fs::create_dir(&trial).map_err(|e| e.to_string())?;
    let result = (|| {
        let new = settings::settings_file(&trial);
        let mut out = fs::File::create(&new).map_err(|e| e.to_string())?;
        out.set_permissions(meta.permissions())
            .and_then(|()| out.write_all(text.as_bytes()))
            .and_then(|()| out.sync_all())
            .map_err(|e| e.to_string())?;
        drop(out);
        accepted(&trial).map_err(|_| "A limit is out of range, or the file would be too large")?;
        fs::rename(&new, &file).map_err(|e| e.to_string())
    })();
    let _ = fs::remove_dir_all(&trial);
    result.map(|()| read(data_dir))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(text: &str) -> tempfile::TempDir {
        let d = tempfile::tempdir().unwrap();
        fs::write(settings::settings_file(d.path()), text).unwrap();
        d
    }

    fn text(d: &tempfile::TempDir) -> String {
        fs::read_to_string(settings::settings_file(d.path())).unwrap()
    }

    const NEW: JobLimits = JobLimits {
        tokens: 5,
        usd: 2.5,
        turns: 7,
        minutes: 30,
    };

    #[test]
    fn only_the_limits_change() {
        for enabled in [true, false] {
            let d = folder(&format!(
                r#"{{"enabled":{enabled},"repositories":["o/a"],"reviewers":{{"o/a":"x"}}}}"#
            ));
            let after = write(d.path(), JobLimits::default(), NEW).unwrap();
            assert!(
                matches!(after, LimitsView::Ok { limits, enabled: e, .. } if limits == NEW && e == enabled)
            );
            let v: Value = serde_json::from_str(&text(&d)).unwrap();
            assert_eq!(
                v,
                json!({"enabled": enabled, "repositories": ["o/a"], "reviewers": {"o/a": "x"}, "limits": NEW})
            );
            assert_eq!(fs::read_dir(d.path()).unwrap().count(), 1);
        }
    }

    #[test]
    fn untouched_limits_are_not_written() {
        let d = folder(r#"{"enabled":true}"#);
        let new = JobLimits {
            turns: 7,
            ..JobLimits::default()
        };
        write(d.path(), JobLimits::default(), new).unwrap();
        let v: Value = serde_json::from_str(&text(&d)).unwrap();
        assert_eq!(v["limits"], json!({"turns": 7}));
    }

    #[test]
    fn a_number_the_page_would_round_is_left_to_the_owner() {
        let d = folder(r#"{"enabled":true,"limits":{"tokens":9007199254740993}}"#);
        assert!(matches!(read(d.path()), LimitsView::ByHand { .. }));
    }

    #[test]
    fn a_missing_file_is_not_created() {
        let d = tempfile::tempdir().unwrap();
        assert!(matches!(read(d.path()), LimitsView::Missing { .. }));
        assert!(write(d.path(), JobLimits::default(), NEW).is_err());
        assert_eq!(fs::read_dir(d.path()).unwrap().count(), 0);
    }

    #[test]
    fn a_file_the_runner_rejects_is_left_alone() {
        // A repeated key would be dropped by a rewrite, which would turn the runner on.
        for bad in [
            "{",
            r#"{"enabled":false,"enabled":true}"#,
            r#"{"enabled":true,"extra":1}"#,
        ] {
            let d = folder(bad);
            assert!(
                matches!(read(d.path()), LimitsView::Invalid { .. }),
                "{bad}"
            );
            assert!(write(d.path(), JobLimits::default(), NEW).is_err(), "{bad}");
            assert_eq!(text(&d), bad);
        }
    }

    #[test]
    fn a_limit_out_of_range_is_refused() {
        let start = r#"{"enabled":true}"#;
        for bad in [
            JobLimits { tokens: 0, ..NEW },
            JobLimits { usd: 0.0, ..NEW },
            JobLimits {
                usd: f64::NAN,
                ..NEW
            },
            JobLimits { turns: 0, ..NEW },
            JobLimits {
                minutes: 10081,
                ..NEW
            },
        ] {
            let d = folder(start);
            assert!(
                write(d.path(), JobLimits::default(), bad).is_err(),
                "{bad:?}"
            );
            assert_eq!(text(&d), start);
            assert_eq!(fs::read_dir(d.path()).unwrap().count(), 1);
        }
    }

    #[test]
    fn a_change_made_since_the_read_is_kept() {
        let start = r#"{"enabled":true,"limits":{"turns":3}}"#;
        let d = folder(start);
        assert!(write(d.path(), JobLimits::default(), NEW).is_err());
        assert_eq!(text(&d), start);
    }

    #[cfg(unix)]
    #[test]
    fn a_link_is_not_followed() {
        let other = folder(r#"{"enabled":true}"#);
        let d = tempfile::tempdir().unwrap();
        std::os::unix::fs::symlink(
            settings::settings_file(other.path()),
            settings::settings_file(d.path()),
        )
        .unwrap();
        assert!(matches!(read(d.path()), LimitsView::ByHand { .. }));
        assert!(write(d.path(), JobLimits::default(), NEW).is_err());
        assert_eq!(text(&other), r#"{"enabled":true}"#);
    }
}
