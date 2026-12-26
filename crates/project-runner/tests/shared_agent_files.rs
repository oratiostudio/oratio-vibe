//! Which files under `.claude/` git takes: the agents and skills the repository shares, and nothing else.

use std::path::Path;
use std::process::Command;

fn ignored(path: &str) -> bool {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    // --no-index: the rules count, whatever is committed already; no personal ignore file
    let out = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["-c", "core.excludesFile="])
        .args(["check-ignore", "-q", "--no-index", path])
        .output()
        .unwrap();
    match out.status.code() {
        Some(0) => true,
        Some(1) => false,
        _ => panic!("{path}: {}", String::from_utf8_lossy(&out.stderr)),
    }
}

#[test]
fn only_shared_agents_and_skills_can_be_committed() {
    if !Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../.git")
        .exists()
    {
        return; // a source archive has no repository to ask
    }
    for path in [
        ".claude/agents/reviewer.md",
        ".claude/skills/next/SKILL.md",
        ".claude/skills/next/scripts/list.sh",
    ] {
        assert!(!ignored(path), "{path} must be shared");
    }
    for path in [
        ".claude/settings.local.json",
        ".claude/settings.json",
        ".claude/launch.json",
        ".claude/worktrees/one/README.md",
        "crates/project-core/.claude/settings.local.json",
        "crates/project-core/.claude/agents/reviewer.md",
    ] {
        assert!(ignored(path), "{path} must stay on this computer");
    }
}
