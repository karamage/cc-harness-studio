//! `test` サブコマンドの結合テスト。同梱サンプルの 3 ケースで確かめる。

use std::path::{Path, PathBuf};
use std::process::Command;

const FILES: [&str; 3] = [
    ".claude/settings.json",
    ".harness/hooks/block-drizzle-edit.sh",
    ".harness/tests/generated-sql.yaml",
];

fn sample_copy(dir: &Path) {
    let sample = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/pocket-ledger");
    for f in FILES {
        std::fs::create_dir_all(dir.join(f).parent().unwrap()).unwrap();
        std::fs::copy(sample.join(f), dir.join(f)).unwrap();
    }
}

fn run(dir: &Path, args: &[&str]) -> (Option<i32>, serde_json::Value) {
    let out = Command::new(env!("CARGO_BIN_EXE_cc-harness-studio"))
        .arg("test")
        .arg(dir)
        .arg("--json")
        .args(args)
        .output()
        .unwrap();
    (out.status.code(), serde_json::from_slice(&out.stdout).unwrap_or_default())
}

fn statuses(report: &serde_json::Value) -> Vec<&str> {
    report["cases"].as_array().unwrap().iter().map(|c| c["status"].as_str().unwrap()).collect()
}

#[test]
fn matcher_から_write_を外すと_1_件だけ失敗し_戻すと全件通る() {
    let tmp = tempfile::tempdir().unwrap();
    sample_copy(tmp.path());
    let (code, report) = run(tmp.path(), &[]);
    assert_eq!((code, statuses(&report)), (Some(0), vec!["passed"; 3]));

    let path = tmp.path().join(FILES[0]);
    let before = std::fs::read_to_string(&path).unwrap();
    std::fs::write(&path, before.replacen("Edit|Write|MultiEdit", "Edit|MultiEdit", 1)).unwrap();
    let (code, report) = run(tmp.path(), &[]);
    assert_eq!((code, statuses(&report)), (Some(1), vec!["passed", "failed", "passed"]));
    let failed = &report["cases"][1];
    assert_eq!(failed["actual"], "not_matched");
    assert_eq!(failed["matching"]["line"], 9);

    std::fs::write(&path, before).unwrap();
    assert_eq!(run(tmp.path(), &[]).0, Some(0));
}

#[test]
fn 照合だけなら起動せず_未実行を合格に数えない() {
    let tmp = tempfile::tempdir().unwrap();
    sample_copy(tmp.path());
    let (code, report) = run(tmp.path(), &["--no-exec"]);
    assert_eq!((code, statuses(&report)), (Some(0), vec!["not_run"; 3]));
}

#[test]
fn テストが無い_または読めないときは成功にしない() {
    let tmp = tempfile::tempdir().unwrap();
    assert_eq!(run(tmp.path(), &[]).0, Some(1));
    sample_copy(tmp.path());
    std::fs::write(tmp.path().join(".harness/tests/broken.yaml"), "name: x\n").unwrap();
    let (code, report) = run(tmp.path(), &[]);
    assert_eq!(code, Some(1));
    assert_eq!(report["errors"][0]["path"], ".harness/tests/broken.yaml");
}
