//! The command line leaves cost figures out of `ledger --json` unless the owner allowed them for the project in the app.

use std::process::Command;

const LEDGER: &str = "Status: running\n\n| Item | Status | Cost | Tokens | Minutes |\n|---|---|---|---|---|\n| A | merged | $2.50 | 1.5k | 30 |\n";

fn run(file: &std::path::Path, data: &std::path::Path) -> serde_json::Value {
    let out = Command::new(env!("CARGO_BIN_EXE_project-cli"))
        .args(["ledger", file.to_str().unwrap(), "--json", "--no-gh"])
        .env("PROJECT_EXPLORER_DATA", data)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).unwrap()
}

#[test]
fn ledger_json_has_no_cost_unless_the_project_is_allowed() {
    let t = tempfile::tempdir().unwrap();
    let proj = t.path().join("proj");
    std::fs::create_dir_all(proj.join(".git")).unwrap();
    let file = proj.join("A_RUN.md");
    std::fs::write(&file, LEDGER).unwrap();
    let data = t.path().join("data");

    let off = run(&file, &data);
    assert_eq!(
        off["rows"][0]["item"], "row 1",
        "no manifest: not public, so item names are withheld"
    );
    for k in ["cost", "tokens", "minutes"] {
        assert!(off["rows"][0][k].is_null(), "{k}: {off}");
    }

    project_core::exposure::set(
        &data,
        std::fs::canonicalize(&proj).unwrap().to_str().unwrap(),
        true,
    )
    .unwrap();
    let on = run(&file, &data);
    assert_eq!(on["rows"][0]["cost"], 2.5);

    // a ledger outside any git project is never allowed
    let loose = t.path().join("loose_RUN.md");
    std::fs::write(&loose, LEDGER).unwrap();
    assert!(run(&loose, &data)["rows"][0]["cost"].is_null());
}
