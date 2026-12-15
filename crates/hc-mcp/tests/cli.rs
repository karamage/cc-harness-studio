use std::{fs, process::Command};
use tempfile::tempdir;

#[test]
fn check_exit_codes_and_preview_are_safe_for_ci() {
    let tmp = tempdir().unwrap();
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_hc-mcp"))
            .current_dir(tmp.path())
            .env("HC_SNAPSHOT_DIR", tmp.path().join("snapshots"))
            .args(args)
            .output()
            .unwrap()
    };
    assert_eq!(run(&["--check"]).status.code(), Some(0));
    fs::write(
        tmp.path().join(".mcp.json"),
        r#"{"mcpServers":{"docs":{"type":"http","url":"https://example.org/mcp"}}}"#,
    )
    .unwrap();
    let drift = run(&["--json", "--check"]);
    assert_eq!(drift.status.code(), Some(2));
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&drift.stdout).unwrap()["rows"][0]["status"],
        "missing"
    );
    assert!(!String::from_utf8_lossy(&drift.stdout).contains("example.org"));
    let preview = run(&["--to", "codex", "--server", "docs"]);
    assert!(preview.status.success());
    assert!(String::from_utf8_lossy(&preview.stdout).contains("[mcp_servers.docs]"));
    assert!(!tmp.path().join(".codex").exists());
    assert!(!run(&["--write"]).status.success());
    assert!(run(&["--to", "codex", "--server", "docs", "--write"]).status.success());
    assert!(run(&["--check", "--clients", "codex,claude"]).status.success());
    assert_eq!(run(&["--check"]).status.code(), Some(2));
    assert_eq!(run(&["does-not-exist", "--check"]).status.code(), Some(1));
}
