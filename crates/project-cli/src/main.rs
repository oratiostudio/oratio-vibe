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
  project-cli queue [ROOT] [--json] [--no-gh]  the work queue of every project: ready items in order, and on hold
  project-cli ledger FILE [--json] [--no-gh]   read a run ledger (status and one row per item)
  project-cli org [NAME] [--root ROOT] [--json] [--no-gh]   the org view: what needs the owner, blocked, in flight, next up
  project-cli deps [NAME] [--root ROOT] [--json] [--no-gh]  links between repositories, declared and inferred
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
        Some("queue") => match scan_all(&root, !flag("--no-gh")) {
            Ok(ps) if flag("--json") => {
                let v: Vec<_> = ps.iter().map(|p| serde_json::json!({ "project": p.name, "leadPrompt": p.lead_prompt, "queue": p.queue })).collect();
                println!("{}", serde_json::to_string_pretty(&v).unwrap());
            }
            Ok(ps) => {
                for p in ps.iter().filter(|p| !p.queue.ready.is_empty() || !p.queue.on_hold.is_empty()) {
                    println!("{}  ({} ready, {} on hold){}", p.name, p.queue.ready.len(), p.queue.on_hold.len(), p.lead_prompt.as_ref().map(|l| format!("  lead prompt: {l}")).unwrap_or_default());
                    let text = |id: &str| p.items.iter().find(|i| i.id == id).map(|i| i.text.clone()).unwrap_or_default();
                    for (n, e) in p.queue.ready.iter().enumerate() {
                        println!("  {:>2}. {}", n + 1, text(&e.id));
                    }
                    for h in &p.queue.on_hold {
                        println!("   ■ {}  [{}]", text(&h.id), h.reason);
                    }
                }
            }
            Err(e) => {
                eprintln!("error: {e}");
                std::process::exit(1);
            }
        },
        Some("ledger") => {
            let Some(file) = args.get(1).filter(|a| !a.starts_with("--")) else { return usage() };
            let path = std::path::Path::new(file);
            let (dir, name) = (path.parent().filter(|d| !d.as_os_str().is_empty()).unwrap_or(std::path::Path::new(".")), path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default());
            match project_core::ledger::read_ledger(dir, &name, !flag("--no-gh")).map(|mut l| {
                // cost figures stay out unless the owner allowed them for this project in the app
                let allowed = project_core::exposure::project_root_of(path).is_some_and(|r| project_core::exposure::enabled(project_core::exposure::data_dir().as_deref(), &r));
                if !allowed {
                    l.strip_cost();
                }
                l
            }) {
                Ok(l) if flag("--json") => println!("{}", serde_json::to_string_pretty(&l).unwrap()),
                Ok(l) => {
                    println!("{}  status: {}{}", l.path, l.status.as_deref().unwrap_or("?"), if l.parsed { "" } else { "  (no queue table found)" });
                    for r in &l.rows {
                        println!("  {:<14} {}{}{}", r.status, r.item, r.pr.map(|n| format!("  #{n}")).unwrap_or_default(), r.pr_state.as_ref().map(|s| format!(" ({s})")).unwrap_or_default());
                    }
                }
                Err(e) => {
                    eprintln!("error: {e}");
                    std::process::exit(1);
                }
            }
        }
        Some(cmd @ ("org" | "deps")) => {
            // `org [NAME]`: the optional name comes first, and ROOT is given with --root so the two never mix.
            let at = args.iter().position(|a| a == "--root");
            let root = at.and_then(|i| args.get(i + 1)).cloned().unwrap_or_else(default_root);
            // the first word that is not a flag or the value of --root, wherever it stands
            let name = args.iter().enumerate().skip(1).find(|(i, a)| !a.starts_with("--") && at.is_none_or(|r| *i != r + 1)).map(|(_, a)| a.clone());
            match scan_all(&root, !flag("--no-gh")) {
                Ok(ps) => match mcp::org_report(cmd, name.as_deref(), &ps) {
                    Ok(v) if flag("--json") => println!("{}", serde_json::to_string_pretty(&v).unwrap()),
                    Ok(v) => println!("{}", mcp::org_text(cmd, &v)),
                    Err(e) => {
                        eprintln!("error: {e}");
                        std::process::exit(1);
                    }
                },
                Err(e) => {
                    eprintln!("error: {e}");
                    std::process::exit(1);
                }
            }
        }
        Some("mcp") => mcp::serve(&root, !flag("--no-gh")),
        _ => usage(),
    }
}
