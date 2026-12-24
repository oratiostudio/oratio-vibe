//! What a workflow would hand to code the runner pushes (`docs/specs/lead-runner.md` section 7.2):
//! secrets, write permissions, self-hosted runners, and anything that cannot be told. Pure: the file
//! text comes in, findings come out. It reads the file strictly and, when unsure, reports exposure.

use yaml_rust2::parser::{Event, Parser};
use yaml_rust2::{Yaml, YamlLoader};

const MAX_BYTES: usize = 256 * 1024;
const MAX_DEPTH: usize = 32;

/// Events that the runner's push or pull request cannot set off. Every other event counts.
const NOT_TRIGGERED: &[&str] = &[
    "schedule",
    "workflow_dispatch",
    "repository_dispatch",
    "release",
    "workflow_call",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Why {
    Secret,
    WritePermission,
    /// No `permissions` and the repository's default could not be read as read-only.
    UnstatedPermission,
    /// A runner that is not one of GitHub's standard ones, or one that cannot be told.
    Runner,
    /// The job calls another workflow, which is not read.
    ReusableWorkflow,
    /// Something in the job cannot be understood.
    Unreadable,
}

impl std::fmt::Display for Why {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Why::Secret => "uses a secret",
            Why::WritePermission => "has a write permission",
            Why::UnstatedPermission => "states no permissions and the default is not known",
            Why::Runner => "may run on a self-hosted or unknown runner",
            Why::ReusableWorkflow => "calls a reusable workflow",
            Why::Unreadable => "cannot be understood",
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    /// The job's id in the file.
    pub job: String,
    pub why: Vec<Why>,
    /// A literally named environment, which may require an approval before the job starts.
    pub environment: Option<String>,
}

/// The file cannot be read as a workflow.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Unparsable;

fn load(text: &str) -> Result<Yaml, Unparsable> {
    if text.len() > MAX_BYTES {
        return Err(Unparsable);
    }
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    // Aliases can expand without bound and deep nesting can overflow the stack; refuse both first.
    let mut parser = Parser::new_from_str(text);
    let mut depth = 0usize;
    loop {
        match parser.next_token().map_err(|_| Unparsable)?.0 {
            Event::StreamEnd => break,
            Event::Alias(_) => return Err(Unparsable),
            Event::MappingStart(..) | Event::SequenceStart(..) => {
                depth += 1;
                if depth > MAX_DEPTH {
                    return Err(Unparsable);
                }
            }
            Event::MappingEnd | Event::SequenceEnd => depth = depth.saturating_sub(1),
            _ => {}
        }
    }
    let mut docs = YamlLoader::load_from_str(text).map_err(|_| Unparsable)?;
    match (docs.len(), docs.pop()) {
        (1, Some(doc @ Yaml::Hash(_))) => Ok(doc),
        _ => Err(Unparsable),
    }
}

fn field<'a>(node: &'a Yaml, key: &str) -> Option<&'a Yaml> {
    node.as_hash()?.get(&Yaml::String(key.to_string()))
}

/// Whether a `push` filter shows that a push to a `queue/` branch cannot start the workflow: branch
/// names written out, none of them a `queue/` one, or tag filters alone.
fn never_a_queue_branch(push: &Yaml) -> bool {
    if push.as_hash().is_none() {
        return false;
    }
    if let Some(branches) = field(push, "branches") {
        return branches.as_vec().is_some_and(|list| {
            list.iter().all(|b| {
                b.as_str().is_some_and(|b| {
                    !b.starts_with("queue/") && !b.contains(['*', '?', '[', '+', '!', '$'])
                })
            })
        });
    }
    field(push, "branches-ignore").is_none()
        && (field(push, "tags").is_some() || field(push, "tags-ignore").is_some())
}

fn triggered(doc: &Yaml) -> bool {
    let counts = |event: Option<&str>, filter: Option<&Yaml>| match event {
        Some("push") => !filter.is_some_and(never_a_queue_branch),
        Some(event) => !NOT_TRIGGERED.contains(&event),
        None => true,
    };
    match field(doc, "on") {
        Some(Yaml::String(event)) => counts(Some(event), None),
        Some(Yaml::Array(list)) => list.is_empty() || list.iter().any(|e| counts(e.as_str(), None)),
        Some(Yaml::Hash(map)) => {
            map.is_empty() || map.iter().any(|(e, f)| counts(e.as_str(), Some(f)))
        }
        _ => true,
    }
}

/// Whether an expression names the `secrets` context. `secrets.GITHUB_TOKEN` is left out: what it
/// can do is set by the job's permissions, which are checked on their own.
fn names_a_secret(expression: &str) -> bool {
    let lower = expression.to_ascii_lowercase();
    let word = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '-';
    lower.match_indices("secrets").any(|(at, m)| {
        let after = &lower[at + m.len()..];
        if lower[..at].ends_with(word) || after.starts_with(word) {
            return false;
        }
        !after
            .strip_prefix(".github_token")
            .is_some_and(|rest| !rest.starts_with(word))
    })
}

/// Looks through every key and value. An `if` is an expression even without `${{`.
fn has_secret(node: &Yaml, is_condition: bool) -> bool {
    match node {
        Yaml::String(s) if is_condition => names_a_secret(s),
        // Everything after the first `${{`: a `}}` inside quotes does not end an expression.
        Yaml::String(s) => s.find("${{").is_some_and(|at| names_a_secret(&s[at..])),
        Yaml::Array(list) => list.iter().any(|v| has_secret(v, is_condition)),
        Yaml::Hash(map) => map
            .iter()
            .any(|(k, v)| has_secret(k, false) || has_secret(v, k.as_str() == Some("if"))),
        _ => false,
    }
}

fn permissions(value: &Yaml) -> Option<Why> {
    match value {
        Yaml::String(s) if s == "read-all" => None,
        Yaml::String(s) if s == "write-all" => Some(Why::WritePermission),
        Yaml::Hash(map) => {
            let mut found = None;
            for v in map.values() {
                match v.as_str() {
                    Some("read" | "none") => {}
                    Some("write") => return Some(Why::WritePermission),
                    _ => found = Some(Why::Unreadable),
                }
            }
            found
        }
        _ => Some(Why::Unreadable),
    }
}

/// GitHub's standard hosted runners, by label. This assumes the owner has no self-hosted runner that
/// carries one of these labels: the label text is all a workflow file shows.
fn hosted(label: &str) -> bool {
    let Some((os, version)) = label.split_once('-') else {
        return false;
    };
    let (version, size) = version.split_once('-').unwrap_or((version, ""));
    let number = !version.is_empty() && version.bytes().all(|b| b.is_ascii_digit() || b == b'.');
    (version == "latest" || number)
        && match os {
            "ubuntu" | "windows" => matches!(size, "" | "arm"),
            "macos" => matches!(size, "" | "large" | "xlarge" | "intel"),
            _ => false,
        }
}

/// The values a `${{ matrix.name }}` label can take, if all of them are written out.
fn matrix_values<'a>(job: &'a Yaml, name: &str) -> Option<Vec<&'a str>> {
    let matrix = field(field(job, "strategy")?, "matrix")?;
    matrix.as_hash()?;
    let mut values = Vec::new();
    if let Some(list) = field(matrix, name) {
        for v in list.as_vec()? {
            values.push(v.as_str()?);
        }
    }
    if let Some(include) = field(matrix, "include") {
        for entry in include.as_vec()? {
            entry.as_hash()?;
            if let Some(v) = field(entry, name) {
                values.push(v.as_str()?);
            }
        }
    }
    (!values.is_empty()).then_some(values)
}

fn standard_runner(job: &Yaml) -> bool {
    let label = match field(job, "runs-on") {
        Some(Yaml::String(s)) => s.as_str(),
        Some(Yaml::Array(list)) => match list.as_slice() {
            [Yaml::String(s)] => s.as_str(),
            _ => return false,
        },
        _ => return false,
    };
    let matrix_name = label
        .strip_prefix("${{")
        .and_then(|l| l.strip_suffix("}}"))
        .and_then(|l| l.trim().strip_prefix("matrix."));
    match matrix_name {
        Some(name) => matrix_values(job, name).is_some_and(|v| v.iter().all(|l| hosted(l))),
        None => hosted(label),
    }
}

/// The jobs of one workflow that expose something to the runner's push or pull request.
/// `default_read_only` is whether the repository's default token permission is known to be read-only.
pub fn analyse(text: &str, default_read_only: bool) -> Result<Vec<Finding>, Unparsable> {
    let doc = load(text)?;
    if !triggered(&doc) {
        return Ok(Vec::new());
    }
    let jobs = field(&doc, "jobs")
        .and_then(Yaml::as_hash)
        .ok_or(Unparsable)?;
    // Everything outside `jobs` (such as `env`) reaches every job.
    let shared_secret = doc.as_hash().is_some_and(|map| {
        map.iter()
            .any(|(k, v)| k.as_str() != Some("jobs") && has_secret(v, false))
    });
    let mut findings = Vec::new();
    for (id, job) in jobs {
        let id = id.as_str().ok_or(Unparsable)?;
        let mut why = Vec::new();
        if shared_secret || has_secret(job, false) {
            why.push(Why::Secret);
        }
        match field(job, "permissions").or_else(|| field(&doc, "permissions")) {
            Some(p) => why.extend(permissions(p)),
            None if default_read_only => {}
            None => why.push(Why::UnstatedPermission),
        }
        if job.as_hash().is_none() {
            why.push(Why::Unreadable);
        } else if field(job, "uses").is_some() {
            why.push(Why::ReusableWorkflow);
            if field(job, "secrets").is_some() {
                why.push(Why::Secret);
            }
        } else if !standard_runner(job) {
            why.push(Why::Runner);
        }
        why.sort();
        why.dedup();
        if why.is_empty() {
            continue;
        }
        let environment = field(job, "environment")
            .and_then(|e| e.as_str().or_else(|| field(e, "name")?.as_str()))
            .map(str::to_string);
        findings.push(Finding {
            job: id.to_string(),
            why,
            environment,
        });
    }
    Ok(findings)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn why(text: &str) -> Vec<Why> {
        analyse(text, false)
            .unwrap()
            .into_iter()
            .flat_map(|f| f.why)
            .collect()
    }

    /// A pull request workflow with one job; `extra` is indented into the job.
    fn job(extra: &str) -> String {
        format!(
            "on: pull_request\npermissions:\n  contents: read\njobs:\n  a:\n    runs-on: ubuntu-latest\n{extra}"
        )
    }

    #[test]
    fn a_read_only_hosted_job_is_clean() {
        assert_eq!(why(&job("    steps:\n      - run: echo secrets\n")), []);
        for runs_on in [
            "ubuntu-22.04",
            "macos-latest-xlarge",
            "windows-11-arm",
            "[ubuntu-24.04-arm]",
        ] {
            let text = job("").replace("ubuntu-latest", runs_on);
            assert_eq!(why(&text), [], "{runs_on}");
        }
    }

    #[test]
    fn secrets_wherever_they_are_named() {
        for extra in [
            "    env:\n      K: ${{ secrets.API_KEY }}\n",
            "    steps:\n      - run: x ${{ toJSON(secrets) }}\n",
            "    steps:\n      - with:\n          t: ${{ SECRETS['A'] }}\n",
            "    steps:\n      - if: secrets.A != ''\n        run: x\n",
            "    steps:\n      - run: x ${{ format('}}', secrets.A) }}\n",
            "    steps:\n      - run: x ${{ secrets.GITHUB_TOKEN_2 }}\n",
        ] {
            assert_eq!(why(&job(extra)), [Why::Secret], "{extra}");
        }
        assert_eq!(
            why(&job("    env:\n      T: ${{ secrets.GITHUB_TOKEN }}\n")),
            []
        );
        let shared = format!("env:\n  K: ${{{{ secrets.K }}}}\n{}", job(""));
        assert_eq!(why(&shared), [Why::Secret]);
    }

    #[test]
    fn write_permissions_and_unstated_ones() {
        for p in [
            "write-all",
            "\n      checks: write",
            "\n      id-token: write",
        ] {
            let extra = format!("    permissions: {p}\n");
            assert_eq!(why(&job(&extra)), [Why::WritePermission], "{p}");
        }
        for p in ["${{ inputs.p }}", "", "\n      checks: maybe"] {
            let extra = format!("    permissions: {p}\n");
            assert_eq!(why(&job(&extra)), [Why::Unreadable], "{p}");
        }
        assert_eq!(why(&job("    permissions: {}\n")), []);
        assert_eq!(why(&job("    permissions: read-all\n")), []);
        let unstated = "on: push\njobs:\n  a:\n    runs-on: ubuntu-latest\n";
        assert_eq!(why(unstated), [Why::UnstatedPermission]);
        assert_eq!(analyse(unstated, true), Ok(Vec::new()));
    }

    #[test]
    fn runners() {
        for runs_on in [
            "self-hosted",
            "[self-hosted, linux]",
            "my-big-box",
            "ubuntu-latest-mine",
            "{ group: g }",
            "${{ inputs.runner }}",
            "${{ matrix.os }}",
        ] {
            let text = job("").replace("ubuntu-latest", runs_on);
            assert_eq!(why(&text), [Why::Runner], "{runs_on}");
        }
        let matrix = |values: &str| {
            job(&format!("    strategy:\n      matrix:\n        {values}\n"))
                .replace("runs-on: ubuntu-latest", "runs-on: ${{ matrix.os }}")
        };
        assert_eq!(why(&matrix("os: [ubuntu-latest, windows-latest]")), []);
        assert_eq!(why(&matrix("include: [{ os: macos-latest }]")), []);
        assert_eq!(
            why(&matrix("os: [ubuntu-latest, self-hosted]")),
            [Why::Runner]
        );
        assert_eq!(why(&matrix("os: ${{ fromJSON(x) }}")), [Why::Runner]);
    }

    #[test]
    fn reusable_workflows_are_not_read() {
        let text = "on: push\npermissions: {}\njobs:\n  a:\n    uses: o/r/.github/workflows/w.yml@main\n    secrets: inherit\n";
        assert_eq!(why(text), [Why::Secret, Why::ReusableWorkflow]);
    }

    #[test]
    fn which_triggers_count() {
        let with = |on: &str| format!("on: {on}\njobs:\n  a:\n    runs-on: self-hosted\n");
        for on in [
            "schedule",
            "[workflow_dispatch, release]",
            "{ push: { tags: ['v*'] } }",
            "{ push: { branches: [main] }, schedule: [] }",
        ] {
            assert_eq!(analyse(&with(on), true), Ok(Vec::new()), "{on}");
        }
        for on in [
            "push",
            "[pull_request]",
            "pull_request_target",
            "workflow_run",
            "{ push: }",
            "{ push: { paths: [src] } }",
            "{ push: { branches: ['**'] } }",
            "{ push: { branches: [queue/x] } }",
            "{ push: { branches-ignore: [main] } }",
            "{ pull_request: { branches: [main] } }",
        ] {
            assert_eq!(analyse(&with(on), true).unwrap().len(), 1, "{on}");
        }
    }

    #[test]
    fn a_named_environment_is_reported() {
        for env in ["environment: prod", "environment:\n      name: prod"] {
            let text = job(&format!(
                "    {env}\n    env:\n      K: ${{{{ secrets.K }}}}\n"
            ));
            let f = analyse(&text, false).unwrap();
            assert_eq!(f[0].environment.as_deref(), Some("prod"), "{env}");
        }
    }

    #[test]
    fn what_cannot_be_read_is_refused() {
        let deep = format!("on: push\njobs: {}{}", "[".repeat(100), "]".repeat(100));
        let big = format!("on: push\n#{}", "x".repeat(MAX_BYTES));
        for text in [
            "",
            "just text",
            "on: push\n",
            "on: push\njobs: []\n",
            "on: push\njobs: {}\n---\non: push\njobs: {}\n",
            "on: push\nx: &a 1\ny: *a\njobs: {}\n",
            "on: push\njobs:\n  a: {}\n  a: {}\n",
            ": : :",
            &deep,
            &big,
        ] {
            assert_eq!(analyse(text, true), Err(Unparsable), "{text:.60}");
        }
    }
}

#[cfg(test)]
mod example {
    /// `docs/examples/runner-test-repo` is what the owner copies for a first run: the check has to accept it.
    #[test]
    fn the_test_repositorys_workflow_hands_nothing_to_the_pushed_code() {
        let text =
            include_str!("../../../docs/examples/runner-test-repo/.github/workflows/test.yml");
        assert_eq!(super::analyse(text, false).unwrap().len(), 0);
    }

    #[test]
    fn its_items_can_be_approved() {
        let text = include_str!("../../../docs/examples/runner-test-repo/ROADMAP.md");
        assert_eq!(crate::approve::items("ROADMAP.md", text).len(), 3);
    }
}
