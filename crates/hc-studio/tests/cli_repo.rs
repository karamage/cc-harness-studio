//! `check` / `compile` / `run` が、指定と異なるリポジトリを対象にしないことを確かめる結合テスト。

use std::path::Path;
use std::process::{Command, Output};

fn run_in(cwd: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_cc-harness-studio"))
        .current_dir(cwd)
        .args(args)
        .output()
        .unwrap()
}

fn stdout(out: &Output) -> String {
    String::from_utf8_lossy(&out.stdout).into_owned()
}

/// `CLAUDE.md` だけを持つリポジトリ `demo-repo` を作る。
fn claude_only_repo(parent: &Path) -> std::path::PathBuf {
    let repo = parent.join("demo-repo");
    std::fs::create_dir(&repo).unwrap();
    std::fs::write(repo.join("CLAUDE.md"), "# Demo\n").unwrap();
    repo
}

#[test]
fn check_uses_current_dir_with_only_claude_md() {
    let tmp = tempfile::tempdir().unwrap();
    let out = run_in(&claude_only_repo(tmp.path()), &["check"]);
    assert_eq!(out.status.code(), Some(0));
    assert!(stdout(&out).contains("demo-repo"), "{}", stdout(&out));
}

#[test]
fn check_uses_current_dir_without_harness_assets() {
    let tmp = tempfile::tempdir().unwrap();
    let repo = tmp.path().join("plain-repo");
    std::fs::create_dir(&repo).unwrap();
    let out = run_in(&repo, &["check"]);
    assert_eq!(out.status.code(), Some(0));
    assert!(stdout(&out).contains("plain-repo"), "{}", stdout(&out));
}

#[test]
fn invalid_explicit_path_fails_without_fallback() {
    let tmp = tempfile::tempdir().unwrap();
    let repo = claude_only_repo(tmp.path());
    let cases: &[&[&str]] = &[
        &["check", "no-such-repo"],
        &["--repo", "no-such-repo", "check"],
        &["check", "CLAUDE.md"],
        &["check", "/"],
        &["compile", "no-such-repo"],
        &["run", "no-such-repo", "--workflow", "feature-loop"],
    ];
    for args in cases {
        // 終了コード 2 は「Blocker あり」なので、対象の指定ミスは 1 で区別する
        let out = run_in(&repo, args);
        assert_eq!(out.status.code(), Some(1), "{args:?}");
        assert!(out.stdout.is_empty(), "{args:?}: {}", stdout(&out));
    }
}

#[test]
fn compile_and_run_never_target_the_sample() {
    // feature-loop はサンプルにだけあるワークフロー
    let tmp = tempfile::tempdir().unwrap();
    let repo = claude_only_repo(tmp.path());
    for args in [
        &["compile", "--workflow", "feature-loop"][..],
        &["run", "--workflow", "feature-loop"][..],
    ] {
        let out = run_in(&repo, args);
        assert_eq!(out.status.code(), Some(1), "{args:?}");
        assert!(out.stdout.is_empty(), "{args:?}: {}", stdout(&out));
    }
}
