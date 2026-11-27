//! CC Harness Code の中核。画面と AI に依存しない処理を置く。
pub mod apply;
pub mod diff;
pub mod frontmatter;
pub mod layout;
pub mod lint;
pub mod markdown;
pub mod model;
pub mod scan;
pub mod store;
pub mod tokens;
pub mod workflow;

/// リポジトリの HEAD のコミット。git が無ければ None。
pub fn git_head(repo: &std::path::Path) -> Option<String> {
    let out = std::process::Command::new("git")
        .args(["rev-parse", "--short", "HEAD"])
        .current_dir(repo)
        .stderr(std::process::Stdio::null())
        .output()
        .ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

pub fn git_branch(repo: &std::path::Path) -> Option<String> {
    let out = std::process::Command::new("git")
        .args(["rev-parse", "--abbrev-ref", "HEAD"])
        .current_dir(repo)
        .stderr(std::process::Stdio::null())
        .output()
        .ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}
