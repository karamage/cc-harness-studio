//! リポジトリ直下の MCP 設定を横断比較する。プロセス起動・ネットワーク・ホーム設定は不要。
mod format;

use crate::diff::unified_diff;
use crate::i18n::tr;
use crate::ir::{FileOperation, PlannedFileChange, SnapshotMeta, TransactionPlan};
use crate::sandbox;
use anyhow::{Result, anyhow, ensure};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{ErrorKind, Read};
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Client {
    Claude,
    Codex,
    Gemini,
}

impl Client {
    pub const ALL: [Self; 3] = [Self::Claude, Self::Codex, Self::Gemini];

    pub fn path(self) -> &'static str {
        match self {
            Self::Claude => ".mcp.json",
            Self::Codex => ".codex/config.toml",
            Self::Gemini => ".gemini/settings.json",
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Server {
    Stdio { command: String, args: Vec<String> },
    Http { url: String },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Issue {
    Private,
    Invalid,
    Custom,
    Name,
    Command,
    Arguments,
    Endpoint,
    Transport,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Aligned,
    Missing,
    Conflict,
    Review,
}

#[derive(Serialize)]
pub struct Row {
    pub name: String,
    pub present: Vec<Client>,
    pub status: Status,
    pub transport: Option<&'static str>,
    pub issue: Option<Issue>,
    #[serde(skip)]
    source: Option<Server>,
}

#[derive(Serialize)]
pub struct Report {
    pub revision: String,
    pub clients: Vec<Client>,
    pub rows: Vec<Row>,
    #[serde(skip)]
    files: BTreeMap<Client, Option<String>>,
}

#[derive(Deserialize, Serialize, PartialOrd, Ord, PartialEq, Eq, Clone)]
pub struct Addition {
    pub client: Client,
    pub name: String,
}

#[derive(Deserialize, Serialize)]
pub struct Selection {
    pub revision: String,
    pub clients: Vec<Client>,
    pub additions: Vec<Addition>,
}

const LIMIT: u64 = 2 * 1024 * 1024;

pub(crate) fn read_file(root: &Path, client: Client) -> Result<Option<String>> {
    let path = client.path();
    sandbox::check_mcp_path(root, path)?;
    let full = root.join(path);
    match fs::metadata(&full) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
        Ok(meta) => ensure!(
            meta.is_file() && meta.len() <= LIMIT,
            "{path}: {}",
            tr("2 MiB 以下の通常ファイルが必要です", "Expected a regular file up to 2 MiB")
        ),
    }
    let mut raw = String::new();
    fs::File::open(full)?.take(LIMIT + 1).read_to_string(&mut raw)?;
    ensure!(raw.len() as u64 <= LIMIT, "{path}: > 2 MiB");
    Ok(Some(raw))
}

pub(crate) fn claude_config(root: &Path) -> Result<Option<String>> {
    let text = read_file(root, Client::Claude)?;
    if let Some(raw) = &text {
        format::parse(Client::Claude, raw).map_err(|_| {
            anyhow!(
                "{}",
                tr(
                    ".mcp.json の構文や重複キーを確認してください。",
                    "Check .mcp.json for invalid syntax or duplicate keys."
                )
            )
        })?;
    }
    Ok(text)
}

pub(crate) fn portable_claude_entry(name: &str, value: &serde_json::Value) -> bool {
    format::normalize(Client::Claude, name, value).is_ok()
}

pub fn inspect(root: &Path, clients: &[Client]) -> Result<Report> {
    let root = root.canonicalize()?;
    ensure!(root.is_dir(), "Expected a project directory");
    ensure!(
        dirs::home_dir().and_then(|p| p.canonicalize().ok()).as_ref() != Some(&root),
        "{}",
        tr(
            "ホーム以外のプロジェクトを指定してください。",
            "Select a project folder instead of your home directory."
        )
    );
    let clients: Vec<_> = clients.iter().copied().collect::<BTreeSet<_>>().into_iter().collect();
    ensure!(clients.len() >= 2, "Select at least two different clients");
    let mut hash = Sha256::new();
    hash.update(root.as_os_str().as_encoded_bytes());
    let mut files = BTreeMap::new();
    let mut rows = BTreeMap::new();
    for &client in &clients {
        let path = client.path();
        let file = read_file(&root, client)?;
        hash.update(path);
        hash.update(serde_json::to_vec(&file)?);
        if let Some(text) = &file {
            let servers = format::parse(client, text).map_err(|_| {
                anyhow!(
                    "{path}: {}",
                    tr(
                        "設定形式が不正です。構文、重複キー、MCP のテーブルを確認してください。",
                        "Invalid configuration. Check syntax, duplicate keys and the MCP table."
                    )
                )
            })?;
            for (name, value) in servers {
                let row = rows.entry(name.clone()).or_insert_with(|| Row {
                    name,
                    present: vec![],
                    status: Status::Missing,
                    transport: None,
                    issue: None,
                    source: None,
                });
                row.present.push(client);
                match format::normalize(client, &row.name, &value) {
                    Err(issue) => {
                        row.issue = Some(issue);
                        row.status = Status::Review;
                    }
                    Ok(server) if row.status == Status::Missing => {
                        if let Some(first) = &row.source {
                            if first != &server {
                                row.status = Status::Conflict;
                                row.issue = Some(match (first, &server) {
                                    (Server::Http { .. }, Server::Http { .. }) => Issue::Endpoint,
                                    (
                                        Server::Stdio { command: a, .. },
                                        Server::Stdio { command: b, .. },
                                    ) => {
                                        if a == b {
                                            Issue::Arguments
                                        } else {
                                            Issue::Command
                                        }
                                    }
                                    _ => Issue::Transport,
                                });
                            }
                        } else {
                            row.transport = Some(match server {
                                Server::Stdio { .. } => "stdio",
                                Server::Http { .. } => "http",
                            });
                            row.source = Some(server);
                        }
                        if row.status == Status::Missing && row.present.len() == clients.len() {
                            row.status = Status::Aligned;
                        }
                    }
                    _ => {}
                }
                if matches!(row.status, Status::Conflict | Status::Review) {
                    row.source = None;
                    row.transport = None;
                }
            }
        }
        files.insert(client, file);
    }
    let revision = format!("{:x}", hash.finalize());
    Ok(Report { revision, clients, rows: rows.into_values().collect(), files })
}

fn stale() -> anyhow::Error {
    anyhow!(
        "{}",
        tr(
            "設定またはプロジェクトが変わりました。再スキャンして差分を確認してください。",
            "Configuration or project changed. Rescan and review a new preview."
        )
    )
}

// 選択された名前からサーバー側で再構築する。外部入力のファイルパスや本文は使用しない。
fn build(root: &Path, selection: &Selection) -> Result<TransactionPlan> {
    let report = inspect(root, &selection.clients)?;
    ensure!(report.revision == selection.revision, stale());
    ensure!(!selection.additions.is_empty(), "Select a missing server");
    let mut by_client = BTreeMap::<Client, BTreeMap<String, &Server>>::new();
    let unavailable = || {
        anyhow!(
            "{}",
            tr(
                "比較対象で不足している、共通形式のサーバーを選択してください。",
                "Select a missing portable server in the compared clients."
            )
        )
    };
    for add in &selection.additions {
        let row = report
            .rows
            .binary_search_by_key(&add.name.as_str(), |r| r.name.as_str())
            .ok()
            .map(|i| &report.rows[i])
            .ok_or_else(unavailable)?;
        ensure!(
            row.status == Status::Missing
                && report.clients.contains(&add.client)
                && !row.present.contains(&add.client),
            unavailable()
        );
        let previous = by_client
            .entry(add.client)
            .or_default()
            .insert(add.name.clone(), row.source.as_ref().ok_or_else(stale)?);
        ensure!(previous.is_none(), "Duplicate selection");
    }
    let mut changes = Vec::new();
    for (client, additions) in by_client {
        let path = client.path();
        let old_content = report.files[&client].clone();
        let (new_content, snippet) = format::insert(client, old_content.as_deref(), &additions)
            .map_err(|_| {
                anyhow!(
                    "{path}: {}",
                    tr(
                        "既存設定を維持した追記ができません。テーブル形式を確認してください。",
                        "Cannot append safely. Check for inline tables or incompatible settings."
                    )
                )
            })?;
        ensure!(new_content.len() as u64 <= LIMIT, "{path}: > 2 MiB");
        changes.push(PlannedFileChange {
            rel_path: path.into(),
            operation: if old_content.is_some() {
                FileOperation::Update
            } else {
                FileOperation::Create
            },
            executable: false,
            unified_diff: unified_diff(path, old_content.as_ref().map(|_| ""), &snippet),
            old_content,
            new_content,
            validation_warnings: vec![],
        });
    }
    let id = format!("mcp-{:x}", Sha256::digest(serde_json::to_vec(selection)?));
    Ok(TransactionPlan {
        id,
        title: tr("不足している MCP サーバーを追加", "Add missing MCP servers").into(),
        description: tr(
            "追加する設定のみを表示しています。実行コマンドと接続先を確認してください。",
            "Showing additions only. Verify commands and endpoints before applying.",
        )
        .into(),
        changes,
    })
}

pub fn preview(root: &Path, selection: &Selection) -> Result<TransactionPlan> {
    let mut plan = build(root, selection)?;
    for change in &mut plan.changes {
        change.old_content = None;
        change.new_content.clear();
    }
    Ok(plan)
}

pub fn apply(
    root: &Path,
    selection: &Selection,
    id: &str,
    paths: Option<&[String]>,
) -> Result<SnapshotMeta> {
    let plan = build(root, selection)?;
    ensure!(plan.id == id, stale());
    sandbox::apply_scoped(root, &plan, paths, true)
}
