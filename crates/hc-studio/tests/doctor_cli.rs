//! `cc-harness-studio doctor` CLI サブコマンドの結合テスト。

use std::path::PathBuf;
use std::process::Command;

fn bin() -> Command {
    Command::new(env!("CARGO_BIN_EXE_cc-harness-studio"))
}

fn sample_repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/pocket-ledger")
}

#[test]
fn doctor_cli_json_and_exit_code() {
    // pocket-ledger には critical (CTX-002) があるため --fail-on critical で終了コード 1
    let out = bin()
        .args(["doctor", sample_repo().to_str().unwrap(), "--format", "json"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(json["schema"], "harness-doctor/v1");
    assert_eq!(json["results"].as_array().unwrap().len(), 43);

    // --fail-on never なら終了コード 0
    let ok_out = bin()
        .args([
            "doctor",
            sample_repo().to_str().unwrap(),
            "--format",
            "sarif",
            "--fail-on",
            "never",
        ])
        .output()
        .unwrap();
    assert_eq!(ok_out.status.code(), Some(0));
    let sarif: serde_json::Value = serde_json::from_slice(&ok_out.stdout).unwrap();
    assert_eq!(sarif["version"], "2.1.0");
}

#[test]
fn doctor_cli_explain_and_list_rules() {
    let explain = bin()
        .args(["doctor", "--explain", "VER-004"])
        .output()
        .unwrap();
    assert!(explain.status.success());
    let text = String::from_utf8_lossy(&explain.stdout);
    assert!(text.contains("VER-004"));

    let list = bin()
        .args(["doctor", "--list-rules", "--format", "json"])
        .output()
        .unwrap();
    assert!(list.status.success());
    let arr: serde_json::Value = serde_json::from_slice(&list.stdout).unwrap();
    assert_eq!(arr.as_array().unwrap().len(), 43);
}
