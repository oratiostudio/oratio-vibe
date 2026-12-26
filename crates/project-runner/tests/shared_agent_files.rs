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

/// The value of a top-level key in the block between the `---` lines at the start of an agent file.
fn header(text: &str, key: &str) -> Option<String> {
    let block = text.strip_prefix("---\n")?.split_once("\n---\n")?.0;
    let start = format!("{key}: ");
    let line = block.lines().find_map(|l| l.strip_prefix(&start))?;
    Some(line.trim().to_string())
}

#[test]
fn a_shared_agent_has_only_the_tools_the_spec_gives_it() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.claude/agents");
    let mut found: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .map(|f| f.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "md"))
        .map(|p| {
            // Windows checks files out with \r\n
            let text = std::fs::read_to_string(&p).unwrap().replace("\r\n", "\n");
            let get = |key| header(&text, key).unwrap_or_else(|| panic!("{p:?} has no {key}"));
            assert!(!get("description").is_empty(), "{p:?}");
            // a left-out list would mean every tool, and a mode or a hook would loosen what the list allows
            for key in ["permissionMode", "hooks", "mcpServers", "memory"] {
                let has = |l: &str| l.starts_with(&format!("{key}:"));
                assert!(!text.lines().any(has), "{p:?} has {key}");
            }
            (get("name"), get("model"), get("tools"))
        })
        .collect();
    found.sort();
    let want = [
        ("rust-reviewer", "sonnet", "Read, Grep, Glob"),
        ("test-runner", "haiku", "Bash, Read"),
    ];
    let want = want.map(|(a, b, c)| (a.to_string(), b.to_string(), c.to_string()));
    assert_eq!(
        found, want,
        "a new agent or tool is a change to docs/specs/claude-projects.md section 4"
    );
}
