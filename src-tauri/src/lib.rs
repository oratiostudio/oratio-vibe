use project_core::{discover, git::find_bin, scan_project, Found, Project, ScanOptions};
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(|e| e.to_string())
}

#[tauri::command]
async fn discover_projects(root: String) -> Result<Vec<Found>, String> {
    blocking(move || discover(&root)).await?
}

#[tauri::command]
async fn scan_project_cmd(path: String, use_gh: bool) -> Result<Project, String> {
    blocking(move || scan_project(&path, &ScanOptions { use_gh })).await?
}

/// The folder must exist and be a project (have `.git` or `.github`), so the UI cannot point these
/// launchers at an arbitrary directory.
fn project_dir(path: &str) -> Result<PathBuf, String> {
    let p = std::fs::canonicalize(path).map_err(|e| format!("{path}: {e}"))?;
    if p.join(".git").exists() || p.join(".github").is_dir() {
        Ok(p)
    } else {
        Err(format!("{path} is not a project folder"))
    }
}

#[tauri::command]
fn open_in_vscode(project: String, file: Option<String>, line: Option<u32>) -> Result<String, String> {
    let dir = project_dir(&project)?;
    let target = match &file {
        Some(f) => {
            let full = std::fs::canonicalize(dir.join(f)).map_err(|e| format!("{f}: {e}"))?;
            if !full.starts_with(&dir) {
                return Err("file is outside the project".into());
            }
            Some(full)
        }
        None => None,
    };
    if let Some(code) = find_bin("code") {
        let mut c = Command::new(code);
        c.arg(&dir);
        if let Some(t) = &target {
            c.arg("--goto").arg(format!("{}:{}", t.display(), line.unwrap_or(1)));
        }
        c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map_err(|e| e.to_string())?;
        return Ok("Opened in VS Code".into());
    }
    if cfg!(target_os = "macos") {
        let t = target.unwrap_or(dir);
        Command::new("open").args(["-b", "com.microsoft.VSCode"]).arg(t).spawn().map_err(|e| e.to_string())?;
        return Ok("Opened in VS Code (line number needs the `code` command: install it from VS Code's command palette)".into());
    }
    Err("VS Code's `code` command was not found on PATH".into())
}

#[derive(Serialize)]
struct Launched {
    launched: bool,
    command: String,
}

fn sh_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}

fn build_claude_command(dir: &Path, claude: &str, prompt: &str) -> String {
    let mut prompt: String = prompt.split_whitespace().collect::<Vec<_>>().join(" ");
    prompt = prompt.chars().take(4000).collect();
    if prompt.starts_with('-') {
        prompt = format!("Task: {prompt}");
    }
    format!("cd {} && {} {}", sh_quote(&dir.to_string_lossy()), sh_quote(claude), sh_quote(&prompt))
}

fn applescript_str(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

/// Start an interactive Claude Code session in the project with `prompt`. macOS opens Terminal;
/// elsewhere the command is returned so the UI can offer to copy it.
#[tauri::command]
fn open_in_claude(project: String, prompt: String) -> Result<Launched, String> {
    let dir = project_dir(&project)?;
    let claude = find_bin("claude").map(|p| p.to_string_lossy().into_owned()).unwrap_or_else(|| "claude".into());
    let command = build_claude_command(&dir, &claude, &prompt);
    if cfg!(target_os = "macos") {
        let script = format!("tell application \"Terminal\"\nactivate\ndo script {}\nend tell", applescript_str(&command));
        Command::new("osascript").arg("-e").arg(script).stdout(Stdio::null()).spawn().map_err(|e| e.to_string())?;
        return Ok(Launched { launched: true, command });
    }
    Ok(Launched { launched: false, command })
}

/// Open a GitHub pull request page in the default browser. Only github.com https links are accepted.
#[tauri::command]
fn open_url(url: String) -> Result<(), String> {
    if !url.starts_with("https://github.com/") || url.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err("only https://github.com/ links can be opened".into());
    }
    let (prog, args): (&str, Vec<&str>) = if cfg!(target_os = "macos") {
        ("open", vec![url.as_str()])
    } else if cfg!(windows) {
        ("explorer", vec![url.as_str()])
    } else {
        ("xdg-open", vec![url.as_str()])
    };
    Command::new(prog).args(args).spawn().map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
fn home_dir() -> String {
    std::env::var("HOME").or_else(|_| std::env::var("USERPROFILE")).unwrap_or_default().replace('\\', "/")
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![discover_projects, scan_project_cmd, open_in_vscode, open_in_claude, open_url, home_dir])
        .run(tauri::generate_context!())
        .expect("error while running Project Explorer");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quotes_prompts_for_the_shell() {
        let c = build_claude_command(Path::new("/a b/it's"), "claude", "do 'x' && rm -rf /\nnow");
        assert_eq!(c, r#"cd '/a b/it'\''s' && 'claude' 'do '\''x'\'' && rm -rf / now'"#);
    }

    #[test]
    fn prompt_cannot_start_a_flag() {
        let c = build_claude_command(Path::new("/p"), "claude", "--dangerously-skip-permissions");
        assert!(c.ends_with("'Task: --dangerously-skip-permissions'"));
    }

    #[test]
    fn applescript_escapes() {
        assert_eq!(applescript_str(r#"a"b\c"#), r#""a\"b\\c""#);
    }

    #[test]
    fn rejects_non_project_dirs() {
        assert!(project_dir("/tmp").is_err());
    }
}
