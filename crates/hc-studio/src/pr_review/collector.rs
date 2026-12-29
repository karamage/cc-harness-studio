//! 対象リポジトリの GitHub PR 収集（`gh api graphql`）・環境チェック・既存チェック資産インベントリ・デモデータ生成。

use super::model::{
    PrReviewPreflight, RawIssueComment, RawLinkedIssue, RawPullRequest, RawReview, RawReviewComment,
    RepoCheckInventory,
};
use anyhow::{Context, Result, anyhow, bail};
use chrono::{DateTime, Duration, Utc};
use hc_core::i18n::{current_locale, tr};
use hc_core::scan::scan_repository;
use hc_runtime::claude_cli::find_claude;
use regex::Regex;
use serde_json::Value;
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use std::process::Command;

const GRAPHQL_PR_QUERY: &str = r#"
query($owner: String!, $name: String!, $cursor: String) {
  repository(owner: $owner, name: $name) {
    pullRequests(first: 25, after: $cursor, orderBy: { field: UPDATED_AT, direction: DESC }) {
      pageInfo {
        hasNextPage
        endCursor
      }
      nodes {
        number
        title
        url
        state
        body
        createdAt
        updatedAt
        mergedAt
        additions
        deletions
        changedFiles
        headRefName
        labels(first: 20) {
          nodes {
            name
          }
        }
        closingIssuesReferences(first: 3) {
          nodes {
            number
            title
            body
            labels(first: 20) {
              nodes {
                name
              }
            }
          }
        }
        author {
          login
          __typename
        }
        files(first: 50) {
          nodes {
            path
          }
        }
        reviews(first: 30) {
          nodes {
            state
            body
            submittedAt
            author {
              login
              __typename
            }
          }
        }
        reviewThreads(first: 40) {
          nodes {
            isResolved
            path
            line
            originalLine
            comments(first: 10) {
              nodes {
                body
                createdAt
                path
                line
                originalLine
                author {
                  login
                  __typename
                }
              }
            }
          }
        }
        comments(first: 30) {
          nodes {
            body
            createdAt
            author {
              login
              __typename
            }
          }
        }
        commits(last: 1) {
          nodes {
            commit {
              statusCheckRollup {
                state
                contexts(first: 30) {
                  nodes {
                    __typename
                    ... on CheckRun {
                      name
                      conclusion
                      status
                    }
                    ... on StatusContext {
                      context
                      state
                    }
                  }
                }
              }
            }
          }
        }
      }
    }
  }
}
"#;

/// Git remote URL から `(host, owner/repo)` を抽出する。
pub fn parse_git_remote_url(raw_url: &str) -> Option<(String, String)> {
    let trimmed = raw_url.trim();
    if trimmed.is_empty() {
        return None;
    }

    // 1. SCP 形式: git@github.com:owner/repo.git
    let scp_re = Regex::new(r"^(?:[^@]+@)?([^:/\s]+):([^/\s]+/[^/\s]+?)(?:\.git)?/?$").ok()?;
    if let Some(caps) = scp_re.captures(trimmed) {
        let host = caps.get(1)?.as_str().to_string();
        let slug = caps.get(2)?.as_str().trim_end_matches(".git").to_string();
        if is_valid_slug(&slug) {
            return Some((host, slug));
        }
    }

    // 2. HTTPS / SSH URL 形式: https://github.com/owner/repo.git または ssh://git@github.com/owner/repo.git
    let url_re =
        Regex::new(r"^(?:https?|ssh|git)://(?:[^@/\s]+@)?([^:/\s]+)(?::\d+)?/([^/\s]+/[^/\s]+?)(?:\.git)?/?$")
            .ok()?;
    if let Some(caps) = url_re.captures(trimmed) {
        let host = caps.get(1)?.as_str().to_string();
        let slug = caps.get(2)?.as_str().trim_end_matches(".git").to_string();
        if is_valid_slug(&slug) {
            return Some((host, slug));
        }
    }

    None
}

pub fn is_valid_slug(slug: &str) -> bool {
    let parts: Vec<&str> = slug.split('/').collect();
    if parts.len() != 2 {
        return false;
    }
    parts.iter().all(|p| {
        !p.is_empty()
            && !p.contains("..")
            && p.chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    })
}

/// 対象リポジトリの `origin`（または最初の remote）から GitHub リポジトリ情報を検出する。
pub fn detect_github_remote(repo_root: &Path) -> Option<(String, String)> {
    if let Ok(out) = Command::new("git")
        .args(["remote", "get-url", "origin"])
        .current_dir(repo_root)
        .output()
    {
        if out.status.success() {
            let url = String::from_utf8_lossy(&out.stdout);
            if let Some(parsed) = parse_git_remote_url(&url) {
                return Some(parsed);
            }
        }
    }

    // origin がない場合は最初に見つかった remote を使う
    let out = Command::new("git")
        .args(["remote", "-v"])
        .current_dir(repo_root)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    for line in String::from_utf8_lossy(&out.stdout).lines() {
        if let Some(url) = line.split_whitespace().nth(1) {
            if let Some(parsed) = parse_git_remote_url(url) {
                return Some(parsed);
            }
        }
    }
    None
}

fn detect_default_branch(repo_root: &Path) -> Option<String> {
    if let Ok(out) = Command::new("git")
        .args(["symbolic-ref", "--short", "refs/remotes/origin/HEAD"])
        .current_dir(repo_root)
        .output()
    {
        if out.status.success() {
            let raw = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if let Some(branch) = raw.strip_prefix("origin/") {
                return Some(branch.to_string());
            }
            if !raw.is_empty() {
                return Some(raw);
            }
        }
    }
    let out = Command::new("git")
        .args(["rev-parse", "--abbrev-ref", "HEAD"])
        .current_dir(repo_root)
        .output()
        .ok()?;
    if out.status.success() {
        let b = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if !b.is_empty() && b != "HEAD" {
            return Some(b);
        }
    }
    None
}

/// 環境前提条件チェック（git / gh / 認証状態 / remote / claude CLI）。
pub fn check_preflight(repo_root: &Path) -> PrReviewPreflight {
    let mut warnings = Vec::new();

    let git_available = Command::new("git")
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success());

    let remote = if git_available {
        detect_github_remote(repo_root)
    } else {
        None
    };
    let remote_host = remote.as_ref().map(|(h, _)| h.clone());
    let detected_repo = remote.as_ref().map(|(_, s)| s.clone());
    let default_branch = if git_available {
        detect_default_branch(repo_root)
    } else {
        None
    };

    let gh_available = Command::new("gh")
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success());

    let mut gh_authenticated = false;
    let mut gh_user = None;

    if gh_available {
        let mut auth_cmd = Command::new("gh");
        auth_cmd.args(["auth", "status"]);
        if let Some(host) = remote_host.as_deref().filter(|h| *h != "github.com") {
            auth_cmd.args(["--hostname", host]);
        }
        if let Ok(out) = auth_cmd.output() {
            if out.status.success() {
                gh_authenticated = true;
                let combined = format!(
                    "{}\n{}",
                    String::from_utf8_lossy(&out.stdout),
                    String::from_utf8_lossy(&out.stderr)
                );
                let user_re = Regex::new(r"Logged in to [^\s]+ account ([^\s(]+)").ok();
                if let Some(re) = user_re {
                    if let Some(c) = re.captures(&combined) {
                        gh_user = c.get(1).map(|m| m.as_str().to_string());
                    }
                }
            } else {
                warnings.push(
                    tr(
                        "`gh` CLI が未ログインです。ターミナルで `gh auth login` を実行すると対象リポジトリのPRを自動取得できます。",
                        "The `gh` CLI is not logged in. Run `gh auth login` in a terminal to fetch the target repository's PRs automatically.",
                    )
                        .into(),
                );
            }
        }
    } else {
        warnings.push(
            tr(
                "GitHub CLI (`gh`) が見つかりません。`brew install gh && gh auth login` で導入するか、デモデータ・JSONインポートを利用してください。",
                "GitHub CLI (`gh`) was not found. Install it with `brew install gh && gh auth login`, or use demo data or JSON import.",
            )
                .into(),
        );
    }

    if detected_repo.is_none() {
        warnings.push(
            tr(
                "Git リモートから GitHub リポジトリ (`owner/repo`) を自動検出できませんでした。対象リポジトリを手動入力するか、デモデータで試せます。",
                "Could not detect a GitHub repository (`owner/repo`) from the Git remote. Enter the target repository manually, or try demo data.",
            )
                .into(),
        );
    }

    let claude_issue = find_claude(current_locale()).err().map(|e| e.to_string());

    PrReviewPreflight {
        git_available,
        gh_available,
        gh_authenticated,
        gh_user,
        detected_repo,
        remote_host,
        default_branch,
        claude_available: claude_issue.is_none(),
        claude_issue,
        warnings,
    }
}

/// 対象リポジトリに既に存在する CI / Linter / Test / ハーネス資産をスキャンする。
pub fn scan_repo_inventory(repo_root: &Path) -> RepoCheckInventory {
    let mut languages = BTreeSet::new();
    let mut ci_workflows = BTreeSet::new();
    let mut linters = BTreeSet::new();
    let mut test_runners = BTreeSet::new();
    let mut harness_hooks = BTreeSet::new();
    let mut harness_rules = BTreeSet::new();

    // 1. 言語・ビルド設定・Linter・テストランナー
    if repo_root.join("Cargo.toml").is_file() {
        languages.insert("Rust".to_string());
        test_runners.insert("cargo test".to_string());
        if repo_root.join("rustfmt.toml").is_file() || repo_root.join(".rustfmt.toml").is_file() {
            linters.insert("rustfmt".to_string());
        }
        if repo_root.join("clippy.toml").is_file() || repo_root.join(".clippy.toml").is_file() {
            linters.insert("clippy".to_string());
        }
    }

    // ルートまたは 1 階層下の package.json（モノレポ / ui/ 対応）を確認
    let mut pkg_paths = Vec::new();
    if repo_root.join("package.json").is_file() {
        pkg_paths.push(repo_root.join("package.json"));
    }
    if let Ok(entries) = fs::read_dir(repo_root) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir() {
                let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
                if matches!(name, ".git" | "node_modules" | "target" | "dist" | "build") {
                    continue;
                }
                let sub_pkg = p.join("package.json");
                if sub_pkg.is_file() {
                    pkg_paths.push(sub_pkg);
                }
            }
        }
    }
    for pkg_path in pkg_paths {
        if let Ok(raw) = fs::read_to_string(&pkg_path) {
            if let Ok(val) = serde_json::from_str::<Value>(&raw) {
                languages.insert("TypeScript / JavaScript".to_string());
                let all_deps = collect_package_json_keys(&val);
                if all_deps.iter().any(|k| k == "typescript") {
                    linters.insert("tsc (TypeScript)".to_string());
                }
                if all_deps.iter().any(|k| k.contains("eslint")) {
                    linters.insert("ESLint".to_string());
                }
                if all_deps.iter().any(|k| k.contains("biome")) {
                    linters.insert("Biome".to_string());
                }
                if all_deps.iter().any(|k| k == "prettier") {
                    linters.insert("Prettier".to_string());
                }
                if all_deps.iter().any(|k| k == "vitest") {
                    test_runners.insert("Vitest".to_string());
                }
                if all_deps.iter().any(|k| k == "jest") {
                    test_runners.insert("Jest".to_string());
                }
                if all_deps.iter().any(|k| k.contains("playwright")) {
                    test_runners.insert("Playwright".to_string());
                }
                if all_deps.iter().any(|k| k == "husky" || k == "lint-staged") {
                    linters.insert("husky / lint-staged".to_string());
                }
            }
        }
    }

    if repo_root.join("pyproject.toml").is_file() || repo_root.join("requirements.txt").is_file() {
        languages.insert("Python".to_string());
        if let Ok(raw) = fs::read_to_string(repo_root.join("pyproject.toml")) {
            let lower = raw.to_ascii_lowercase();
            if lower.contains("ruff") {
                linters.insert("Ruff".to_string());
            }
            if lower.contains("mypy") || lower.contains("pyright") {
                linters.insert("mypy / pyright".to_string());
            }
            if lower.contains("pytest") {
                test_runners.insert("pytest".to_string());
            }
        }
    }
    if repo_root.join("go.mod").is_file() {
        languages.insert("Go".to_string());
        test_runners.insert("go test".to_string());
        if repo_root.join(".golangci.yml").is_file() || repo_root.join(".golangci.yaml").is_file() {
            linters.insert("golangci-lint".to_string());
        }
    }
    if repo_root.join(".pre-commit-config.yaml").is_file() {
        linters.insert("pre-commit".to_string());
    }
    if repo_root.join("lefthook.yml").is_file() {
        linters.insert("lefthook".to_string());
    }
    if repo_root.join("biome.json").is_file() || repo_root.join("biome.jsonc").is_file() {
        linters.insert("Biome".to_string());
    }
    for f in [
        "eslint.config.js",
        "eslint.config.mjs",
        "eslint.config.ts",
        ".eslintrc.json",
        ".eslintrc.js",
    ] {
        if repo_root.join(f).is_file() {
            linters.insert("ESLint".to_string());
        }
    }

    // 2. GitHub Actions ワークフローと中身のツール検出
    let wf_dir = repo_root.join(".github/workflows");
    if let Ok(entries) = fs::read_dir(&wf_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
            if matches!(ext, "yml" | "yaml") {
                if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                    ci_workflows.insert(format!(".github/workflows/{name}"));
                }
                if let Ok(body) = fs::read_to_string(&path) {
                    let lower = body.to_ascii_lowercase();
                    if lower.contains("clippy") {
                        linters.insert("clippy (CI)".to_string());
                    }
                    if lower.contains("cargo fmt") || lower.contains("rustfmt") {
                        linters.insert("rustfmt (CI)".to_string());
                    }
                    if lower.contains("eslint") {
                        linters.insert("ESLint (CI)".to_string());
                    }
                    if lower.contains("biome") {
                        linters.insert("Biome (CI)".to_string());
                    }
                    if lower.contains("tsc") {
                        linters.insert("tsc (CI)".to_string());
                    }
                    if lower.contains("ruff") {
                        linters.insert("Ruff (CI)".to_string());
                    }
                    if lower.contains("cargo test") {
                        test_runners.insert("cargo test (CI)".to_string());
                    }
                    if lower.contains("npm test")
                        || lower.contains("pnpm test")
                        || lower.contains("vitest")
                        || lower.contains("jest")
                    {
                        test_runners.insert("JS/TS tests (CI)".to_string());
                    }
                    if lower.contains("pytest") {
                        test_runners.insert("pytest (CI)".to_string());
                    }
                }
            }
        }
    }

    // 3. PR テンプレート・CODEOWNERS・Spec/Prose
    let has_pr_template = repo_root.join(".github/pull_request_template.md").is_file()
        || repo_root.join(".github/PULL_REQUEST_TEMPLATE.md").is_file()
        || repo_root.join(".github/PULL_REQUEST_TEMPLATE").is_dir();

    let has_codeowners = repo_root.join(".github/CODEOWNERS").is_file()
        || repo_root.join("CODEOWNERS").is_file()
        || repo_root.join("docs/CODEOWNERS").is_file();

    let has_specs = !hc_spec::workspace::list_spec_files(repo_root).is_empty()
        || !hc_prose::workspace::list_files(repo_root).is_empty();

    // 4. ハーネス設定（hc-core スキャン結果）
    if let Ok(graph) = scan_repository(repo_root) {
        for hook in &graph.hooks {
            harness_hooks.insert(format!("{}: {}", hook.stage.as_str(), hook.command));
        }
        for ctx in &graph.contexts {
            harness_rules.insert(ctx.rel_path.clone());
        }
    }

    RepoCheckInventory {
        languages: languages.into_iter().collect(),
        ci_workflows: ci_workflows.into_iter().collect(),
        linters: linters.into_iter().collect(),
        test_runners: test_runners.into_iter().collect(),
        harness_hooks: harness_hooks.into_iter().collect(),
        harness_rules: harness_rules.into_iter().collect(),
        has_pr_template,
        has_codeowners,
        has_specs,
    }
}

fn collect_package_json_keys(val: &Value) -> Vec<String> {
    let mut keys = Vec::new();
    for section in ["dependencies", "devDependencies", "scripts"] {
        if let Some(obj) = val.get(section).and_then(|v| v.as_object()) {
            for (k, v) in obj {
                keys.push(k.to_ascii_lowercase());
                if section == "scripts" {
                    if let Some(s) = v.as_str() {
                        keys.push(s.to_ascii_lowercase());
                    }
                }
            }
        }
    }
    keys
}

/// `gh api graphql` を用いて対象 GitHub リポジトリの直近 `days` 日の PR とレビューコメントを取得する。
pub fn fetch_github_prs(
    repo_root: &Path,
    repo_slug: &str,
    days: u32,
    max_prs: usize,
) -> Result<Vec<RawPullRequest>> {
    let slug = repo_slug.trim();
    if !is_valid_slug(slug) {
        bail!("{}", trf!("リポジトリ指定 `{slug}` の形式が不正です (`owner/repo` 形式で指定してください)", "Invalid repository `{slug}` (use the `owner/repo` format)"));
    }
    let (owner, name) = slug
        .split_once('/')
        .ok_or_else(|| anyhow!("invalid repo slug"))?;

    let remote_host = detect_github_remote(repo_root)
        .filter(|(_, s)| s.eq_ignore_ascii_case(slug))
        .map(|(h, _)| h);

    let cutoff = Utc::now() - Duration::days(i64::from(days.max(1)));
    let mut collected = Vec::new();
    let mut cursor: Option<String> = None;

    for _page in 0..8 {
        if collected.len() >= max_prs {
            break;
        }
        let mut cmd = Command::new("gh");
        cmd.args(["api", "graphql", "-f", &format!("query={GRAPHQL_PR_QUERY}")])
            .args(["-F", &format!("owner={owner}")])
            .args(["-F", &format!("name={name}")]);
        if let Some(ref cur) = cursor {
            cmd.args(["-F", &format!("cursor={cur}")]);
        }
        if let Some(host) = remote_host.as_deref().filter(|h| *h != "github.com") {
            cmd.args(["--hostname", host]);
        }

        let output = cmd
            .output()
            .context(tr(
                "`gh` CLI の起動に失敗しました。GitHub CLI がインストールされているか確認してください。",
                "Failed to start the `gh` CLI. Check that GitHub CLI is installed.",
            ))?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
            if stderr.contains("not logged") || stderr.contains("auth login") {
                bail!("{}", trf!("GitHub CLI が未ログインです。`gh auth login` を実行してください。({stderr})", "GitHub CLI is not logged in. Run `gh auth login`. ({stderr})"));
            }
            if stderr.contains("Could not resolve to a Repository") {
                bail!("{}", trf!(
                    "リポジトリ `{slug}` にアクセスできません。名前・権限・SSO認可を確認してください。({stderr})",
                    "Cannot access repository `{slug}`. Check its name, your permissions and SSO authorization. ({stderr})"
                ));
            }
            bail!("{}", trf!("GitHub API からの PR 取得に失敗しました: {stderr}", "Failed to fetch PRs from the GitHub API: {stderr}"));
        }

        let root: Value =
            serde_json::from_slice(&output.stdout).context(tr("GitHub GraphQL 応答の JSON 解析に失敗", "Failed to parse the GitHub GraphQL response as JSON"))?;
        if let Some(errors) = root.get("errors").and_then(|v| v.as_array()) {
            if !errors.is_empty() {
                let msg = errors
                    .iter()
                    .filter_map(|e| e.get("message").and_then(|m| m.as_str()))
                    .collect::<Vec<_>>()
                    .join("; ");
                bail!("{}", trf!("GitHub GraphQL エラー: {msg}", "GitHub GraphQL error: {msg}"));
            }
        }

        let pr_conn = root
            .pointer("/data/repository/pullRequests")
            .ok_or_else(|| anyhow!("{}", trf!("GitHub 応答に pullRequests が含まれていません", "The GitHub response does not contain pullRequests")))?;

        let nodes = pr_conn
            .get("nodes")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();

        if nodes.is_empty() {
            break;
        }

        let mut reached_older = false;
        for node in nodes {
            let Some(pr) = parse_graphql_pr(&node) else {
                continue;
            };
            // UPDATED_AT 降順で並ぶため、updated_at が期間より古ければ以降も期間外
            if let Ok(updated) = DateTime::parse_from_rfc3339(&pr.updated_at) {
                if updated.with_timezone(&Utc) < cutoff {
                    reached_older = true;
                    break;
                }
            }
            // 作成日・マージ日・更新日のいずれかが期間内であれば採用
            let in_window = is_within_cutoff(&pr.created_at, cutoff)
                || pr
                    .merged_at
                    .as_deref()
                    .is_some_and(|m| is_within_cutoff(m, cutoff))
                || is_within_cutoff(&pr.updated_at, cutoff);
            if in_window {
                collected.push(pr);
                if collected.len() >= max_prs {
                    break;
                }
            }
        }

        if reached_older || collected.len() >= max_prs {
            break;
        }

        let has_next = pr_conn
            .pointer("/pageInfo/hasNextPage")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        cursor = pr_conn
            .pointer("/pageInfo/endCursor")
            .and_then(|v| v.as_str())
            .map(ToString::to_string);
        if !has_next || cursor.is_none() {
            break;
        }
    }

    Ok(collected)
}

fn is_within_cutoff(ts: &str, cutoff: DateTime<Utc>) -> bool {
    DateTime::parse_from_rfc3339(ts)
        .map(|dt| dt.with_timezone(&Utc) >= cutoff)
        .unwrap_or(false)
}

fn is_bot_actor(author_val: Option<&Value>, login: &str) -> bool {
    let typename = author_val
        .and_then(|v| v.get("__typename"))
        .and_then(|v| v.as_str())
        .unwrap_or("");
    if typename.eq_ignore_ascii_case("Bot") {
        return true;
    }
    let lower = login.to_ascii_lowercase();
    lower.ends_with("[bot]")
        || lower.ends_with("-bot")
        || matches!(
            lower.as_str(),
            "dependabot"
                | "renovate"
                | "codecov"
                | "github-actions"
                | "vercel"
                | "netlify"
                | "sonarcloud"
                | "coderabbitai"
                | "copilot-pull-request-reviewer"
        )
}

fn parse_labels(node: &Value) -> Vec<String> {
    node.pointer("/labels/nodes")
        .and_then(|v| v.as_array())
        .into_iter()
        .flatten()
        .filter_map(|l| l.get("name")?.as_str().map(ToString::to_string))
        .collect()
}

fn parse_graphql_pr(node: &Value) -> Option<RawPullRequest> {
    let number = node.get("number")?.as_u64()?;
    let title = node.get("title")?.as_str()?.to_string();
    let url = node.get("url")?.as_str().unwrap_or("").to_string();
    let state = node.get("state")?.as_str().unwrap_or("OPEN").to_string();
    let body = node.get("body").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let created_at = node.get("createdAt")?.as_str()?.to_string();
    let updated_at = node.get("updatedAt")?.as_str()?.to_string();
    let merged_at = node
        .get("mergedAt")
        .and_then(|v| v.as_str())
        .map(ToString::to_string);
    let additions = node.get("additions").and_then(|v| v.as_u64()).unwrap_or(0);
    let deletions = node.get("deletions").and_then(|v| v.as_u64()).unwrap_or(0);
    let changed_files = node
        .get("changedFiles")
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    let author = node
        .pointer("/author/login")
        .and_then(|v| v.as_str())
        .unwrap_or("ghost")
        .to_string();

    let files = node
        .pointer("/files/nodes")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|f| f.get("path").and_then(|p| p.as_str()).map(ToString::to_string))
                .collect()
        })
        .unwrap_or_default();

    // Reviews
    let reviews = node
        .pointer("/reviews/nodes")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|r| {
                    let author_val = r.get("author");
                    let login = author_val
                        .and_then(|a| a.get("login"))
                        .and_then(|s| s.as_str())
                        .unwrap_or("ghost")
                        .to_string();
                    let is_bot = is_bot_actor(author_val, &login);
                    Some(RawReview {
                        author: login,
                        is_bot,
                        state: r
                            .get("state")
                            .and_then(|s| s.as_str())
                            .unwrap_or("COMMENTED")
                            .to_string(),
                        body: r
                            .get("body")
                            .and_then(|s| s.as_str())
                            .unwrap_or("")
                            .to_string(),
                        submitted_at: r
                            .get("submittedAt")
                            .and_then(|s| s.as_str())
                            .unwrap_or(&updated_at)
                            .to_string(),
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    // ReviewThreads -> comments
    let mut review_comments = Vec::new();
    if let Some(threads) = node.pointer("/reviewThreads/nodes").and_then(|v| v.as_array()) {
        for thread in threads {
            let resolved = thread.get("isResolved").and_then(|v| v.as_bool());
            let thread_path = thread
                .get("path")
                .and_then(|v| v.as_str())
                .map(ToString::to_string);
            let thread_line = thread
                .get("line")
                .and_then(|v| v.as_u64())
                .or_else(|| thread.get("originalLine").and_then(|v| v.as_u64()));

            if let Some(comments) = thread.pointer("/comments/nodes").and_then(|v| v.as_array()) {
                // スレッド内の最初の指摘コメント（および別レビュアーの追加指摘）を取り込む
                for (idx, c) in comments.iter().enumerate() {
                    let author_val = c.get("author");
                    let login = author_val
                        .and_then(|a| a.get("login"))
                        .and_then(|s| s.as_str())
                        .unwrap_or("ghost")
                        .to_string();
                    let is_bot = is_bot_actor(author_val, &login);
                    let c_body = c.get("body").and_then(|s| s.as_str()).unwrap_or("").to_string();
                    // 2件目以降で PR 作成者の返答（「修正しました」等）は指摘の重複を避けるため除外
                    if idx > 0 && login.eq_ignore_ascii_case(&author) {
                        continue;
                    }
                    review_comments.push(RawReviewComment {
                        author: login,
                        is_bot,
                        body: c_body,
                        path: c
                            .get("path")
                            .and_then(|v| v.as_str())
                            .map(ToString::to_string)
                            .or_else(|| thread_path.clone()),
                        line: c
                            .get("line")
                            .and_then(|v| v.as_u64())
                            .or_else(|| c.get("originalLine").and_then(|v| v.as_u64()))
                            .or(thread_line),
                        created_at: c
                            .get("createdAt")
                            .and_then(|s| s.as_str())
                            .unwrap_or(&updated_at)
                            .to_string(),
                        resolved,
                    });
                }
            }
        }
    }

    // Issue comments
    let issue_comments = node
        .pointer("/comments/nodes")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|c| {
                    let author_val = c.get("author");
                    let login = author_val
                        .and_then(|a| a.get("login"))
                        .and_then(|s| s.as_str())
                        .unwrap_or("ghost")
                        .to_string();
                    let is_bot = is_bot_actor(author_val, &login);
                    Some(RawIssueComment {
                        author: login,
                        is_bot,
                        body: c
                            .get("body")
                            .and_then(|s| s.as_str())
                            .unwrap_or("")
                            .to_string(),
                        created_at: c
                            .get("createdAt")
                            .and_then(|s| s.as_str())
                            .unwrap_or(&updated_at)
                            .to_string(),
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    // この PR がクローズする Issue
    let linked_issues = node
        .pointer("/closingIssuesReferences/nodes")
        .and_then(|v| v.as_array())
        .into_iter()
        .flatten()
        .filter_map(|i| {
            Some(RawLinkedIssue {
                number: i.get("number")?.as_u64()?,
                title: i.get("title")?.as_str()?.to_string(),
                body: i.get("body").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                labels: parse_labels(i),
            })
        })
        .collect();

    // CI statusCheckRollup
    let rollup = node.pointer("/commits/nodes/0/commit/statusCheckRollup");
    let ci_status = rollup
        .and_then(|r| r.get("state"))
        .and_then(|s| s.as_str())
        .map(|s| match s {
            "SUCCESS" => "success",
            "FAILURE" | "ERROR" => "failure",
            "PENDING" | "EXPECTED" => "pending",
            _ => "none",
        })
        .unwrap_or("none")
        .to_string();

    let mut ci_checks = Vec::new();
    if let Some(contexts) = rollup
        .and_then(|r| r.pointer("/contexts/nodes"))
        .and_then(|v| v.as_array())
    {
        for ctx in contexts {
            if let Some(n) = ctx.get("name").and_then(|s| s.as_str()) {
                ci_checks.push(n.to_string());
            } else if let Some(n) = ctx.get("context").and_then(|s| s.as_str()) {
                ci_checks.push(n.to_string());
            }
        }
    }

    Some(RawPullRequest {
        number,
        title,
        url,
        state,
        author,
        body,
        created_at,
        updated_at,
        merged_at,
        additions,
        deletions,
        changed_files,
        files,
        ci_status,
        ci_checks,
        reviews,
        review_comments,
        issue_comments,
        labels: parse_labels(node),
        head_ref: node
            .get("headRefName")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        linked_issues,
    })
}

/// GitHub 未認証や PR 0 件のリポジトリでも全機能を即座に体験できるリアルな直近30日サンプルデータ。
pub fn build_demo_dataset(repo_slug: &str) -> Vec<RawPullRequest> {
    let now = Utc::now();
    let ts = |days_ago: i64| (now - Duration::days(days_ago)).to_rfc3339();
    let pr_url = |n: u64| format!("https://github.com/{repo_slug}/pull/{n}");

    vec![
        RawPullRequest {
            number: 415,
            title: tr(
                "hotfix(billing): 取消明細がある請求の詳細画面が 500 になる障害を修正",
                "hotfix(billing): fix 500 on the detail page of invoices with cancelled lines",
            ).into(),
            url: pr_url(415),
            state: "MERGED".into(),
            author: "yuta-be".into(),
            body: tr(
                "## 影響\n取消明細を含む請求の詳細画面が約 40 分間開けなかった\n\n## 原因\n取消明細の `customer` が null になる場合を確認せず `customer!.name` を参照していた",
                "## Impact\nThe detail page of invoices with cancelled lines could not be opened for about 40 minutes\n\n## Cause\nReferenced `customer!.name` without checking that `customer` can be null on cancelled lines",
            ).into(),
            created_at: ts(1),
            updated_at: ts(1),
            merged_at: Some(ts(1)),
            additions: 12,
            deletions: 3,
            changed_files: 2,
            files: vec![
                "src/billing/invoice_detail.test.ts".into(),
                "src/billing/invoice_detail.ts".into(),
            ],
            ci_status: "success".into(),
            ci_checks: vec!["typecheck".into(), "unit-test".into()],
            reviews: vec![],
            review_comments: vec![],
            issue_comments: vec![],
            labels: vec!["incident".into()],
            head_ref: "hotfix/invoice-detail".into(),
            linked_issues: vec![],
        },
        RawPullRequest {
            number: 403,
            title: tr(
                "fix(report): 月次集計から月初のデータが抜ける不具合を修正",
                "fix(report): fix monthly report missing data from the first day of the month",
            ).into(),
            url: pr_url(403),
            state: "MERGED".into(),
            author: "mika-fe".into(),
            body: "Closes #398".into(),
            created_at: ts(11),
            updated_at: ts(10),
            merged_at: Some(ts(10)),
            additions: 20,
            deletions: 6,
            changed_files: 1,
            files: vec!["src/report/monthly.ts".into()],
            ci_status: "success".into(),
            ci_checks: vec!["typecheck".into(), "unit-test".into()],
            reviews: vec![],
            review_comments: vec![],
            issue_comments: vec![],
            labels: vec![],
            head_ref: "fix/monthly-report".into(),
            linked_issues: vec![RawLinkedIssue {
                number: 398,
                title: tr("月次集計が 1 日ずれる", "Monthly report is shifted by a day").into(),
                body: tr(
                    "## 原因\n集計開始日時を日本時間ではなく UTC で作っている",
                    "## Cause\nWrong time zone: the start of the report period is created in UTC instead of JST",
                ).into(),
                labels: vec!["bug".into()],
            }],
        },
        RawPullRequest {
            number: 412,
            title: tr(
                "feat(billing): 請求CSVに取消明細フィルタを追加",
                "feat(billing): add a cancelled line filter to the invoice CSV",
            ).into(),
            url: pr_url(412),
            state: "MERGED".into(),
            author: "kenji-dev".into(),
            body: tr(
                "## 変更概要\n取消済み請求をCSVから除外\n\n## 確認チェック\n- [x] ローカルでCSV出力を手動で開いて合計金額を電卓で検算した\n- [x] .env.example の差分を目視確認した",
                "## Summary\nExclude cancelled invoices from the CSV\n\n## Checks\n- [x] Manually opened the CSV output locally and verified the total with a calculator\n- [x] Visually checked the .env.example diff",
            ).into(),
            created_at: ts(2),
            updated_at: ts(1),
            merged_at: Some(ts(1)),
            additions: 142,
            deletions: 18,
            changed_files: 4,
            files: vec![
                "src/billing/csv_export.ts".into(),
                "src/billing/types.ts".into(),
            ],
            ci_status: "success".into(),
            ci_checks: vec!["typecheck".into(), "unit-test".into()],
            reviews: vec![RawReview {
                author: "sato-lead".into(),
                is_bot: false,
                state: "CHANGES_REQUESTED".into(),
                body: tr(
                    "取消行の除外と合計金額の一致をテストで担保してください。毎回レビューで手計算するのは限界です。",
                    "Please add tests that cover excluding cancelled rows and matching the total. We cannot keep recalculating this in every review.",
                ).into(),
                submitted_at: ts(2),
            }],
            review_comments: vec![
                RawReviewComment {
                    author: "sato-lead".into(),
                    is_bot: false,
                    body: tr(
                        "ここ `any` 型が使われています。`InvoiceRow` 型を明示してください（`any` 禁止ルール）。",
                        "This uses the `any` type. Please specify the `InvoiceRow` type (`any` is not allowed).",
                    ).into(),
                    path: Some("src/billing/csv_export.ts".into()),
                    line: Some(48),
                    created_at: ts(2),
                    resolved: Some(true),
                },
                RawReviewComment {
                    author: "sato-lead".into(),
                    is_bot: false,
                    body: tr(
                        "境界値テストが抜けています。確定1,000円＋取消300円で合計1,000円になる回帰テストを追加してください。",
                        "A boundary value case is missing. Please add a regression test where 1,000 yen confirmed + 300 yen cancelled gives a total of 1,000 yen.",
                    ).into(),
                    path: Some("src/billing/csv_export.ts".into()),
                    line: Some(72),
                    created_at: ts(2),
                    resolved: Some(true),
                },
            ],
            issue_comments: vec![],
            labels: vec![],
            head_ref: String::new(),
            linked_issues: vec![],
        },
        RawPullRequest {
            number: 409,
            title: tr("fix(api): 請求詳細APIのエラーハンドリング修正", "fix(api): fix error handling in the invoice detail API").into(),
            url: pr_url(409),
            state: "MERGED".into(),
            author: "mika-fe".into(),
            body: tr(
                "## 変更概要\nAPI失敗時のリトライ\n\n## 確認チェック\n- [x] ローカルでCSV出力を手動で開いて合計金額を電卓で検算した",
                "## Summary\nRetry when the API fails\n\n## Checks\n- [x] Manually opened the CSV output locally and verified the total with a calculator",
            ).into(),
            created_at: ts(5),
            updated_at: ts(4),
            merged_at: Some(ts(4)),
            additions: 88,
            deletions: 12,
            changed_files: 3,
            files: vec!["src/api/invoices.ts".into(), "src/billing/csv_export.ts".into()],
            ci_status: "success".into(),
            ci_checks: vec!["typecheck".into(), "unit-test".into()],
            reviews: vec![RawReview {
                author: "tanaka-sr".into(),
                is_bot: false,
                state: "CHANGES_REQUESTED".into(),
                body: tr(
                    "catch ブロックでエラーを握りつぶしているので、必ず構造化ログを出して呼び出し元へ返してください。",
                    "The catch block swallows the error. Always write a structured log and return the error to the caller.",
                ).into(),
                submitted_at: ts(5),
            }],
            review_comments: vec![
                RawReviewComment {
                    author: "tanaka-sr".into(),
                    is_bot: false,
                    body: tr(
                        "ここも `catch (e) {}` でエラーを握りつぶしています。エラーハンドリングとログ出力を漏らさないでください。",
                        "`catch (e) {}` swallows the error here too. Please do not skip error handling and logging.",
                    ).into(),
                    path: Some("src/api/invoices.ts".into()),
                    line: Some(91),
                    created_at: ts(5),
                    resolved: Some(true),
                },
                RawReviewComment {
                    author: "sato-lead".into(),
                    is_bot: false,
                    body: tr(
                        "API レスポンスを `as any` でキャストしています。型安全のため Zod スキーマか明示的な型定義を使ってください。",
                        "The API response is cast with `as any`. For type safety, use a Zod schema or an explicit type definition.",
                    ).into(),
                    path: Some("src/api/invoices.ts".into()),
                    line: Some(34),
                    created_at: ts(5),
                    resolved: Some(true),
                },
            ],
            issue_comments: vec![],
            labels: vec![],
            head_ref: String::new(),
            linked_issues: vec![],
        },
        RawPullRequest {
            number: 405,
            title: tr("feat(orders): 注文一覧エンドポイントのページング追加", "feat(orders): add paging to the order list endpoint").into(),
            url: pr_url(405),
            state: "MERGED".into(),
            author: "kenji-dev".into(),
            body: tr("ページング追加しました。", "Added paging.").into(),
            created_at: ts(9),
            updated_at: ts(8),
            merged_at: Some(ts(8)),
            additions: 210,
            deletions: 25,
            changed_files: 6,
            files: vec![
                "src/api/orders.ts".into(),
                "src/db/orders_repo.ts".into(),
                "db/migrations/20261210_orders_idx.sql".into(),
            ],
            ci_status: "success".into(),
            ci_checks: vec!["typecheck".into(), "unit-test".into()],
            reviews: vec![RawReview {
                author: "tanaka-sr".into(),
                is_bot: false,
                state: "CHANGES_REQUESTED".into(),
                body: tr(
                    "PR説明に変更理由と動作確認手順がありません。マイグレーションのロールバック手順も書いてください。",
                    "The PR description has no reason for the change, screenshots or changelog entry. Please also describe the rollback steps.",
                ).into(),
                submitted_at: ts(9),
            }],
            review_comments: vec![
                RawReviewComment {
                    author: "tanaka-sr".into(),
                    is_bot: false,
                    body: tr(
                        "ループ内で `findCustomerById` を呼んでおり N+1 クエリになっています。JOIN か一括取得にしてください。",
                        "`findCustomerById` is called inside the loop, which causes N+1 queries. Use a JOIN or fetch the rows in one query.",
                    ).into(),
                    path: Some("src/db/orders_repo.ts".into()),
                    line: Some(64),
                    created_at: ts(9),
                    resolved: Some(true),
                },
                RawReviewComment {
                    author: "sato-lead".into(),
                    is_bot: false,
                    body: tr(
                        "ページ番号が負数や 0 のときのエッジケースのユニットテストが不足しています。テスト追加をお願いします。",
                        "There is no unit test for edge cases such as a negative or zero page number. Please add tests.",
                    ).into(),
                    path: Some("src/api/orders.ts".into()),
                    line: Some(29),
                    created_at: ts(9),
                    resolved: Some(true),
                },
                RawReviewComment {
                    author: "sato-lead".into(),
                    is_bot: false,
                    body: tr(
                        "マイグレーション SQL にダウンマイグレーション／ロールバック手順と後方互換性の確認がありません。",
                        "The migration SQL has no down migration or rollback steps, and backward compatibility was not confirmed.",
                    ).into(),
                    path: Some("db/migrations/20261210_orders_idx.sql".into()),
                    line: Some(1),
                    created_at: ts(9),
                    resolved: Some(true),
                },
            ],
            issue_comments: vec![],
            labels: vec![],
            head_ref: String::new(),
            linked_issues: vec![],
        },
        RawPullRequest {
            number: 401,
            title: tr("feat(auth): 管理者向けエクスポート権限チェック", "feat(auth): check export permissions for administrators").into(),
            url: pr_url(401),
            state: "MERGED".into(),
            author: "yuta-be".into(),
            body: tr(
                "## 確認チェック\n- [x] ローカルでCSV出力を手動で開いて合計金額を電卓で検算した\n- [x] .env.example の差分を目視確認した",
                "## Checks\n- [x] Manually opened the CSV output locally and verified the total with a calculator\n- [x] Visually checked the .env.example diff",
            ).into(),
            created_at: ts(13),
            updated_at: ts(12),
            merged_at: Some(ts(12)),
            additions: 96,
            deletions: 7,
            changed_files: 3,
            files: vec!["src/api/admin_export.ts".into(), "src/auth/guard.ts".into()],
            ci_status: "success".into(),
            ci_checks: vec!["typecheck".into(), "unit-test".into()],
            reviews: vec![RawReview {
                author: "sato-lead".into(),
                is_bot: false,
                state: "CHANGES_REQUESTED".into(),
                body: tr(
                    "権限チェック漏れと未認可アクセスのテストを追加してください。",
                    "Permission checks are missing. Please also cover unauthorized access in the tests.",
                ).into(),
                submitted_at: ts(13),
            }],
            review_comments: vec![
                RawReviewComment {
                    author: "sato-lead".into(),
                    is_bot: false,
                    body: tr(
                        "クエリパラメータ `orgId` のバリデーションと認可チェックが抜けています。他テナントのデータが参照できるセキュリティリスクがあります。",
                        "Validation and authorization of the `orgId` parameter are missing. This is a security risk because data of other tenants can be read.",
                    ).into(),
                    path: Some("src/api/admin_export.ts".into()),
                    line: Some(22),
                    created_at: ts(13),
                    resolved: Some(true),
                },
                RawReviewComment {
                    author: "tanaka-sr".into(),
                    is_bot: false,
                    body: tr(
                        "未使用の import が残っています。フォーマットもプロジェクト規約とずれているので lint を通してください。",
                        "An unused import is left. The formatting also differs from the project rules, so please make lint pass.",
                    ).into(),
                    path: Some("src/auth/guard.ts".into()),
                    line: Some(3),
                    created_at: ts(13),
                    resolved: Some(true),
                },
            ],
            issue_comments: vec![],
            labels: vec![],
            head_ref: String::new(),
            linked_issues: vec![],
        },
        RawPullRequest {
            number: 396,
            title: tr("refactor(ui): 請求フィルタコンポーネント分割", "refactor(ui): split the invoice filter component").into(),
            url: pr_url(396),
            state: "MERGED".into(),
            author: "mika-fe".into(),
            body: tr("コンポーネント分割", "Split the component").into(),
            created_at: ts(17),
            updated_at: ts(16),
            merged_at: Some(ts(16)),
            additions: 175,
            deletions: 160,
            changed_files: 5,
            files: vec![
                "src/ui/BillingFilter.tsx".into(),
                "src/ui/InvoiceTable.tsx".into(),
            ],
            ci_status: "success".into(),
            ci_checks: vec!["typecheck".into(), "unit-test".into()],
            reviews: vec![RawReview {
                author: "sato-lead".into(),
                is_bot: false,
                state: "COMMENTED".into(),
                body: tr(
                    "UI変更ですが変更前後のスクリーンショットとPR説明が抜けています。",
                    "This changes the UI, but the before/after screenshots and the PR description are missing.",
                ).into(),
                submitted_at: ts(17),
            }],
            review_comments: vec![
                RawReviewComment {
                    author: "tanaka-sr".into(),
                    is_bot: false,
                    body: tr(
                        "props の型定義に `any` が残っています。明示的なインターフェースにしてください。",
                        "`any` is still used in the props type definition. Please use an explicit interface.",
                    ).into(),
                    path: Some("src/ui/BillingFilter.tsx".into()),
                    line: Some(14),
                    created_at: ts(17),
                    resolved: Some(true),
                },
                RawReviewComment {
                    author: "sato-lead".into(),
                    is_bot: false,
                    body: tr(
                        "UI層から `src/db/*` を直接 import しています。アーキテクチャの依存境界違反なので API サービス経由にしてください。",
                        "The UI layer imports `src/db/*` directly. This is an architecture boundary violation, so please go through the API service.",
                    ).into(),
                    path: Some("src/ui/InvoiceTable.tsx".into()),
                    line: Some(8),
                    created_at: ts(17),
                    resolved: Some(true),
                },
            ],
            issue_comments: vec![],
            labels: vec![],
            head_ref: String::new(),
            linked_issues: vec![],
        },
        RawPullRequest {
            number: 391,
            title: tr(
                "feat(webhook): Stripe 決済失敗 Webhook ハンドラ",
                "feat(webhook): Stripe payment failure webhook handler",
            ).into(),
            url: pr_url(391),
            state: "MERGED".into(),
            author: "yuta-be".into(),
            body: tr(
                "## 確認チェック\n- [x] .env.example の差分を目視確認した",
                "## Checks\n- [x] Visually checked the .env.example diff",
            ).into(),
            created_at: ts(21),
            updated_at: ts(20),
            merged_at: Some(ts(20)),
            additions: 130,
            deletions: 10,
            changed_files: 4,
            files: vec![
                "src/api/webhook_stripe.ts".into(),
                "src/billing/retry.ts".into(),
            ],
            ci_status: "success".into(),
            ci_checks: vec!["typecheck".into(), "unit-test".into()],
            reviews: vec![RawReview {
                author: "tanaka-sr".into(),
                is_bot: false,
                state: "CHANGES_REQUESTED".into(),
                body: tr(
                    "Webhook 署名検証と失敗時のエラーハンドリング、および回帰テストを追加してください。",
                    "Please add webhook signature verification, handle failures, and add a regression test.",
                ).into(),
                submitted_at: ts(21),
            }],
            review_comments: vec![
                RawReviewComment {
                    author: "tanaka-sr".into(),
                    is_bot: false,
                    body: tr(
                        "Webhook の署名検証（シークレット検証）と入力バリデーションが必須です。セキュリティ要件を満たしていません。",
                        "Webhook signature verification (with the secret) and input validation are required. This does not meet the security requirements.",
                    ).into(),
                    path: Some("src/api/webhook_stripe.ts".into()),
                    line: Some(19),
                    created_at: ts(21),
                    resolved: Some(true),
                },
                RawReviewComment {
                    author: "tanaka-sr".into(),
                    is_bot: false,
                    body: tr(
                        "例外を catch して `return null` で握りつぶしています。エラーログを残して 5xx を返さないとリトライされません。",
                        "The catch block swallows the exception with `return null`. Without an error log and a 5xx response, the event is never sent again.",
                    ).into(),
                    path: Some("src/billing/retry.ts".into()),
                    line: Some(55),
                    created_at: ts(21),
                    resolved: Some(true),
                },
                RawReviewComment {
                    author: "sato-lead".into(),
                    is_bot: false,
                    body: tr(
                        "重複イベント受信時のべき等性テストが抜けています。ユニットテストを追加してください。",
                        "There is no idempotency test for duplicate events. Please add a unit test.",
                    ).into(),
                    path: Some("src/api/webhook_stripe.ts".into()),
                    line: Some(41),
                    created_at: ts(21),
                    resolved: Some(true),
                },
            ],
            issue_comments: vec![],
            labels: vec![],
            head_ref: String::new(),
            linked_issues: vec![],
        },
        RawPullRequest {
            number: 386,
            title: tr(
                "fix(billing): 月またぎ取消の按分計算ロジック修正",
                "fix(billing): fix rounding in the proration of cancellations that cross a month",
            ).into(),
            url: pr_url(386),
            state: "MERGED".into(),
            author: "kenji-dev".into(),
            body: tr(
                "## 確認チェック\n- [x] ローカルでCSV出力を手動で開いて合計金額を電卓で検算した",
                "## Checks\n- [x] Manually opened the CSV output locally and verified the total with a calculator",
            ).into(),
            created_at: ts(25),
            updated_at: ts(24),
            merged_at: Some(ts(24)),
            additions: 74,
            deletions: 31,
            changed_files: 2,
            files: vec!["src/billing/csv_export.ts".into(), "src/billing/proration.ts".into()],
            ci_status: "success".into(),
            ci_checks: vec!["typecheck".into(), "unit-test".into()],
            reviews: vec![RawReview {
                author: "sato-lead".into(),
                is_bot: false,
                state: "CHANGES_REQUESTED".into(),
                body: tr(
                    "月またぎ取消の例外仕様は経理担当との合意が必要です。仕様の境界条件をドキュメント化してテストも追加してください。",
                    "The spec for cancellations that cross a month needs agreement with accounting. Please write the exceptions into the spec and cover them.",
                ).into(),
                submitted_at: ts(25),
            }],
            review_comments: vec![
                RawReviewComment {
                    author: "sato-lead".into(),
                    is_bot: false,
                    body: tr(
                        "月またぎの取消を前月相殺にするか当月マイナス行にするか、経理の業務仕様として未合意です。仕様確認してから進めてください。",
                        "Accounting has not agreed on the spec yet: offset the cancellation against the previous month, or add a negative line to the current month? Please confirm the spec before continuing.",
                    ).into(),
                    path: Some("src/billing/proration.ts".into()),
                    line: Some(38),
                    created_at: ts(25),
                    resolved: Some(true),
                },
                RawReviewComment {
                    author: "tanaka-sr".into(),
                    is_bot: false,
                    body: tr(
                        "未使用変数が残っています。命名もキャメルケースに統一してください（フォーマット崩れあり）。",
                        "An unused variable is left. Please also use camel case for naming (the formatting is broken too).",
                    ).into(),
                    path: Some("src/billing/proration.ts".into()),
                    line: Some(12),
                    created_at: ts(25),
                    resolved: Some(true),
                },
            ],
            issue_comments: vec![],
            labels: vec![],
            head_ref: String::new(),
            linked_issues: vec![],
        },
        RawPullRequest {
            number: 381,
            title: tr(
                "chore(db): 請求テーブルに tenant_id カラム追加",
                "chore(db): add a tenant_id column to the invoice table",
            ).into(),
            url: pr_url(381),
            state: "MERGED".into(),
            author: "yuta-be".into(),
            body: tr("カラム追加", "Add a column").into(),
            created_at: ts(28),
            updated_at: ts(27),
            merged_at: Some(ts(27)),
            additions: 63,
            deletions: 5,
            changed_files: 3,
            files: vec![
                "db/migrations/20261121_add_tenant_id.sql".into(),
                "src/db/invoices_repo.ts".into(),
            ],
            ci_status: "success".into(),
            ci_checks: vec!["typecheck".into(), "unit-test".into()],
            reviews: vec![RawReview {
                author: "tanaka-sr".into(),
                is_bot: false,
                state: "CHANGES_REQUESTED".into(),
                body: tr(
                    "マイグレーションの後方互換性（NOT NULL 制約の段階適用）と、PR説明への影響範囲記載をお願いします。",
                    "Please keep the migration backward compatible (apply the NOT NULL constraint in steps) and describe the scope of impact in the PR description.",
                ).into(),
                submitted_at: ts(28),
            }],
            review_comments: vec![
                RawReviewComment {
                    author: "tanaka-sr".into(),
                    is_bot: false,
                    body: tr(
                        "いきなり NOT NULL を追加するとデプロイ中に後方互換性が壊れます。マイグレーションのロールバック手順も書いてください。",
                        "Adding NOT NULL right away breaks backward compatibility during deployment. Please also write the migration rollback steps.",
                    ).into(),
                    path: Some("db/migrations/20261121_add_tenant_id.sql".into()),
                    line: Some(4),
                    created_at: ts(28),
                    resolved: Some(true),
                },
                RawReviewComment {
                    author: "sato-lead".into(),
                    is_bot: false,
                    body: tr(
                        "リポジトリ層で `any` を使って行をマッピングしています。型安全のため明示的な型定義にしてください。",
                        "The repository layer maps rows with `any`. For type safety, use an explicit type definition.",
                    ).into(),
                    path: Some("src/db/invoices_repo.ts".into()),
                    line: Some(45),
                    created_at: ts(28),
                    resolved: Some(true),
                },
            ],
            issue_comments: vec![],
            labels: vec![],
            head_ref: String::new(),
            linked_issues: vec![],
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_https_and_ssh_git_remotes() {
        assert_eq!(
            parse_git_remote_url("https://github.com/karamage/cc-harness-studio.git"),
            Some(("github.com".into(), "karamage/cc-harness-studio".into()))
        );
        assert_eq!(
            parse_git_remote_url("git@github.com:karamage/cc-harness-studio.git"),
            Some(("github.com".into(), "karamage/cc-harness-studio".into()))
        );
        assert_eq!(
            parse_git_remote_url("ssh://git@ghe.example.com:22/acme/billing-api.git"),
            Some(("ghe.example.com".into(), "acme/billing-api".into()))
        );
        assert_eq!(parse_git_remote_url("not-a-url"), None);
    }

    #[test]
    fn parses_labels_and_linked_issues() {
        let node = serde_json::json!({
            "number": 7,
            "title": "Update parser",
            "url": "https://github.com/acme/app/pull/7",
            "state": "MERGED",
            "createdAt": "2026-12-01T00:00:00Z",
            "updatedAt": "2026-12-02T00:00:00Z",
            "headRefName": "hotfix/parser",
            "labels": { "nodes": [{ "name": "incident" }] },
            "closingIssuesReferences": { "nodes": [
                { "number": 5, "title": "Crash", "body": "b", "labels": { "nodes": [{ "name": "bug" }] } }
            ] }
        });
        let pr = parse_graphql_pr(&node).unwrap();
        assert_eq!(pr.labels, ["incident"]);
        assert_eq!(pr.head_ref, "hotfix/parser");
        assert_eq!(pr.linked_issues[0].number, 5);
        assert_eq!(pr.linked_issues[0].labels, ["bug"]);
    }
}
