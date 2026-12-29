use super::*;

fn root(name: &str, files: &[(&str, &str)]) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("release-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("docs")).unwrap();
    for (rel, text) in files {
        std::fs::write(dir.join(rel), text).unwrap();
    }
    dir
}

#[test]
fn a_missing_or_empty_file_gives_the_template() {
    let none = read(&root("none", &[]));
    assert_eq!((none.file, none.text), (None, None));
    assert!(none.template.starts_with("# How to roll back"));
    let empty = read(&root("empty", &[("ROLLBACK.md", " \n\n")]));
    assert_eq!(empty.file.as_deref(), Some("ROLLBACK.md"));
    assert_eq!(empty.text, None);
    assert!(!empty.template.is_empty());
}

#[test]
fn the_file_is_shown_as_written_and_the_root_one_comes_first() {
    let docs = read(&root(
        "docs",
        &[(
            "docs/ROLLBACK.md",
            "\u{feff}Steps\n```\n\tgit revert\u{202e}\n```\n",
        )],
    ));
    assert_eq!(docs.file.as_deref(), Some("docs/ROLLBACK.md"));
    assert_eq!(
        docs.text.as_deref(),
        Some("Steps\n```\n    git revert\n```")
    );
    assert!(!docs.cut && docs.template.is_empty());
    let both = read(&root(
        "both",
        &[("ROLLBACK.md", "a"), ("docs/ROLLBACK.md", "b")],
    ));
    assert_eq!(both.text.as_deref(), Some("a"));
}

#[test]
fn a_long_file_is_cut_and_says_so() {
    let lines = read(&root(
        "lines",
        &[("ROLLBACK.md", &"x\n".repeat(MAX_LINES + 1))],
    ));
    assert!(lines.cut);
    assert_eq!(lines.text.unwrap().lines().count(), MAX_LINES);
    let chars = read(&root(
        "chars",
        &[("ROLLBACK.md", &"é".repeat(MAX_CHARS + 1))],
    ));
    assert!(chars.cut);
    assert_eq!(chars.text.unwrap().chars().count(), MAX_CHARS);
    let huge = read(&root("huge", &[("ROLLBACK.md", &"x".repeat(300_000))]));
    assert_eq!((huge.unread, huge.text), (Some(Unread::TooLong), None));
    assert!(huge.template.is_empty());
}

#[test]
fn leading_blank_lines_do_not_make_a_file_empty() {
    let text = "\n".repeat(MAX_LINES + 1) + "Steps\n";
    let got = read(&root("blank", &[("ROLLBACK.md", &text)]));
    assert_eq!((got.text.as_deref(), got.cut), (Some("Steps"), false));
}

#[cfg(unix)]
#[test]
fn a_link_is_not_followed() {
    let dir = root("link", &[("real.md", "secret")]);
    std::os::unix::fs::symlink(dir.join("real.md"), dir.join("ROLLBACK.md")).unwrap();
    let got = read(&dir);
    assert_eq!((got.unread, got.text), (Some(Unread::Link), None));
}
