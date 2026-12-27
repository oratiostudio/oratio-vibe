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

const AGENT: [&str; 4] = ["name", "model", "tools", "description"];
const SKILL: [&str; 3] = ["name", "disallowed-tools", "description"];

/// The header values of an agent or skill file, in the order of `keys`. Every header line must be a plain `key: value` with one of
/// these keys, and each key is there once: Claude Code takes the last of two, a line may go on in the next one, and any other key could
/// allow more than the file seems to say.
fn header<const N: usize>(text: &str, keys: [&str; N]) -> Result<[String; N], String> {
    // Windows checks files out with \r\n
    let text = text.replace("\r\n", "\n");
    let block = text
        .strip_prefix("---\n")
        .and_then(|t| t.split_once("\n---\n"))
        .ok_or("no header")?
        .0;
    let mut values = [const { None::<String> }; N];
    for line in block.lines() {
        let (key, value) = line.split_once(": ").ok_or(format!("odd line {line:?}"))?;
        let at = keys.iter().position(|k| *k == key);
        let at = at.ok_or(format!("key {key:?} is not allowed"))?;
        if value.trim().is_empty() || values[at].replace(value.trim().to_string()).is_some() {
            return Err(format!("{key} is empty or there twice"));
        }
    }
    if values.iter().any(Option::is_none) {
        return Err("a key is missing".into());
    }
    Ok(values.map(Option::unwrap))
}

#[test]
fn a_shared_agent_has_only_the_tools_the_spec_gives_it() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.claude/agents");
    let mut found = vec![];
    for entry in std::fs::read_dir(dir).unwrap() {
        let entry = entry.unwrap();
        let path = entry.path();
        if entry.file_name() == ".DS_Store" {
            continue;
        }
        // Claude Code also loads agents from folders in here
        assert!(entry.file_type().unwrap().is_file(), "{path:?} is no file");
        let text = std::fs::read_to_string(&path).unwrap();
        let [name, model, tools, _] =
            header(&text, AGENT).unwrap_or_else(|e| panic!("{path:?}: {e}"));
        found.push([name, model, tools]);
    }
    found.sort();
    assert_eq!(
        found,
        [
            ["rust-reviewer", "sonnet", "Read, Grep, Glob"],
            ["test-runner", "haiku", "Bash, Read"],
        ],
        "a new agent or tool is a change to docs/specs/claude-projects.md section 4"
    );
}

#[test]
fn the_shared_skill_cannot_edit_and_runs_nothing_by_itself() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.claude/skills");
    let names = |dir: &Path| -> Vec<String> {
        let all = std::fs::read_dir(dir).unwrap();
        all.map(|e| e.unwrap().file_name().into_string().unwrap())
            .filter(|n| n != ".DS_Store")
            .collect()
    };
    let why = "a new skill or file is a change to docs/specs/claude-projects.md section 5";
    assert_eq!(names(&dir), ["vibe-next"], "{why}");
    assert_eq!(names(&dir.join("vibe-next")), ["SKILL.md"], "{why}");
    let text = std::fs::read_to_string(dir.join("vibe-next/SKILL.md")).unwrap();
    let [name, denied, _] = header(&text, SKILL).unwrap();
    assert_eq!(
        [name.as_str(), denied.as_str()],
        ["vibe-next", "Edit, Write, NotebookEdit"]
    );
    // Claude Code runs a command written as !`…` or in a ```! block before the model sees the text
    assert!(!text.contains("!`") && !text.contains("```!"));
    // these use GraphQL, which Claude Code's cloud refuses: the check for a clash would be skipped there
    assert!(!text.contains("gh pr ") && !text.contains("gh issue "));
}

#[test]
fn the_guide_installs_what_ci_installs_and_its_instructions_fit() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let read = |p: &str| {
        std::fs::read_to_string(root.join(p))
            .unwrap()
            .replace("\r\n", "\n")
    };
    let packages = |text: &str| -> Vec<String> {
        let list = text.split_once("apt-get install -y ").unwrap().1;
        let list = list.replace("\\\n", " ");
        let line = list.lines().next().unwrap();
        line.split_whitespace().map(str::to_string).collect()
    };
    let guide = read("docs/claude-project-guide.md");
    let ci = packages(&read(".github/workflows/ci.yml"));
    assert!(ci.len() > 5, "{ci:?}");
    assert_eq!(packages(&guide), ci);
    let paste = guide.split_once("```text\nThis project").unwrap().1;
    let paste = paste.split_once("\n```").unwrap().0;
    assert!(paste.chars().count() < 16_000, "Claude's limit");
}

#[test]
fn a_header_that_could_loosen_an_agent_is_refused() {
    let base = "name: a\ndescription: b\nmodel: haiku\ntools: Read";
    let read = |block: &str| header(&format!("---\n{block}\n---\nText\n"), AGENT);
    assert_eq!(read(base).unwrap(), ["a", "haiku", "Read", "b"]);
    assert!(header(
        &format!("---\r\n{}\r\n---\r\n", base.replace('\n', "\r\n")),
        AGENT
    )
    .is_ok());
    for more in [
        "tools: Bash",
        "  , Bash",
        "  - Bash",
        "permissionMode: bypassPermissions",
        "\"permissionMode\": bypassPermissions",
        "hooks : x",
        "hooks:",
        "skills: x",
        "allowed-tools: Bash",
    ] {
        assert!(read(&format!("{base}\n{more}")).is_err(), "{more}");
    }
    assert!(read("name: a\ndescription: b\nmodel: haiku").is_err());
    assert!(header("name: a", AGENT).is_err());
}
