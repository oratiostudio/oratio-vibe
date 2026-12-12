mod mcp;

use project_core::{discover, scan_project, Project, ScanOptions};
use std::sync::Mutex;

pub fn scan_all(root: &str, use_gh: bool) -> Result<Vec<Project>, String> {
    let found = discover(root)?;
    let queue = Mutex::new(found.iter().map(|f| f.path.clone()).enumerate().collect::<Vec<_>>());
    let out: Mutex<Vec<(usize, Project)>> = Mutex::new(vec![]);
    std::thread::scope(|s| {
        for _ in 0..6 {
            s.spawn(|| loop {
                let job = queue.lock().unwrap().pop();
                let Some((i, path)) = job else { break };
                if let Ok(p) = scan_project(&path, &ScanOptions { use_gh }) {
                    out.lock().unwrap().push((i, p));
                }
            });
        }
    });
    let mut v = out.into_inner().unwrap();
    v.sort_by_key(|x| x.0);
    Ok(v.into_iter().map(|x| x.1).collect())
}

fn default_root() -> String {
    if let Ok(r) = std::env::var("PROJECT_EXPLORER_ROOT") {
        return r;
    }
    let home = std::env::var("HOME").unwrap_or_default();
    let gh = format!("{home}/GitHub");
    if std::path::Path::new(&gh).is_dir() { gh } else { home }
}

fn usage() {
    eprintln!(
        "project-cli: read-only roadmap / in-flight / backlog snapshot

USAGE
  project-cli scan [ROOT] [--json] [--no-gh]   print a snapshot of every project under ROOT
  project-cli mcp  [ROOT] [--no-gh]            run an MCP server on stdio (for Claude)

ROOT defaults to $PROJECT_EXPLORER_ROOT, then ~/GitHub, then $HOME."
    );
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let flag = |f: &str| args.iter().any(|a| a == f);
    let root = args.iter().skip(1).find(|a| !a.starts_with("--")).cloned().unwrap_or_else(default_root);
    match args.first().map(String::as_str) {
        Some("scan") => match scan_all(&root, !flag("--no-gh")) {
            Ok(ps) if flag("--json") => println!("{}", serde_json::to_string_pretty(&ps).unwrap()),
            Ok(ps) => {
                for p in &ps {
                    println!(
                        "{:<28} {:>3}%  now {:<3} next {:<3} blocked {:<3} done {:<3} {}",
                        p.name, p.percent, p.counts.partial, p.counts.todo, p.counts.blocked, p.counts.done,
                        if p.agentic { "agentic" } else { "" }
                    );
                }
            }
            Err(e) => {
                eprintln!("error: {e}");
                std::process::exit(1);
            }
        },
        Some("mcp") => mcp::serve(&root, !flag("--no-gh")),
        _ => usage(),
    }
}
