//! A tiny MCP server (newline-delimited JSON-RPC on stdio). Read-only: it exposes the same
//! snapshot the desktop app shows so an agent can ask "what is in flight?".

use project_core::{Item, Project, State};
use serde_json::{json, Value};
use std::io::{BufRead, Write};
use std::time::{Duration, Instant};

pub struct Cache {
    pub at: Option<Instant>,
    pub data: Vec<Project>,
}

fn projects<'a>(c: &'a mut Cache, root: &str, gh: bool) -> Result<&'a Vec<Project>, String> {
    if c.at.map(|t| t.elapsed() > Duration::from_secs(60)).unwrap_or(true) {
        c.data = crate::scan_all(root, gh)?;
        c.at = Some(Instant::now());
    }
    Ok(&c.data)
}

fn item_json(p: &Project, i: &Item) -> Value {
    json!({ "project": p.name, "state": i.state, "text": i.text, "where": format!("{}:{}", i.file, i.line), "section": i.section, "prs": i.refs })
}

fn summary(p: &Project) -> Value {
    json!({
        "name": p.name, "path": p.path, "agentic": p.agentic, "signals": p.signals,
        "percentDone": p.percent, "counts": p.counts, "branch": p.branch, "dirtyFiles": p.dirty,
        "openPrs": p.prs.len(), "trackerFiles": p.sources,
    })
}

fn find<'a>(ps: &'a [Project], name: &str) -> Option<&'a Project> {
    let n = name.to_lowercase();
    ps.iter().find(|p| p.name.to_lowercase() == n).or_else(|| ps.iter().find(|p| p.name.to_lowercase().contains(&n)))
}

fn tool_list() -> Value {
    json!([
      { "name": "list_projects", "description": "List every project (folder with .git or .github) with progress counts and whether it looks agentic. Read-only.",
        "inputSchema": { "type": "object", "properties": { "agentic_only": { "type": "boolean" } } } },
      { "name": "get_project", "description": "Details for one project: counts, in-flight and blocked items, next items, branches and open PRs.",
        "inputSchema": { "type": "object", "properties": { "name": { "type": "string" }, "limit": { "type": "integer" } }, "required": ["name"] } },
      { "name": "whats_in_flight", "description": "Everything in flight across all projects: items marked partly done, open PRs, active unmerged branches, and blocked items.",
        "inputSchema": { "type": "object", "properties": {} } },
      { "name": "search_items", "description": "Search roadmap, backlog and in-flight items by text; optionally filter by state (done, partial, todo, blocked).",
        "inputSchema": { "type": "object", "properties": { "query": { "type": "string" }, "state": { "type": "string" } }, "required": ["query"] } },
      { "name": "get_queue", "description": "The work queue for one project: unfinished items that are ready to start, in order, and the items on hold with the reason. Read-only: it cannot approve or start anything.",
        "inputSchema": { "type": "object", "properties": { "name": { "type": "string" } }, "required": ["name"] } },
      { "name": "get_run_ledger", "description": "The progress of a run in one project, read from its run ledger file (status, and each item's state and pull request). Read-only.",
        "inputSchema": { "type": "object", "properties": { "name": { "type": "string" }, "path": { "type": "string", "description": "Ledger file, relative to the project. Defaults to the first one found." } }, "required": ["name"] } }
    ])
}

fn call(name: &str, a: &Value, ps: &[Project]) -> Result<Value, String> {
    match name {
        "list_projects" => {
            let only = a["agentic_only"].as_bool().unwrap_or(false);
            Ok(json!(ps.iter().filter(|p| !only || p.agentic).map(summary).collect::<Vec<_>>()))
        }
        "get_project" => {
            let n = a["name"].as_str().ok_or("name is required")?;
            let lim = a["limit"].as_u64().unwrap_or(15) as usize;
            let p = find(ps, n).ok_or_else(|| format!("no project matching '{n}'"))?;
            let pick = |s: State| p.items.iter().filter(|i| i.state == s).take(lim).map(|i| item_json(p, i)).collect::<Vec<_>>();
            Ok(json!({
                "summary": summary(p), "inFlight": pick(State::Partial), "blocked": pick(State::Blocked), "next": pick(State::Todo),
                "branches": p.branches.iter().filter(|b| !b.is_default && b.status != "merged").map(|b| json!({"name": b.name, "ahead": b.ahead, "status": b.status, "pr": b.pr})).collect::<Vec<_>>(),
                "openPrs": p.prs.iter().map(|x| json!({"number": x.number, "title": x.title, "branch": x.branch, "draft": x.is_draft, "url": x.url})).collect::<Vec<_>>(),
                "codeTodoTotal": p.code_todo_total,
            }))
        }
        "whats_in_flight" => {
            let mut out = vec![];
            for p in ps {
                let items: Vec<Value> = p.items.iter().filter(|i| matches!(i.state, State::Partial | State::Blocked)).take(20).map(|i| item_json(p, i)).collect();
                let branches: Vec<&str> = p.branches.iter().filter(|b| b.status == "active").map(|b| b.name.as_str()).collect();
                if !items.is_empty() || !p.prs.is_empty() || !branches.is_empty() || p.dirty > 0 {
                    out.push(json!({ "project": p.name, "items": items, "openPrs": p.prs.iter().map(|x| format!("#{} {}", x.number, x.title)).collect::<Vec<_>>(), "activeBranches": branches, "uncommittedFiles": p.dirty }));
                }
            }
            Ok(json!(out))
        }
        "search_items" => {
            let q = a["query"].as_str().ok_or("query is required")?.to_lowercase();
            let st = a["state"].as_str().map(|s| s.to_lowercase());
            let mut out = vec![];
            for p in ps {
                for i in &p.items {
                    let s = serde_json::to_value(i.state).unwrap();
                    if i.text.to_lowercase().contains(&q) && st.as_deref().map(|w| s == w).unwrap_or(true) {
                        out.push(item_json(p, i));
                        if out.len() >= 50 {
                            return Ok(json!(out));
                        }
                    }
                }
            }
            Ok(json!(out))
        }
        "get_queue" => {
            let n = a["name"].as_str().ok_or("name is required")?;
            let p = find(ps, n).ok_or_else(|| format!("no project matching '{n}'"))?;
            let item = |id: &str| p.items.iter().find(|i| i.id == id);
            Ok(json!({
                "project": p.name,
                "leadPrompt": p.lead_prompt,
                "ready": p.queue.ready.iter().filter_map(|e| item(&e.id)).map(|i| item_json(p, i)).collect::<Vec<_>>(),
                "onHold": p.queue.on_hold.iter().filter_map(|h| item(&h.id).map(|i| { let mut v = item_json(p, i); v["reason"] = json!(h.reason); v })).collect::<Vec<_>>(),
            }))
        }
        "get_run_ledger" => {
            let n = a["name"].as_str().ok_or("name is required")?;
            let p = find(ps, n).ok_or_else(|| format!("no project matching '{n}'"))?;
            let rel = match a["path"].as_str() {
                Some(r) => r.to_string(),
                None => p.ledgers.first().cloned().ok_or("no run ledger found in this project")?,
            };
            let l = project_core::ledger::read_ledger(std::path::Path::new(&p.path), &rel, false)?;
            Ok(json!(l))
        }
        _ => Err(format!("unknown tool {name}")),
    }
}

pub fn handle(msg: &Value, root: &str, gh: bool, cache: &mut Cache) -> Option<Value> {
    let id = msg.get("id")?.clone(); // notifications have no id: no reply
    let method = msg["method"].as_str().unwrap_or("");
    let ok = |r: Value| Some(json!({ "jsonrpc": "2.0", "id": id, "result": r }));
    let err = |code: i32, m: String| Some(json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": m } }));
    match method {
        "initialize" => ok(json!({
            "protocolVersion": msg["params"]["protocolVersion"].as_str().unwrap_or("2025-06-18"),
            "capabilities": { "tools": {} },
            "serverInfo": { "name": "project-explorer", "version": env!("CARGO_PKG_VERSION") }
        })),
        "ping" => ok(json!({})),
        "tools/list" => ok(json!({ "tools": tool_list() })),
        "tools/call" => {
            let name = msg["params"]["name"].as_str().unwrap_or("");
            let args = &msg["params"]["arguments"];
            let res = projects(cache, root, gh).and_then(|ps| call(name, args, ps));
            match res {
                Ok(v) => ok(json!({ "content": [{ "type": "text", "text": serde_json::to_string_pretty(&v).unwrap() }] })),
                Err(e) => ok(json!({ "content": [{ "type": "text", "text": e }], "isError": true })),
            }
        }
        _ => err(-32601, format!("method not found: {method}")),
    }
}

pub fn serve(root: &str, gh: bool) {
    let mut cache = Cache { at: None, data: vec![] };
    let stdin = std::io::stdin();
    let mut out = std::io::stdout().lock();
    for line in stdin.lock().lines().map_while(Result::ok) {
        if line.trim().is_empty() {
            continue;
        }
        let reply = match serde_json::from_str::<Value>(&line) {
            Ok(m) => handle(&m, root, gh, &mut cache),
            Err(e) => Some(json!({ "jsonrpc": "2.0", "id": null, "error": { "code": -32700, "message": e.to_string() } })),
        };
        if let Some(r) = reply {
            let _ = writeln!(out, "{r}");
            let _ = out.flush();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn handshake_and_tools() {
        let mut c = Cache { at: Some(Instant::now()), data: vec![] };
        let r = handle(&json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-03-26"}}), "/x", false, &mut c).unwrap();
        assert_eq!(r["result"]["protocolVersion"], "2025-03-26");
        assert!(handle(&json!({"jsonrpc":"2.0","method":"notifications/initialized"}), "/x", false, &mut c).is_none());
        let t = handle(&json!({"jsonrpc":"2.0","id":2,"method":"tools/list"}), "/x", false, &mut c).unwrap();
        assert_eq!(t["result"]["tools"].as_array().unwrap().len(), 6);
        let e = handle(&json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"get_project","arguments":{"name":"zzz"}}}), "/x", false, &mut c).unwrap();
        assert_eq!(e["result"]["isError"], true);
    }
}
