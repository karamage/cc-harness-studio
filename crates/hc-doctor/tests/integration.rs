//! hc-doctor の統合テスト（スコープ・除外・Quick Fix 実検証・ベースライン連携・セキュリティ境界）。

use hc_core::sandbox::apply_transaction;
use hc_doctor::inspector::read_evidence_file;
use hc_doctor::quickfix::{build_save_baseline_plan, generate_quickfix};
use hc_doctor::{DiagnoseRequest, ExportFormat, diagnose, diagnose_raw, export, rule_fix_prompt};
use harness_doctor::report::Status;
use std::fs;
use std::path::PathBuf;
use tempfile::TempDir;

#[test]
fn diagnoses_pocket_ledger_sample_repo() {
    let sample = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/pocket-ledger");
    assert!(sample.is_dir(), "examples/pocket-ledger must exist");

    let report = diagnose(&sample, &DiagnoseRequest::default()).unwrap();
    assert_eq!(report.schema, "harness-doctor/v1");
    assert_eq!(report.categories.len(), 7);
    assert_eq!(report.results.len(), 43);
    assert!(report.summary.score.is_some());
    assert!(report.summary.coverage == Some(100));

    // CTX-002 は pocket-ledger の意図的なリンク切れを critical として検出する
    let ctx002 = report.results.iter().find(|r| r.id == "CTX-002").unwrap();
    assert_eq!(ctx002.status, "fail");
    assert_eq!(ctx002.severity, "critical");
    assert!(!ctx002.evidence.is_empty());

    // 単一ルールの修正プロンプトが生成できる
    let prompt = rule_fix_prompt(&sample, "CTX-002").unwrap();
    assert!(prompt.contains("CTX-002"));
}

#[test]
fn scope_and_skip_filtering_work_correctly() {
    let dir = TempDir::new().unwrap();
    let req = DiagnoseRequest {
        scope: vec!["context".into(), "guardrails".into()],
        skip: vec!["ctx-001".into()],
        use_baseline: false,
        baseline_json: None,
    };
    let report = diagnose(dir.path(), &req).unwrap();
    assert_eq!(report.scope, vec!["context", "guardrails"]);
    assert!(report.results.iter().all(|r| r.category == "context" || r.category == "guardrails"));
    assert!(!report.results.iter().any(|r| r.id == "CTX-001"));
    assert_eq!(report.skipped, vec!["CTX-001"]);

    // 未知のスコープはエラーになる
    let bad = DiagnoseRequest {
        scope: vec!["not_a_category".into()],
        ..DiagnoseRequest::default()
    };
    assert!(diagnose(dir.path(), &bad).is_err());
}

#[test]
fn quickfix_ctx005_ctx010_and_spc002_turn_fail_into_pass() {
    let dir = TempDir::new().unwrap();
    fs::write(dir.path().join("Cargo.toml"), "[package]\nname = \"demo\"\nversion = \"0.1.0\"\n").unwrap();
    let same = "# Repo Guide\n\nKeep code clean.\n";
    fs::write(dir.path().join("AGENTS.md"), same).unwrap();
    fs::write(dir.path().join("CLAUDE.md"), same).unwrap();
    fs::create_dir_all(dir.path().join("specs")).unwrap();
    fs::write(dir.path().join("specs/core.md"), "# Core Spec\n\nInformal description.\n").unwrap();

    // CTX-005 (二重管理) -> Quick Fix -> Pass
    let r0 = diagnose_raw(dir.path(), &DiagnoseRequest::default()).unwrap();
    assert_eq!(r0.results.iter().find(|r| r.id == "CTX-005").unwrap().status, Status::Fail);
    assert_eq!(r0.results.iter().find(|r| r.id == "CTX-010").unwrap().status, Status::Fail);
    assert_eq!(r0.results.iter().find(|r| r.id == "SPC-002").unwrap().status, Status::Fail);

    let p5 = generate_quickfix(dir.path(), &r0, "CTX-005").unwrap();
    apply_transaction(dir.path(), &p5, None).unwrap();
    let r1 = diagnose_raw(dir.path(), &DiagnoseRequest::default()).unwrap();
    assert_eq!(r1.results.iter().find(|r| r.id == "CTX-005").unwrap().status, Status::Pass);
    assert_eq!(r1.results.iter().find(|r| r.id == "CTX-006").unwrap().status, Status::Pass);

    // CTX-010 (検証コマンド未記載) -> Quick Fix -> Pass
    let p10 = generate_quickfix(dir.path(), &r1, "CTX-010").unwrap();
    apply_transaction(dir.path(), &p10, None).unwrap();
    let r2 = diagnose_raw(dir.path(), &DiagnoseRequest::default()).unwrap();
    assert_eq!(r2.results.iter().find(|r| r.id == "CTX-010").unwrap().status, Status::Pass);

    // SPC-002 (要件ID未宣言) -> Quick Fix -> SPC-002 & SPC-004 ともに Pass
    let ps2 = generate_quickfix(dir.path(), &r2, "SPC-002").unwrap();
    apply_transaction(dir.path(), &ps2, None).unwrap();
    let r3 = diagnose_raw(dir.path(), &DiagnoseRequest::default()).unwrap();
    assert_eq!(r3.results.iter().find(|r| r.id == "SPC-002").unwrap().status, Status::Pass);
    assert_eq!(r3.results.iter().find(|r| r.id == "SPC-004").unwrap().status, Status::Pass);
}

#[test]
fn export_respects_saved_baseline() {
    let dir = TempDir::new().unwrap();
    let req = DiagnoseRequest::default();
    let raw = diagnose_raw(dir.path(), &req).unwrap();
    let plan = build_save_baseline_plan(dir.path(), &raw).unwrap();
    apply_transaction(dir.path(), &plan, None).unwrap();

    // ベースライン保存直後は SARIF の全結果に baselineState = "unchanged" が付与される
    let sarif_with = export(dir.path(), &req, ExportFormat::Sarif).unwrap();
    let sarif_json: serde_json::Value = serde_json::from_str(&sarif_with.content).unwrap();
    assert_eq!(sarif_json["version"], "2.1.0");
    let results_with = sarif_json["runs"][0]["results"].as_array().unwrap();
    assert!(!results_with.is_empty());
    assert!(
        results_with
            .iter()
            .all(|r| r["baselineState"].as_str() == Some("unchanged")),
        "all known findings should have SARIF baselineState=unchanged"
    );

    let req_no_base = DiagnoseRequest {
        use_baseline: false,
        ..DiagnoseRequest::default()
    };
    let sarif_without = export(dir.path(), &req_no_base, ExportFormat::Sarif).unwrap();
    let sarif_json_no: serde_json::Value = serde_json::from_str(&sarif_without.content).unwrap();
    let results_without = sarif_json_no["runs"][0]["results"].as_array().unwrap();
    assert!(!results_without.is_empty());
    assert!(results_without.iter().all(|r| r.get("baselineState").is_none()));
}

#[test]
fn inspector_enforces_security_boundaries() {
    let dir = TempDir::new().unwrap();
    fs::write(dir.path().join("binary.dat"), [0u8, 1, 2, 3]).unwrap();
    fs::write(dir.path().join("big.txt"), vec![b'a'; 1024 * 1024 + 10]).unwrap();
    fs::write(dir.path().join("my-secret-file.txt"), "topsecret").unwrap();
    fs::write(dir.path().join("CLAUDE.local.md"), "private").unwrap();

    assert!(read_evidence_file(dir.path(), "binary.dat").is_err());
    assert!(read_evidence_file(dir.path(), "big.txt").is_err());
    assert!(read_evidence_file(dir.path(), "my-secret-file.txt").is_err());
    assert!(read_evidence_file(dir.path(), "CLAUDE.local.md").is_err());
    assert!(read_evidence_file(dir.path(), "/etc/passwd").is_err());

    // 存在しないファイルは exists = false として安全に返す（書き込み可否は Allowlist 準拠）
    let missing = read_evidence_file(dir.path(), "specs/not-yet.md").unwrap();
    assert!(!missing.exists);
    assert!(missing.writable);

    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        let outside = TempDir::new().unwrap();
        let target = outside.path().join("outside.md");
        fs::write(&target, "escaped").unwrap();
        symlink(&target, dir.path().join("AGENTS.md")).unwrap();
        assert!(
            read_evidence_file(dir.path(), "AGENTS.md").is_err(),
            "symlink must never be read by inspector"
        );
    }
}

#[test]
fn fix_all_composes_multiple_rules_on_same_files_cleanly() {
    let dir = TempDir::new().unwrap();
    fs::create_dir_all(dir.path().join(".claude/skills/deploy")).unwrap();
    fs::write(dir.path().join(".claude/skills/deploy/SKILL.md"), "# Deploy steps\n").unwrap();
    fs::write(
        dir.path().join(".claude/settings.json"),
        r#"{
  "permissions": {
    "defaultMode": "bypassPermissions",
    "allow": ["Bash(*)", "Bash(cargo test:*)"]
  }
}
"#,
    )
    .unwrap();
    fs::create_dir_all(dir.path().join(".harness/workflows")).unwrap();
    fs::write(
        dir.path().join(".harness/workflows/ci.md"),
        "---\nname: ci\nloop_frames:\n  - id: f1\n    label: CI Fix\n---\n\n# Loop\n",
    )
    .unwrap();

    let raw0 = diagnose_raw(dir.path(), &DiagnoseRequest::default()).unwrap();
    let plan = hc_doctor::quickfix::generate_fix_all_plan(dir.path(), &raw0).unwrap();
    assert!(plan.changes.len() >= 4);
    apply_transaction(dir.path(), &plan, None).unwrap();

    let raw1 = diagnose_raw(dir.path(), &DiagnoseRequest::default()).unwrap();
    for id in [
        "CTX-001", "CTX-003", "CTX-006", "CTX-010", "SPC-001", "GRD-003", "GRD-005", "LOP-001",
        "LOP-002", "LOP-003", "OBS-001",
    ] {
        assert_eq!(
            raw1.results.iter().find(|r| r.id == id).unwrap().status,
            Status::Pass,
            "{id} should pass after Fix All"
        );
    }
}

#[test]
fn inspector_resolves_json_and_yaml_field_lines() {
    let dir = TempDir::new().unwrap();
    fs::create_dir_all(dir.path().join(".claude")).unwrap();
    fs::write(
        dir.path().join(".claude/settings.json"),
        "{\n  \"model\": \"sonnet\",\n  \"permissions\": {\n    \"defaultMode\": \"bypassPermissions\",\n    \"allow\": [\n      \"Bash(*)\"\n    ]\n  }\n}\n",
    )
    .unwrap();

    let view = hc_doctor::inspector::read_evidence_file_with_field(
        dir.path(),
        ".claude/settings.json",
        Some("permissions.defaultMode"),
    )
    .unwrap();
    assert_eq!(view.resolved_line, Some(4));

    let view2 = hc_doctor::inspector::read_evidence_file_with_field(
        dir.path(),
        ".claude/settings.json",
        Some("permissions.allow[0]"),
    )
    .unwrap();
    assert_eq!(view2.resolved_line, Some(5));
}
