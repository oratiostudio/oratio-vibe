//! Programmes: a named set of projects with an optional shared budget, kept in one local config file in the app's data
//! folder. The file is replaced whole on save and validated first. The budget is cost data: it is removed by "forget".

use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Programme {
    pub name: String,
    /// Project folders, as the scanner reports them.
    pub projects: Vec<String>,
    /// Optional shared budget in dollars.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub budget_usd: Option<f64>,
}

const MAX_PROGRAMMES: usize = 50;
const MAX_PROJECTS: usize = 200;

pub fn programmes_file(data_dir: &Path) -> PathBuf {
    data_dir.join("programmes.json")
}

/// All programmes; a missing or unreadable file is an empty list.
pub fn load(data_dir: &Path) -> Vec<Programme> {
    fs::read_to_string(programmes_file(data_dir))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

/// Check and tidy a list: whitespace in names is collapsed, names are not blank or duplicated (ignoring case), project paths
/// are not repeated or empty, and a budget is finite and zero or more (zero means no budget; negative or NaN is refused).
pub fn validate(list: Vec<Programme>) -> Result<Vec<Programme>, String> {
    if list.len() > MAX_PROGRAMMES {
        return Err(format!("at most {MAX_PROGRAMMES} programmes"));
    }
    let mut out: Vec<Programme> = Vec::new();
    for mut p in list {
        p.name = p.name.split_whitespace().collect::<Vec<_>>().join(" ");
        if p.name.is_empty()
            || p.name.chars().count() > 80
            || p.name.chars().any(|c| c.is_control())
        {
            return Err("a programme needs a name of 1 to 80 characters".into());
        }
        if out
            .iter()
            .any(|o| o.name.to_lowercase() == p.name.to_lowercase())
        {
            return Err(format!("two programmes are called \"{}\"", p.name));
        }
        let mut seen: Vec<String> = Vec::new();
        for path in p
            .projects
            .iter()
            .map(|x| x.trim().to_string())
            .filter(|x| !x.is_empty())
        {
            if path.chars().any(|c| c.is_control()) || path.len() > 1024 {
                return Err("a project path is not valid".into());
            }
            if !seen.contains(&path) {
                seen.push(path);
            }
        }
        if seen.len() > MAX_PROJECTS {
            return Err(format!("at most {MAX_PROJECTS} projects in a programme"));
        }
        p.projects = seen;
        match p.budget_usd {
            Some(b) if !b.is_finite() || b < 0.0 => {
                return Err("a budget must be zero or more".into())
            }
            Some(0.0) => p.budget_usd = None,
            _ => {}
        }
        out.push(p);
    }
    Ok(out)
}

/// Replace the whole list after validating it. Nothing is written when validation fails.
pub fn save(data_dir: &Path, list: Vec<Programme>) -> Result<Vec<Programme>, String> {
    let list = validate(list)?;
    fs::create_dir_all(data_dir).map_err(|e| e.to_string())?;
    let json = serde_json::to_string_pretty(&list).map_err(|e| e.to_string())?;
    fs::write(programmes_file(data_dir), json).map_err(|e| e.to_string())?;
    Ok(list)
}

/// Remove every shared budget and keep the groupings. Returns how many budgets were removed.
pub fn clear_budgets(data_dir: &Path) -> Result<u32, String> {
    let mut list = load(data_dir);
    let n = list.iter().filter(|p| p.budget_usd.is_some()).count() as u32;
    if n > 0 {
        for p in list.iter_mut() {
            p.budget_usd = None;
        }
        save(data_dir, list)?;
    }
    Ok(n)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn prog(name: &str, projects: &[&str], budget: Option<f64>) -> Programme {
        Programme {
            name: name.into(),
            projects: projects.iter().map(|s| s.to_string()).collect(),
            budget_usd: budget,
        }
    }

    #[test]
    fn saves_and_loads_a_tidied_list() {
        let t = tempfile::tempdir().unwrap();
        assert!(load(t.path()).is_empty());
        let saved = save(
            t.path(),
            vec![
                prog("  Platform  work ", &["/a", " /b ", "/a", ""], Some(500.0)),
                prog("Zero", &[], Some(0.0)),
            ],
        )
        .unwrap();
        assert_eq!(saved[0].name, "Platform work");
        assert_eq!(saved[0].projects, vec!["/a", "/b"]);
        assert_eq!(saved[1].budget_usd, None);
        assert_eq!(load(t.path()), saved);
    }

    #[test]
    fn bad_lists_are_refused_and_nothing_is_written() {
        let t = tempfile::tempdir().unwrap();
        for bad in [
            vec![prog("", &[], None)],
            vec![prog("A", &[], None), prog("a", &[], None)],
            vec![prog("A", &[], Some(-1.0))],
            vec![prog("A", &[], Some(f64::NAN))],
            vec![prog("A\u{7}B", &[], None)],
            vec![prog("A", &["/x\u{0}y"], None)],
        ] {
            assert!(save(t.path(), bad).is_err());
        }
        assert!(!programmes_file(t.path()).exists());
    }

    #[test]
    fn clearing_budgets_keeps_the_groupings() {
        let t = tempfile::tempdir().unwrap();
        save(
            t.path(),
            vec![prog("A", &["/a"], Some(10.0)), prog("B", &["/b"], None)],
        )
        .unwrap();
        assert_eq!(clear_budgets(t.path()).unwrap(), 1);
        assert_eq!(clear_budgets(t.path()).unwrap(), 0);
        let l = load(t.path());
        assert_eq!(
            (l.len(), l[0].projects.clone(), l[0].budget_usd),
            (2, vec!["/a".to_string()], None)
        );
    }
}
