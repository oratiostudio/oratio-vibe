use super::*;
use std::process::Command;

fn nothing(_: &str) -> bool {
    false
}

fn only_git(name: &str) -> bool {
    name == "git"
}

fn machine<'a>(on_path: &'a dyn Fn(&str) -> bool, apps: &[&Path]) -> Machine<'a> {
    Machine {
        on_path,
        app_dirs: apps.iter().map(|p| p.to_path_buf()).collect(),
    }
}

fn put(root: &Path, rel: &str, text: &str) {
    let f = root.join(rel);
    fs::create_dir_all(f.parent().unwrap()).unwrap();
    fs::write(f, text).unwrap();
}

fn git(dir: &Path, args: &[&str]) {
    let ok = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args([
            "-c",
            "user.name=Example Person",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .output()
        .unwrap()
        .status
        .success();
    assert!(ok, "git {args:?}");
}

fn commit(dir: &Path, email: &str, message: &str) {
    git(dir, &["add", "-A"]);
    let email = format!("user.email={email}");
    git(dir, &["-c", &email, "commit", "-qm", message]);
}

const SECRETS: &str = r#"{
  "mcpServers": {
    "painter": { "command": "/nowhere/SECRET-DIR/painter-server", "args": ["--key", "SECRET-ARG"],
      "env": { "API_KEY": "SECRET-ENV" }, "headers": { "Authorization": "Bearer SECRET-HEADER" },
      "url": "https://SECRET-HOST.example/SECRET-PATH" },
    "remote": { "type": "http", "url": "https://SECRET-URL.example" },
    "spaced": { "command": "painter --token SECRET-INLINE" }
  },
  "other": "SECRET-TOP"
}"#;

#[test]
fn nothing_but_server_names_leaves_the_mcp_file() {
    let t = tempfile::tempdir().unwrap();
    put(t.path(), ".mcp.json", SECRETS);
    let mut warnings = vec![];
    let (tools, _) = tools_and_folders(t.path(), &machine(&nothing, &[]), &mut warnings);
    let names: Vec<_> = tools.iter().map(|t| (t.name.as_str(), t.status)).collect();
    assert_eq!(
        names,
        [
            // Windows does not count a path without a drive as absolute, so it cannot be told there
            (
                "painter",
                if cfg!(windows) {
                    Availability::Unknown
                } else {
                    Availability::Missing
                }
            ),
            ("remote", Availability::Unknown),
            ("spaced", Availability::Unknown),
        ]
    );
    let p = Project {
        path: t.path().display().to_string(),
        ..Project::default()
    };
    let activity = activity::read(&p, false, None);
    let out = serde_json::to_string(&build(&p, &activity, &machine(&nothing, &[]))).unwrap();
    assert!(out.contains("painter"), "{out}");
    assert!(!out.contains("SECRET"), "{out}");
}

#[test]
fn a_parse_error_never_quotes_the_file() {
    let t = tempfile::tempdir().unwrap();
    for bad in [
        r#"{"mcpServers": {"a": "SECRET-VALUE"}}"#,
        r#"{"mcpServers": {"a": {"command": ["SECRET-VALUE"]}}}"#,
        r#"{"mcpServers": "SECRET-VALUE"}"#,
        r#"{"mcpServers": {"a": {"env": "SECRET-VALUE""#,
    ] {
        put(t.path(), ".mcp.json", bad);
        let mut warnings = vec![];
        assert!(mcp_servers(t.path(), &mut warnings).is_empty());
        assert_eq!(
            warnings,
            [".mcp.json was not read: it is not in the expected form."]
        );
    }
}

#[test]
fn an_oversized_or_escaping_mcp_file_is_refused() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path().join("repo");
    let body = r#"{"mcpServers": {"a": {"command": "git"}}}"#;
    let big = format!("{body}{}", " ".repeat(MAX_MCP_BYTES as usize));
    put(&root, ".mcp.json", &big);
    let mut warnings = vec![];
    assert!(mcp_servers(&root, &mut warnings).is_empty());
    assert!(warnings[0].contains("larger"));
    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        put(t.path(), "outside.json", body);
        fs::remove_file(root.join(".mcp.json")).unwrap();
        symlink(t.path().join("outside.json"), root.join(".mcp.json")).unwrap();
        warnings.clear();
        assert!(mcp_servers(&root, &mut warnings).is_empty());
        assert!(warnings[0].contains("outside the repository"));
        // a link that stays inside is read
        put(&root, "config/mcp.json", body);
        fs::remove_file(root.join(".mcp.json")).unwrap();
        symlink(root.join("config/mcp.json"), root.join(".mcp.json")).unwrap();
        warnings.clear();
        assert_eq!(mcp_servers(&root, &mut warnings).len(), 1);
        assert!(warnings.is_empty());
    }
}

#[test]
fn missing_is_said_only_when_it_can_be_told() {
    let t = tempfile::tempdir().unwrap();
    put(t.path(), "bin/server", "x");
    let m = machine(&only_git, &[]);
    let at = |c: Option<&str>| command_status(t.path(), c, &m);
    assert_eq!(at(Some("git")), Availability::Found);
    assert_eq!(at(Some("painter-server")), Availability::Missing);
    assert_eq!(at(Some("./bin/server")), Availability::Found);
    let gone = t.path().join("nowhere").display().to_string();
    assert_eq!(at(Some(&gone)), Availability::Missing);
    for unsure in [
        None,
        Some("npx"),
        Some("uvx"),
        Some("${HOME}/server"),
        Some("~/server"),
        Some("bin/other"),
        Some(&*format!("{gone} at all")),
        Some("//server.example/share/tool"),
        Some("\\/server.example/share/tool"),
        Some("/\\server.example/share/tool"),
        Some(r"\\server.example\share\tool"),
    ] {
        assert_eq!(at(unsure), Availability::Unknown, "{unsure:?}");
    }
}

#[test]
fn apps_are_looked_for_as_bundles() {
    let t = tempfile::tempdir().unwrap();
    for d in ["Blender.app", "Suite/Painter 2030.app"] {
        fs::create_dir_all(t.path().join(d)).unwrap();
    }
    let m = machine(&nothing, &[t.path()]);
    assert_eq!(app_status("blender", &m), Availability::Found);
    assert_eq!(app_status("Blender.app", &m), Availability::Found);
    assert_eq!(app_status("Painter 2030", &m), Availability::Found);
    assert_eq!(app_status("Painter", &m), Availability::Unknown);
    assert_eq!(app_status("Sculptor", &m), Availability::Missing);
    // nowhere to look, as on a computer without app bundles
    assert_eq!(
        app_status("Sculptor", &machine(&nothing, &[])),
        Availability::Unknown
    );
}

#[test]
fn bad_tool_entries_are_ignored_with_a_warning_and_the_rest_of_the_file_still_works() {
    let text = r#"
schema = 1
visibility = "public"

[[tools]]
name = "blender"
kind = "app"
makes = "3D models"
folder = "./assets/models/"
branches = ["art/*"]
colour = "red"

[[tools]]
name = "up"
kind = "app"
folder = "../elsewhere"

[[tools]]
name = "rooted"
kind = "app"
folder = "/etc"

[[tools]]
name = "../x"
kind = "app"

[[tools]]
name = "thing"
kind = "website"

[[tools]]
name = "blender"
kind = "mcp"

[[tools]]
name = "all"
kind = "app"
folder = "."
"#;
    let t = tempfile::tempdir().unwrap();
    put(t.path(), manifest::MANIFEST_PATH, text);
    assert!(matches!(
        manifest::read(t.path()),
        manifest::ManifestState::Valid(_)
    ));
    let mut warnings = vec![];
    let tools = declared_tools(t.path(), &mut warnings);
    assert_eq!(
        tools,
        [Declared {
            name: "blender".into(),
            kind: ToolKind::App,
            makes: Some("3D models".into()),
            folder: Some("assets/models".into()),
            branches: vec!["art/*".into()],
        }]
    );
    assert_eq!(warnings.len(), 7, "{warnings:?}");
    put(t.path(), manifest::MANIFEST_PATH, "schema = 1\ntools = 3\n");
    warnings.clear();
    assert!(declared_tools(t.path(), &mut warnings).is_empty());
    assert_eq!(warnings.len(), 1);
}

#[test]
fn branch_patterns() {
    assert!(matches("art/*", "art/trees") && matches("*textures*", "terrain-textures-2"));
    assert!(matches("main", "main") && matches("a*b*c", "a-b-c"));
    assert!(!matches("art/*", "heart/x") && !matches("main", "maintenance"));
    assert!(!matches("a*b*c", "acb") && !matches("*-x", "x"));
}

fn now() -> i64 {
    let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    since.unwrap().as_secs() as i64
}

#[test]
fn a_cited_number_alone_does_not_say_a_commit_merged_a_pull_request() {
    let history = "aaa 90000 See (#4)\nbbb 100 Models (#4)\nccc 100 Merge pull request #5 from x/y";
    assert_eq!(landed(history, 4, 100), Some("bbb"));
    assert_eq!(landed(history, 5, 160), Some("ccc"));
    assert_eq!(landed(history, 4, 500_000), None);
}

#[test]
fn shared_commits_are_counted_once_and_a_message_cannot_name_files() {
    let t = tempfile::tempdir().unwrap();
    let r = t.path();
    git(r, &["init", "-q", "-b", "main"]);
    put(r, "a", "x");
    commit(r, "one@example.com", "start");
    git(r, &["checkout", "-qb", "first"]);
    put(r, "b", "x");
    commit(r, "one@example.com", "one\u{1f}assets/models/invented.glb");
    git(r, &["checkout", "-qb", "second"]);
    put(r, "c", "x");
    commit(r, "one@example.com", "two");

    assert_eq!(commits(r, "10", "main..first")[0].files, ["b"]);
    let branch = |name: &str| crate::model::Branch {
        name: name.into(),
        is_default: false,
        current: false,
        ahead: 1,
        behind: 0,
        last_commit_ts: 1,
        last_subject: String::new(),
        status: "active".into(),
        pr: None,
        worktree: None,
    };
    let p = Project {
        path: r.display().to_string(),
        git: true,
        default_branch: Some("main".into()),
        branches: vec![branch("first"), branch("second")],
        ..Project::default()
    };
    let out = build(
        &p,
        &activity::read(&p, false, None),
        &machine(&nothing, &[]),
    );
    let read: u32 = out
        .targets
        .iter()
        .flat_map(|t| &t.work)
        .map(|w| w.commits)
        .sum();
    assert_eq!((read, out.who[0].commits), (3, 2));
}

#[test]
fn links_come_from_history_and_the_project_files() {
    let t = tempfile::tempdir().unwrap();
    let r = t.path();
    git(r, &["init", "-q", "-b", "main"]);
    put(r, "README.md", "x");
    put(r, "assets/models/a.glb", "x");
    put(
        r,
        manifest::MANIFEST_PATH,
        "schema = 1\n[[tools]]\nname = \"painter\"\nkind = \"mcp\"\nfolder = \"assets/textures\"\nbranches = [\"*textures\"]\n\
         [[tools]]\nname = \"modeller\"\nkind = \"mcp\"\nfolder = \"assets/models\"\n",
    );
    put(
        r,
        ".mcp.json",
        r#"{"mcpServers": {"painter": {"command": "painter-server"}}}"#,
    );
    commit(r, "one@example.com", "start");
    git(r, &["checkout", "-qb", "terrain-textures"]);
    put(r, "assets/textures/b.png", "x");
    commit(r, "two@example.com", "paint");
    put(r, "src.rs", "x");
    commit(
        r,
        "two@example.com",
        "code\n\nCo-Authored-By: Claude <noreply@anthropic.com>",
    );
    git(r, &["checkout", "-q", "main"]);
    put(r, "assets/models/c.glb", "x");
    commit(r, "one@example.com", "models (#4)");
    // not tracked, so not counted
    put(r, "assets/models/draft.glb", "x");

    let branch = crate::model::Branch {
        name: "terrain-textures".into(),
        is_default: false,
        current: false,
        ahead: 2,
        behind: 1,
        last_commit_ts: 1,
        last_subject: String::new(),
        status: "active".into(),
        pr: None,
        worktree: None,
    };
    let p = Project {
        path: r.display().to_string(),
        git: true,
        default_branch: Some("main".into()),
        branches: vec![branch],
        ..Project::default()
    };
    let mut a = activity::read(&p, false, None);
    a.pulls.push(activity::PullRecord {
        number: 4,
        title: "Models".into(),
        branch: "models".into(),
        url: "https://github.com/example/project/pull/4".into(),
        state: PullState::Merged,
        commits: 1,
        commits_read: true,
        merged_at: Some(now()),
        lead_time_secs: None,
        agents: vec![],
        conflict: false,
    });
    let out = build(&p, &a, &machine(&nothing, &[]));

    assert_eq!(out.tools[0].status, Availability::Missing);
    // declared, not in .mcp.json: it may be set up elsewhere
    assert_eq!(out.tools[1].status, Availability::Unknown);
    let counts: Vec<_> = out
        .folders
        .iter()
        .map(|f| (f.path.as_str(), f.files))
        .collect();
    assert_eq!(
        counts,
        [("assets/textures", Some(0)), ("assets/models", Some(2))]
    );

    let [open, merged] = &out.targets[..] else {
        panic!("{:?}", out.targets)
    };
    assert_eq!(
        (open.state, &open.needs[..], &open.folders[..]),
        ("branch", &[0][..], &[0][..])
    );
    let agent = |w: &Work| out.who[w.who].agent;
    let claude = open
        .work
        .iter()
        .find(|w| agent(w) == Some(Agent::Claude))
        .unwrap();
    assert!(claude.commits == 1 && claude.folders.is_empty() && claude.other);
    let author = open.work.iter().find(|w| agent(w).is_none()).unwrap();
    assert!(author.commits == 1 && author.folders == [0] && !author.other);
    assert_eq!(merged.pr, Some(4));
    assert_eq!(merged.folders, [1]);
    assert_eq!(merged.work.len(), 1);
    // authors are numbered, never named
    let json = serde_json::to_string(&out).unwrap();
    assert!(
        !json.contains("example.com") && !json.contains("Example Person"),
        "{json}"
    );
}

#[test]
fn an_empty_project_has_nothing_to_show() {
    let t = tempfile::tempdir().unwrap();
    let p = Project {
        path: t.path().display().to_string(),
        ..Project::default()
    };
    let out = build(
        &p,
        &activity::read(&p, false, None),
        &machine(&nothing, &[]),
    );
    assert!(out.tools.is_empty() && out.targets.is_empty() && out.warnings.is_empty());
}

fn kits(root: &Path) -> Vec<(&'static str, String)> {
    language_toolkits(root)
        .into_iter()
        .map(|k| (k.program, k.file))
        .collect()
}

fn expected(list: &[(&'static str, &str)]) -> Vec<(&'static str, String)> {
    list.iter().map(|(p, f)| (*p, f.to_string())).collect()
}

#[test]
fn languages_are_told_from_files_at_the_root_and_one_folder_down() {
    let t = tempfile::tempdir().unwrap();
    let r = t.path();
    assert!(language_toolkits(r).is_empty());
    for f in [
        "Cargo.toml",
        "app/Cargo.toml",
        "app/package.json",
        "app/yarn.lock",
        "api/pyproject.toml",
        "api/uv.lock",
        "cli/go.mod",
        "old/requirements.txt",
    ] {
        put(r, f, "not read");
    }
    assert_eq!(
        kits(r),
        expected(&[
            ("cargo", "Cargo.toml"),
            ("python3", "api/pyproject.toml"),
            ("uv", "api/uv.lock"),
            ("node", "app/package.json"),
            ("yarn", "app/yarn.lock"),
            ("go", "cli/go.mod"),
        ])
    );
}

#[test]
fn each_lockfile_names_its_package_manager() {
    for (lock, manager) in [
        ("pnpm-lock.yaml", "pnpm"),
        ("yarn.lock", "yarn"),
        ("bun.lock", "bun"),
        ("bun.lockb", "bun"),
        ("package-lock.json", "npm"),
    ] {
        let t = tempfile::tempdir().unwrap();
        put(t.path(), lock, "x");
        // a lockfile alone is not a project
        assert!(language_toolkits(t.path()).is_empty());
        put(t.path(), "package.json", "x");
        assert_eq!(
            kits(t.path()),
            expected(&[("node", "package.json"), (manager, lock)])
        );
    }
}

#[test]
fn a_root_lockfile_covers_subfolders_without_their_own() {
    let t = tempfile::tempdir().unwrap();
    let r = t.path();
    put(r, "pnpm-lock.yaml", "x");
    put(r, "uv.lock", "x");
    put(r, "web/package.json", "x");
    put(r, "tools/requirements.txt", "x");
    assert_eq!(
        kits(r),
        expected(&[
            ("python3", "tools/requirements.txt"),
            ("uv", "uv.lock"),
            ("node", "web/package.json"),
            ("pnpm", "pnpm-lock.yaml"),
        ])
    );
    // its own lockfile wins over the root's
    put(r, "web/package-lock.json", "x");
    assert!(kits(r).contains(&("npm", "web/package-lock.json".into())));
    assert!(!kits(r).iter().any(|k| k.0 == "pnpm"));
}

#[test]
fn other_folders_are_not_searched() {
    let t = tempfile::tempdir().unwrap();
    let r = t.path().join("repo");
    for d in [
        ".hidden",
        "node_modules",
        "target",
        "vendor",
        "dist",
        "build",
        "a/b",
    ] {
        put(&r, &format!("{d}/Cargo.toml"), "x");
    }
    // a folder of that name is not the file
    fs::create_dir_all(r.join("go.mod")).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        put(t.path(), "outside/package.json", "x");
        symlink(t.path().join("outside"), r.join("linked")).unwrap();
        symlink(
            t.path().join("outside/package.json"),
            r.join("package.json"),
        )
        .unwrap();
    }
    assert_eq!(kits(&r), []);
}

#[test]
fn only_so_many_subfolders_are_checked() {
    let t = tempfile::tempdir().unwrap();
    for i in 0..MAX_SUBFOLDERS {
        fs::create_dir(t.path().join(format!("a{i:04}"))).unwrap();
    }
    put(t.path(), "zzz/go.mod", "x");
    put(t.path(), "Cargo.toml", "x");
    assert_eq!(kits(t.path()), expected(&[("cargo", "Cargo.toml")]));
}

#[test]
fn a_language_tool_is_found_or_unknown_and_never_listed_twice() {
    let t = tempfile::tempdir().unwrap();
    let r = t.path();
    for f in ["Cargo.toml", "package.json", "go.mod", "requirements.txt"] {
        put(r, f, "x");
    }
    put(
        r,
        manifest::MANIFEST_PATH,
        "schema = 1\n[[tools]]\nname = \"Cargo\"\nkind = \"app\"\nbranches = [\"rust/*\"]\n",
    );
    put(r, ".mcp.json", r#"{"mcpServers": {"node": {}}}"#);
    let only_go = |name: &str| name == "go";
    let mut warnings = vec![];
    let (tools, _) = tools_and_folders(r, &machine(&only_go, &[]), &mut warnings);
    let got: Vec<_> = tools
        .iter()
        .map(|t| (t.name.as_str(), t.kind, t.status, t.detected, t.declared))
        .collect();
    use Availability::{Found, Unknown};
    assert_eq!(
        got,
        [
            ("Cargo", ToolKind::App, Unknown, false, true),
            ("node", ToolKind::Mcp, Unknown, true, false),
            ("python3", ToolKind::Language, Unknown, false, false),
            ("go", ToolKind::Language, Found, false, false),
        ]
    );
    assert_eq!(tools[0].branches, ["rust/*"]);
    assert_eq!(
        (tools[3].language, tools[3].file.as_deref()),
        (Some("Go"), Some("go.mod"))
    );
}

#[test]
fn a_folder_name_is_used_as_it_is_on_disk() {
    let t = tempfile::tempdir().unwrap();
    let r = t.path().join("repo");
    put(&r, " web/go.mod", "x");
    assert_eq!(kits(&r), expected(&[("go", " web/go.mod")]));
    // Windows drops a trailing space, and needs a right to make links
    #[cfg(unix)]
    {
        put(t.path(), "outside/Cargo.toml", "x");
        put(&r, "x /notes.txt", "x");
        std::os::unix::fs::symlink(t.path().join("outside"), r.join("x")).unwrap();
        assert_eq!(kits(&r), expected(&[("go", " web/go.mod")]));
    }
}

#[test]
fn python_on_windows_may_go_by_other_names() {
    assert_eq!(program_names("python3", true), ["python3", "py", "python"]);
    assert_eq!(program_names("python3", false), ["python3"]);
    assert_eq!(program_names("cargo", true), ["cargo"]);
}

#[test]
fn a_store_alias_is_not_an_installed_python() {
    let apps = Path::new("Local/Microsoft/WindowsApps");
    assert!(store_alias("python", &apps.join("python.exe")));
    assert!(store_alias("python3", &apps.join("python3.exe")));
    assert!(!store_alias("py", &apps.join("py.exe")));
    assert!(!store_alias("winget", &apps.join("winget.exe")));
    assert!(!store_alias("python", Path::new("Python313/python.exe")));
}

#[test]
fn a_named_program_is_found_by_its_command_its_usual_name_or_as_a_server() {
    let on_path = |n: &str| n == "gh";
    let apps = tempfile::tempdir().unwrap();
    std::fs::create_dir(apps.path().join("Blender.app")).unwrap();
    std::fs::create_dir(apps.path().join("Visual Studio Code.app")).unwrap();
    let machine = Machine {
        on_path: &on_path,
        app_dirs: vec![apps.path().to_path_buf()],
    };
    let servers = vec![("files".to_string(), None)];
    let look = |n: &str| named_status(apps.path(), n, &servers, &machine);
    for n in ["gh", "GitHub CLI", "blender", "VS Code"] {
        assert_eq!(look(n), Availability::Found, "{n}");
    }
    assert_eq!(look("Files"), Availability::Unknown);
    // it cannot be told
    assert_eq!(look("docker"), Availability::Unknown);
}

#[test]
fn a_closing_optional_is_told_from_the_name() {
    for (s, name, optional) in [
        ("OBS Studio optional", "OBS Studio", true),
        ("gh (Optional)", "gh", true),
        ("gh, optional", "gh", true),
        ("optional", "optional", false),
        (" optional ", "optional", false),
        ("(optional)", "(optional)", false),
        ("nonoptional", "nonoptional", false),
        (
            "\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}",
            "\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}",
            false,
        ),
    ] {
        assert_eq!(optional_name(s), (name, optional), "{s}");
    }
}
