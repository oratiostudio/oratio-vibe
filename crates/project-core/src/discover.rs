use crate::git;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Found {
    pub path: String,
    pub name: String,
    pub git: bool,
    pub github_dir: bool,
    /// Found only through a linked worktree that lives under the scanned root.
    pub via_worktree: bool,
}

const SKIP: &[&str] = &[
    "node_modules",
    "target",
    "dist",
    "build",
    "vendor",
    "__pycache__",
    "venv",
    "Library",
    "Pods",
];
const MAX_DEPTH: usize = 3;

fn norm(p: &Path) -> PathBuf {
    fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf())
}

fn name_of(p: &Path) -> String {
    p.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| p.to_string_lossy().into_owned())
}

/// Find every folder under `root` (depth 3) that has `.git` or `.github`.
/// A folder with either is a project and is not searched further.
pub fn discover(root: &str) -> Result<Vec<Found>, String> {
    let root_path = Path::new(root);
    if !root_path.is_dir() {
        return Err(format!("{root} is not a directory"));
    }
    let mut hits: Vec<PathBuf> = Vec::new();
    walk(root_path, 0, &mut hits);

    let mut seen: HashSet<PathBuf> = HashSet::new();
    let mut out = Vec::new();
    for dir in hits {
        let git_path = dir.join(".git");
        let mut project = norm(&dir);
        let mut via = false;
        // `.git` as a file means a linked worktree (or submodule): report its main repo instead.
        if git_path.is_file() {
            if let Ok(common) = git::run(
                &dir,
                &["rev-parse", "--path-format=absolute", "--git-common-dir"],
            ) {
                let common = PathBuf::from(common.trim());
                if common.file_name().map(|n| n == ".git").unwrap_or(false) {
                    if let Some(parent) = common.parent() {
                        project = norm(parent);
                        via = true;
                    }
                }
            }
        }
        if seen.insert(project.clone()) {
            out.push(Found {
                path: project.to_string_lossy().into_owned(),
                name: name_of(&project),
                git: project.join(".git").exists(),
                github_dir: project.join(".github").is_dir(),
                via_worktree: via,
            });
        }
    }
    out.sort_by_key(|f| f.name.to_lowercase());
    Ok(out)
}

fn walk(dir: &Path, depth: usize, hits: &mut Vec<PathBuf>) {
    if dir.join(".git").exists() || dir.join(".github").is_dir() {
        hits.push(dir.to_path_buf());
        return;
    }
    if depth >= MAX_DEPTH {
        return;
    }
    let Ok(rd) = fs::read_dir(dir) else { return };
    let mut kids: Vec<PathBuf> = rd
        .flatten()
        .filter(|e| {
            e.file_type()
                .map(|t| t.is_dir() && !t.is_symlink())
                .unwrap_or(false)
        })
        .map(|e| e.path())
        .collect();
    kids.sort();
    for k in kids {
        let n = name_of(&k);
        if n.starts_with('.') || SKIP.contains(&n.as_str()) {
            continue;
        }
        walk(&k, depth + 1, hits);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_git_and_github_only_folders() {
        let t = tempfile::tempdir().unwrap();
        let r = t.path();
        fs::create_dir_all(r.join("a/.git")).unwrap();
        fs::create_dir_all(r.join("b/.github")).unwrap();
        fs::create_dir_all(r.join("group/c/.git")).unwrap();
        fs::create_dir_all(r.join("a/inner/.git")).unwrap(); // inside a project: not searched
        fs::create_dir_all(r.join("node_modules/x/.git")).unwrap();
        fs::create_dir_all(r.join("plain")).unwrap();
        let f = discover(r.to_str().unwrap()).unwrap();
        let names: Vec<&str> = f.iter().map(|x| x.name.as_str()).collect();
        assert_eq!(names, vec!["a", "b", "c"]);
        assert!(f[0].git && !f[0].github_dir);
        assert!(!f[1].git && f[1].github_dir);
    }

    #[test]
    fn rejects_missing_root() {
        assert!(discover("/definitely/not/here").is_err());
    }
}
