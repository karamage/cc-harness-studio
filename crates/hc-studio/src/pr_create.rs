//! Diff プレビューの変更案を、ローカルに適用せず GitHub の PR として出す。
//!
//! 開いているリポジトリの作業ツリーと現在のブランチには触れない。
//! ベースブランチから一時的な git worktree を作り、`hc_core::sandbox::write_plan_into_checkout`
//! で書き込み（許可スコープ・内容検証は通常の適用と同じ）、コミット・push・`gh pr create` を行う。

use crate::pr_review::collector;
use crate::pr_review::model::PrReviewPreflight;
use crate::server::{ApiResult, err_resp, extract_locale};
use crate::state::StudioState;
use anyhow::{Context, Result, anyhow, bail};
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::routing::{get, post};
use axum::{Json, Router};
use hc_core::i18n::with_locale;
use hc_core::ir::TransactionPlan;
use hc_core::sandbox::write_plan_into_checkout;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::Arc;

pub fn routes() -> Router<Arc<StudioState>> {
    Router::new()
        .route("/api/transactions/pr-preflight", get(api_pr_preflight))
        .route("/api/transactions/create-pr", post(api_create_pr))
}

#[derive(Debug, Clone, Deserialize)]
pub struct CreatePrRequest {
    pub plan: TransactionPlan,
    pub selected_paths: Vec<String>,
    pub branch: String,
    pub base: String,
    pub title: String,
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub draft: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct CreatePrResult {
    pub url: String,
    pub branch: String,
    pub base: String,
    pub committed_files: Vec<String>,
}

async fn api_pr_preflight(
    State(st): State<Arc<StudioState>>,
    headers: HeaderMap,
) -> ApiResult<PrReviewPreflight> {
    let repo = st.repo_root.read().await.clone();
    let locale = extract_locale(&headers);
    tokio::task::spawn_blocking(move || with_locale(locale, || collector::check_preflight(&repo)))
        .await
        .map(Json)
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e))
}

async fn api_create_pr(
    State(st): State<Arc<StudioState>>,
    Json(req): Json<CreatePrRequest>,
) -> ApiResult<CreatePrResult> {
    if st.auto.is_running() {
        return Err(err_resp(
            StatusCode::CONFLICT,
            "Auto 実行中は PR を作成できません。先に Auto を停止してください。",
        ));
    }
    // 同じ .git を触る操作を直列化する
    let _write_guard = st.write_lock.lock().await;
    let repo = st.repo_root.read().await.clone();
    tokio::task::spawn_blocking(move || create_pr(&repo, &req))
        .await
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e))?
        .map(Json)
        .map_err(|e| err_resp(StatusCode::BAD_REQUEST, format!("{e:#}")))
}

/// git / gh を対話プロンプトなしで実行する（GUI から呼ばれても入力待ちで止まらないようにする）。
fn run(program: &str, dir: &Path, args: &[&str]) -> Result<Output> {
    Command::new(program)
        .args(args)
        .current_dir(dir)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GH_PROMPT_DISABLED", "1")
        .env("NO_COLOR", "1")
        .output()
        .with_context(|| format!("`{program}` を起動できませんでした"))
}

/// 成功時は標準出力を返し、失敗時は標準エラーを含めたエラーにする。
fn run_ok(program: &str, dir: &Path, args: &[&str]) -> Result<String> {
    let out = run(program, dir, args)?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
    } else {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
        let detail = if stderr.is_empty() { stdout } else { stderr };
        bail!("`{program} {}` が失敗しました: {detail}", args.join(" "))
    }
}

fn validate_branch_name(repo: &Path, name: &str, label: &str) -> Result<()> {
    let name = name.trim();
    if name.is_empty() {
        bail!("{label}を入力してください");
    }
    if name.starts_with('-') {
        bail!("{label} `{name}` は `-` で始められません");
    }
    let out = run("git", repo, &["check-ref-format", "--branch", name])?;
    if !out.status.success() {
        bail!("{label} `{name}` はブランチ名として使えません");
    }
    Ok(())
}

/// 一時 worktree の後片付け。push 前に失敗した場合は作ったローカルブランチも消す。
struct WorktreeGuard {
    repo: PathBuf,
    worktree: PathBuf,
    branch: String,
    pushed: bool,
    // worktree の親ディレクトリ。guard と一緒に削除される
    _tmp: tempfile::TempDir,
}

impl Drop for WorktreeGuard {
    fn drop(&mut self) {
        let wt = self.worktree.to_string_lossy().to_string();
        let _ = run("git", &self.repo, &["worktree", "remove", "--force", &wt]);
        let _ = run("git", &self.repo, &["worktree", "prune"]);
        if !self.pushed {
            let _ = run("git", &self.repo, &["branch", "-D", &self.branch]);
        }
    }
}

pub fn create_pr(repo_root: &Path, req: &CreatePrRequest) -> Result<CreatePrResult> {
    let title = req.title.trim();
    if title.is_empty() {
        bail!("PR のタイトルを入力してください");
    }
    if req.selected_paths.is_empty() {
        bail!("PR に含めるファイルが選択されていません");
    }
    if req.plan.id.starts_with("mcp-") {
        bail!("MCP Sync の変更案は PR 作成の対象外です");
    }
    let branch = req.branch.trim();
    let base = req.base.trim();

    let toplevel = PathBuf::from(
        run_ok("git", repo_root, &["rev-parse", "--show-toplevel"])
            .context("開いているフォルダは git リポジトリではありません")?,
    );
    // 開いているフォルダがリポジトリのサブディレクトリでも、同じ相対位置に書き込む
    let prefix = repo_root
        .canonicalize()?
        .strip_prefix(toplevel.canonicalize()?)
        .map(Path::to_path_buf)
        .unwrap_or_default();

    validate_branch_name(&toplevel, branch, "ブランチ名")?;
    validate_branch_name(&toplevel, base, "ベースブランチ")?;
    run_ok("git", &toplevel, &["remote", "get-url", "origin"])
        .context("remote `origin` が設定されていません")?;

    run_ok("git", &toplevel, &["fetch", "origin", base])
        .with_context(|| format!("ベースブランチ origin/{base} を取得できませんでした"))?;
    let local_ref = format!("refs/heads/{branch}");
    if run("git", &toplevel, &["rev-parse", "--verify", "--quiet", &local_ref])?
        .status
        .success()
    {
        bail!("ブランチ `{branch}` はローカルに既にあります。別の名前にしてください");
    }
    let remote_check = run("git", &toplevel, &["ls-remote", "--exit-code", "--heads", "origin", branch])?;
    match remote_check.status.code() {
        Some(0) => bail!("ブランチ `{branch}` は origin に既にあります。別の名前にしてください"),
        Some(2) => {}
        _ => bail!(
            "origin のブランチ一覧を取得できませんでした: {}",
            String::from_utf8_lossy(&remote_check.stderr).trim()
        ),
    }

    let tmp = tempfile::Builder::new().prefix("cc-harness-pr-").tempdir()?;
    let worktree = tmp.path().join("wt");
    let wt_str = worktree.to_string_lossy().to_string();
    let start_point = format!("origin/{base}");
    run_ok(
        "git",
        &toplevel,
        &["worktree", "add", "--no-track", "-b", branch, &wt_str, &start_point],
    )
    .context("一時 worktree を作成できませんでした")?;
    let mut guard = WorktreeGuard {
        repo: toplevel.clone(),
        worktree: worktree.clone(),
        branch: branch.to_string(),
        pushed: false,
        _tmp: tmp,
    };

    let written = write_plan_into_checkout(
        &worktree.join(&prefix),
        &req.plan,
        Some(&req.selected_paths),
    )?;
    let git_paths: Vec<String> = written
        .iter()
        .map(|p| prefix.join(p).to_string_lossy().replace('\\', "/"))
        .collect();

    let mut add_args = vec!["add", "-A", "--"];
    add_args.extend(git_paths.iter().map(String::as_str));
    run_ok("git", &worktree, &add_args)?;
    if run("git", &worktree, &["diff", "--cached", "--quiet"])?.status.success() {
        bail!("ベースブランチ origin/{base} との差分がないため、PR を作成しませんでした");
    }

    let mut commit_args = vec!["commit", "-m", title];
    let description = req.plan.description.trim();
    if !description.is_empty() {
        commit_args.extend(["-m", description]);
    }
    run_ok("git", &worktree, &commit_args).context("コミットに失敗しました")?;

    run_ok("git", &worktree, &["push", "-u", "origin", branch])
        .context("ブランチを push できませんでした")?;
    guard.pushed = true;

    let mut pr_args = vec![
        "pr", "create", "--base", base, "--head", branch, "--title", title, "--body",
        req.body.as_str(),
    ];
    if req.draft {
        pr_args.push("--draft");
    }
    let out = run_ok("gh", &worktree, &pr_args).with_context(|| {
        format!("ブランチ `{branch}` は push 済みですが、PR の作成に失敗しました")
    })?;
    let url = out
        .lines()
        .rev()
        .find(|l| l.trim_start().starts_with("http"))
        .map(|l| l.trim().to_string())
        .ok_or_else(|| anyhow!("gh の出力から PR の URL を読み取れませんでした: {out}"))?;

    drop(guard);
    Ok(CreatePrResult {
        url,
        branch: branch.to_string(),
        base: base.to_string(),
        committed_files: git_paths,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use hc_core::sandbox::build_transaction_plan;
    use std::fs;

    fn git(dir: &Path, args: &[&str]) {
        run_ok("git", dir, args).unwrap();
    }

    /// bare リポジトリを origin にしたローカル環境を作る。
    fn setup() -> (tempfile::TempDir, PathBuf) {
        let tmp = tempfile::tempdir().unwrap();
        let origin = tmp.path().join("origin.git");
        let repo = tmp.path().join("repo");
        fs::create_dir_all(&repo).unwrap();
        git(tmp.path(), &["init", "-q", "--bare", "-b", "main", origin.to_str().unwrap()]);
        git(&repo, &["init", "-q", "-b", "main"]);
        git(&repo, &["config", "user.name", "test"]);
        git(&repo, &["config", "user.email", "test@example.com"]);
        git(&repo, &["config", "commit.gpgsign", "false"]);
        fs::write(repo.join("CLAUDE.md"), "# base\n").unwrap();
        git(&repo, &["add", "-A"]);
        git(&repo, &["commit", "-q", "-m", "init"]);
        git(&repo, &["remote", "add", "origin", origin.to_str().unwrap()]);
        git(&repo, &["push", "-q", "-u", "origin", "main"]);
        (tmp, repo)
    }

    fn request(repo: &Path, branch: &str) -> CreatePrRequest {
        let plan = build_transaction_plan(
            repo,
            "ルール追加",
            "説明",
            vec![(".claude/rules/a.md".into(), "# a\n".into())],
        )
        .unwrap();
        CreatePrRequest {
            selected_paths: vec![".claude/rules/a.md".into()],
            plan,
            branch: branch.into(),
            base: "main".into(),
            title: "ルール追加".into(),
            body: String::new(),
            draft: true,
        }
    }

    #[test]
    fn pushes_branch_without_touching_working_tree() {
        let (_tmp, repo) = setup();
        // gh がない環境でも、push までは完了して PR 作成で失敗することを確認する
        let req = request(&repo, "cc-harness/test-branch");
        let res = create_pr(&repo, &req);
        let remote = run_ok(
            "git",
            &repo,
            &["ls-remote", "--heads", "origin", "cc-harness/test-branch"],
        )
        .unwrap();
        assert!(remote.contains("cc-harness/test-branch"), "push されていること");
        git(&repo, &["fetch", "-q", "origin", "cc-harness/test-branch"]);
        assert_eq!(
            run_ok("git", &repo, &["show", "FETCH_HEAD:.claude/rules/a.md"]).unwrap(),
            "# a"
        );
        assert_eq!(
            run_ok("git", &repo, &["log", "-1", "--format=%s", "FETCH_HEAD"]).unwrap(),
            "ルール追加"
        );
        // 作業ツリーと現在のブランチは変わらない
        assert!(!repo.join(".claude/rules/a.md").exists());
        assert_eq!(run_ok("git", &repo, &["branch", "--show-current"]).unwrap(), "main");
        // 一時 worktree は残らない
        let list = run_ok("git", &repo, &["worktree", "list"]).unwrap();
        assert_eq!(list.lines().count(), 1);
        // gh の有無に関わらず、失敗時は push 済みであることを伝える
        if let Err(e) = res {
            assert!(format!("{e:#}").contains("push 済み"));
        }
    }

    #[test]
    fn base_mismatch_cleans_up_branch_and_worktree() {
        let (_tmp, repo) = setup();
        // ローカルに未コミットの変更がある状態で、その内容を元にした Diff を作る
        fs::write(repo.join("CLAUDE.md"), "# local edit\n").unwrap();
        let plan = build_transaction_plan(
            &repo,
            "t",
            "d",
            vec![("CLAUDE.md".into(), "# new\n".into())],
        )
        .unwrap();
        let req = CreatePrRequest {
            selected_paths: vec!["CLAUDE.md".into()],
            plan,
            ..request(&repo, "cc-harness/mismatch")
        };
        let err = create_pr(&repo, &req).unwrap_err();
        assert!(format!("{err:#}").contains("Diff の元と異なる"));
        let local = run("git", &repo, &["rev-parse", "--verify", "--quiet", "refs/heads/cc-harness/mismatch"]).unwrap();
        assert!(!local.status.success(), "push 前に失敗したらローカルブランチを消す");
        assert_eq!(run_ok("git", &repo, &["worktree", "list"]).unwrap().lines().count(), 1);
    }

    #[test]
    fn rejects_existing_branch_and_invalid_names() {
        let (_tmp, repo) = setup();
        git(&repo, &["branch", "taken"]);
        assert!(create_pr(&repo, &request(&repo, "taken")).is_err());
        assert!(create_pr(&repo, &request(&repo, "-bad")).is_err());
        assert!(create_pr(&repo, &request(&repo, "bad..name")).is_err());
    }
}
