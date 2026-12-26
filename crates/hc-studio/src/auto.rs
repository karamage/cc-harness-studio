//! 完全Auto エンジン・実行記録台帳・異常終了リカバリ・HTTP API。
//!
//! 書き込みは利用者が対象リポジトリで「Autoを開始」を押した1回に限り、
//! 事前提示した候補とハッシュが一致する単一ファイル変更のみを排他制御下で順次適用・検証・必要時復元する。

use crate::improvements::{
    AUTO_MAX_ITEMS, AUTO_MAX_MINUTES, AutoCandidate, AutoExclusionReason, AutoStopConditions,
    collect_core_and_doctor, evaluate_auto_preview, is_auto_target_busy, sort_items,
};
use crate::server::{ApiResult, err_resp, extract_locale, find_sample_repo};
use crate::state::{StudioState, WsEvent};
use anyhow::{Context, Result};
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::Utc;
use hc_core::i18n::{Locale, tr, tr_loc, with_locale};
use hc_core::sandbox::{
    RollbackConflict, RollbackResult, apply_transaction, is_allowed_path,
    rollback_snapshot_checked, sha256_hex,
};
use hc_core::scan::scan_repository;
use ignore::WalkBuilder;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use tokio::sync::{Mutex, Notify};
use uuid::Uuid;

const MAX_LEDGER_RUNS: usize = 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AutoRunStatus {
    Running,
    Completed,
    Stopped,
    Failed,
    Interrupted,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AutoPhase {
    Preparing,
    Applying,
    Verifying,
    RollingBack,
    Finished,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AutoStopReason {
    NoMoreCandidates,
    UserStopped,
    VerificationFailedRolledBack,
    RollbackDeferred,
    RepeatedFailure,
    ConflictOrChanged,
    RepoSwitched,
    MaxItemsReached,
    MaxDurationReached,
    DiagnosticUnavailable,
    AbnormalTermination,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AutoItemStatus {
    Resolved,
    NeedsHuman,
    RolledBack,
    RollbackDeferred,
    Pending,
    Unverified,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApprovedAutoCandidate {
    pub item_key: String,
    pub rule_id: String,
    pub path: String,
    pub before_sha256: String,
    pub after_sha256: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub verification: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AutoCurrentStep {
    pub item_key: String,
    pub rule_id: String,
    pub path: String,
    pub title: String,
    pub phase: AutoPhase,
    pub verification: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snapshot_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AutoStepRecord {
    pub item_key: String,
    pub rule_id: String,
    pub path: String,
    pub title: String,
    pub status: AutoItemStatus,
    pub before_sha256: String,
    pub after_sha256: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snapshot_id: Option<String>,
    pub verification: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rollback_conflicts: Vec<RollbackConflict>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AutoRunRecord {
    pub id: String,
    pub repo_root: String,
    pub status: AutoRunStatus,
    pub phase: AutoPhase,
    pub started_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finished_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stop_reason: Option<AutoStopReason>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stop_detail: Option<String>,
    #[serde(default)]
    pub stop_requested: bool,
    pub limits: AutoStopConditions,
    pub planned_count: usize,
    pub remaining_count: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_item: Option<AutoCurrentStep>,
    #[serde(default)]
    pub items: Vec<AutoStepRecord>,
    #[serde(default)]
    pub unverified_acknowledged: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AutoStatusResponse {
    pub repo_root: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_run: Option<AutoRunRecord>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub latest_run: Option<AutoRunRecord>,
    #[serde(default)]
    pub history: Vec<AutoRunRecord>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unverified_record: Option<AutoRunRecord>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct AutoStartRequest {
    pub repo_root: String,
    pub approved_candidates: Vec<ApprovedAutoCandidate>,
    #[serde(default)]
    pub busy_paths: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct AutoAcknowledgeRequest {
    pub run_id: String,
}

struct ActiveAutoControl {
    run: AutoRunRecord,
    stop_flag: Arc<AtomicBool>,
    repo_switched_flag: Arc<AtomicBool>,
    #[allow(dead_code)]
    done: Arc<Notify>,
}

#[cfg(test)]
#[derive(Clone, Default)]
pub(crate) struct AutoTestHooks {
    pub before_step_scan: Option<Arc<dyn Fn(usize, &Path) + Send + Sync>>,
    pub after_apply_before_verify: Option<
        Arc<
            dyn Fn(usize, AutoCandidate, PathBuf) -> futures_util::future::BoxFuture<'static, ()>
                + Send
                + Sync,
        >,
    >,
    pub extra_verify: Option<Arc<dyn Fn(usize, &AutoCandidate, &Path) -> Result<(), String> + Send + Sync>>,
}

pub struct AutoManager {
    state_dir_override: Option<PathBuf>,
    active: Mutex<Option<ActiveAutoControl>>,
    ledger_lock: Mutex<()>,
    running_atomic: Arc<AtomicBool>,
    #[cfg(test)]
    limits_override: Mutex<Option<(usize, Duration)>>,
    #[cfg(test)]
    hooks: Mutex<Option<AutoTestHooks>>,
}

impl AutoManager {
    pub fn new(state_dir_override: Option<PathBuf>) -> Self {
        Self {
            state_dir_override,
            active: Mutex::new(None),
            ledger_lock: Mutex::new(()),
            running_atomic: Arc::new(AtomicBool::new(false)),
            #[cfg(test)]
            limits_override: Mutex::new(None),
            #[cfg(test)]
            hooks: Mutex::new(None),
        }
    }

    pub fn running_flag(&self) -> Arc<AtomicBool> {
        self.running_atomic.clone()
    }

    pub fn is_running(&self) -> bool {
        self.running_atomic.load(Ordering::SeqCst)
    }

    #[cfg(test)]
    pub(crate) async fn set_test_hooks(&self, hooks: AutoTestHooks) {
        *self.hooks.lock().await = Some(hooks);
    }

    #[cfg(test)]
    pub(crate) async fn set_test_limits(&self, max_items: usize, max_duration: Duration) {
        *self.limits_override.lock().await = Some((max_items, max_duration));
    }

    #[cfg(test)]
    pub(crate) async fn wait_until_idle(&self) {
        loop {
            let notify = {
                let guard = self.active.lock().await;
                guard.as_ref().map(|a| a.done.clone())
            };
            match notify {
                Some(n) => n.notified().await,
                None => return,
            }
        }
    }

    /// 実行中の Auto に停止要求を送る（書き込み済みの1件は検証・復元まで完了させる）。
    pub async fn request_stop(&self, repo_switched: bool) -> bool {
        let mut guard = self.active.lock().await;
        if let Some(ctrl) = guard.as_mut() {
            ctrl.stop_flag.store(true, Ordering::SeqCst);
            if repo_switched {
                ctrl.repo_switched_flag.store(true, Ordering::SeqCst);
            }
            ctrl.run.stop_requested = true;
            return true;
        }
        false
    }

    /// 指定リポジトリの Auto 状態を取得する。異常終了した未検証レコードがあれば起動後リカバリを行う。
    pub async fn status_for_repo(&self, repo_root: &Path) -> Result<AutoStatusResponse> {
        self.status_for_repo_with_locale(repo_root, Locale::Ja).await
    }

    pub async fn status_for_repo_with_locale(
        &self,
        repo_root: &Path,
        locale: Locale,
    ) -> Result<AutoStatusResponse> {
        let canonical = repo_root.canonicalize().unwrap_or_else(|_| repo_root.to_path_buf());
        let repo_str = canonical.to_string_lossy().to_string();

        let active_run = {
            let guard = self.active.lock().await;
            guard
                .as_ref()
                .filter(|a| a.run.repo_root == repo_str)
                .map(|a| a.run.clone())
        };
        let active_id = active_run.as_ref().map(|r| r.id.clone());

        let _ledger_guard = self.ledger_lock.lock().await;
        let history = with_locale(locale, || {
            self.load_and_recover_ledger(&canonical, active_id.as_deref())
        })?;

        let unverified_record = history
            .iter()
            .find(|r| r.status == AutoRunStatus::Interrupted && !r.unverified_acknowledged)
            .cloned();

        let latest_run = active_run.clone().or_else(|| history.first().cloned());

        Ok(AutoStatusResponse {
            repo_root: repo_str,
            active_run,
            latest_run,
            history,
            unverified_record,
        })
    }

    /// 異常終了による未検証記録を確認済みにする。
    pub async fn acknowledge_unverified(
        &self,
        repo_root: &Path,
        run_id: &str,
    ) -> Result<AutoStatusResponse> {
        let canonical = repo_root.canonicalize().unwrap_or_else(|_| repo_root.to_path_buf());
        {
            let _ledger_guard = self.ledger_lock.lock().await;
            let mut runs = self.load_and_recover_ledger(&canonical, None)?;
            for run in &mut runs {
                if run.id == run_id && run.status == AutoRunStatus::Interrupted {
                    run.unverified_acknowledged = true;
                }
            }
            self.save_ledger(&canonical, &runs)?;
        }
        self.status_for_repo(&canonical).await
    }

    fn ledger_path(&self, canonical_root: &Path) -> PathBuf {
        let hash = sha256_hex(canonical_root.to_string_lossy().as_bytes());
        let short = &hash[..16];

        if let Some(custom) = &self.state_dir_override {
            return custom.join(short).join("runs.json");
        }
        if let Ok(override_dir) = std::env::var("HC_AUTO_STATE_DIR") {
            if !override_dir.trim().is_empty() {
                return PathBuf::from(override_dir).join(short).join("runs.json");
            }
        }
        let suffix = PathBuf::from("cc-harness-studio").join("auto").join(short);
        if let Some(local) = dirs::data_local_dir() {
            let candidate = local.join(&suffix);
            if fs::create_dir_all(&candidate).is_ok() {
                return candidate.join("runs.json");
            }
        }
        std::env::temp_dir().join(suffix).join("runs.json")
    }

    fn load_and_recover_ledger(
        &self,
        canonical_root: &Path,
        active_run_id: Option<&str>,
    ) -> Result<Vec<AutoRunRecord>> {
        let path = self.ledger_path(canonical_root);
        if !path.is_file() {
            return Ok(Vec::new());
        }
        let raw = fs::read_to_string(&path)
            .with_context(|| format!("Auto 実行記録の読み込みに失敗: {}", path.display()))?;
        let mut runs: Vec<AutoRunRecord> = serde_json::from_str(&raw).unwrap_or_default();
        let mut recovered = false;

        for run in &mut runs {
            if run.status == AutoRunStatus::Running && active_run_id != Some(run.id.as_str()) {
                run.status = AutoRunStatus::Interrupted;
                run.phase = AutoPhase::Finished;
                run.finished_at = Some(Utc::now().to_rfc3339());
                run.stop_reason = Some(AutoStopReason::AbnormalTermination);
                run.stop_detail = Some(
                    tr(
                        "前回の実行が異常終了したため、未検証の記録が残っています。ファイル内容と履歴を確認してください。",
                        "The previous Auto run terminated abnormally, leaving an unverified record. Review file contents and history.",
                    )
                    .into(),
                );
                run.unverified_acknowledged = false;
                if let Some(cur) = run.current_item.take() {
                    let already = run.items.iter().any(|it| it.item_key == cur.item_key);
                    if !already {
                        run.items.push(AutoStepRecord {
                            item_key: cur.item_key,
                            rule_id: cur.rule_id,
                            path: cur.path,
                            title: cur.title,
                            status: AutoItemStatus::Unverified,
                            before_sha256: String::new(),
                            after_sha256: String::new(),
                            snapshot_id: cur.snapshot_id,
                            verification: cur.verification,
                            detail: Some(
                                tr(
                                    "書き込みまたは検証の途中で異常終了したため未検証です",
                                    "Process terminated before verification completed",
                                )
                                .into(),
                            ),
                            rollback_conflicts: Vec::new(),
                        });
                    }
                }
                recovered = true;
            }
        }

        if recovered {
            self.save_ledger(canonical_root, &runs)?;
        }
        Ok(runs)
    }

    fn save_ledger(&self, canonical_root: &Path, runs: &[AutoRunRecord]) -> Result<()> {
        let path = self.ledger_path(canonical_root);
        let parent = path
            .parent()
            .ok_or_else(|| anyhow::anyhow!("無効な Auto 実行記録パス"))?;
        fs::create_dir_all(parent)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(parent, fs::Permissions::from_mode(0o700));
        }
        let capped: Vec<&AutoRunRecord> = runs.iter().take(MAX_LEDGER_RUNS).collect();
        let json = serde_json::to_string_pretty(&capped)?;
        let tmp_path = parent.join(format!("runs.json.tmp.{}", Uuid::new_v4()));
        fs::write(&tmp_path, json)?;
        fs::rename(&tmp_path, &path)?;
        Ok(())
    }

    async fn upsert_run_record(&self, canonical_root: &Path, record: &AutoRunRecord) -> Result<()> {
        let _ledger_guard = self.ledger_lock.lock().await;
        let mut runs = self.load_and_recover_ledger(canonical_root, Some(&record.id))?;
        if let Some(existing) = runs.iter_mut().find(|r| r.id == record.id) {
            *existing = record.clone();
        } else {
            runs.insert(0, record.clone());
        }
        runs.truncate(MAX_LEDGER_RUNS);
        self.save_ledger(canonical_root, &runs)
    }

    #[cfg(test)]
    pub(crate) fn write_raw_ledger_for_test(
        &self,
        canonical_root: &Path,
        runs: &[AutoRunRecord],
    ) -> Result<()> {
        self.save_ledger(canonical_root, runs)
    }
}

pub fn routes() -> Router<Arc<StudioState>> {
    Router::new()
        .route("/api/auto/status", get(api_auto_status))
        .route("/api/auto/start", post(api_auto_start))
        .route("/api/auto/stop", post(api_auto_stop))
        .route("/api/auto/acknowledge", post(api_auto_acknowledge))
}

async fn api_auto_status(
    State(st): State<Arc<StudioState>>,
    headers: HeaderMap,
) -> ApiResult<AutoStatusResponse> {
    let locale = extract_locale(&headers);
    let repo = st.repo_root.read().await.clone();
    st.auto
        .status_for_repo_with_locale(&repo, locale)
        .await
        .map(Json)
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e))
}

async fn api_auto_stop(State(st): State<Arc<StudioState>>) -> ApiResult<AutoStatusResponse> {
    st.auto.request_stop(false).await;
    let repo = st.repo_root.read().await.clone();
    let status = st
        .auto
        .status_for_repo(&repo)
        .await
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    let _ = st.ws_tx.send(WsEvent::AutoUpdated(status.clone()));
    Ok(Json(status))
}

async fn api_auto_acknowledge(
    State(st): State<Arc<StudioState>>,
    Json(req): Json<AutoAcknowledgeRequest>,
) -> ApiResult<AutoStatusResponse> {
    let repo = st.repo_root.read().await.clone();
    let status = st
        .auto
        .acknowledge_unverified(&repo, &req.run_id)
        .await
        .map_err(|e| err_resp(StatusCode::BAD_REQUEST, e))?;
    let _ = st.ws_tx.send(WsEvent::AutoUpdated(status.clone()));
    Ok(Json(status))
}

pub async fn start_auto_run(
    st: Arc<StudioState>,
    req: AutoStartRequest,
    locale: Locale,
) -> Result<AutoRunRecord, (StatusCode, String)> {
    let current_repo = st.repo_root.read().await.clone();
    let canonical_current = current_repo
        .canonicalize()
        .unwrap_or_else(|_| current_repo.clone());
    let req_canonical = PathBuf::from(&req.repo_root)
        .canonicalize()
        .unwrap_or_else(|_| PathBuf::from(&req.repo_root));

    if req_canonical != canonical_current {
        return Err((
            StatusCode::CONFLICT,
            tr_loc(
                locale,
                "リポジトリが切り替わったため Auto を開始できません。最新の診断を確認してください。",
                "Repository changed before starting Auto. Review the latest diagnostics first.",
            )
            .into(),
        ));
    }

    if req.approved_candidates.is_empty() {
        return Err((
            StatusCode::BAD_REQUEST,
            tr_loc(
                locale,
                "自動適用できる候補が 0 件のため Auto を開始できません。",
                "Cannot start Auto with 0 eligible candidates.",
            )
            .into(),
        ));
    }

    // 異常終了の未検証記録が残っている間は新たな変更を始めない
    let pre_status = st
        .auto
        .status_for_repo(&canonical_current)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    if pre_status.unverified_record.is_some() {
        return Err((
            StatusCode::CONFLICT,
            tr_loc(
                locale,
                "前回の異常終了による未検証の記録があります。内容を確認し「確認済みにする」を押すまで新たな Auto は開始できません。",
                "An unverified record from an interrupted run requires review before starting a new Auto run.",
            )
            .into(),
        ));
    }

    let (max_items, max_duration) = {
        #[cfg(test)]
        {
            st.auto
                .limits_override
                .lock()
                .await
                .unwrap_or((AUTO_MAX_ITEMS, Duration::from_secs(AUTO_MAX_MINUTES as u64 * 60)))
        }
        #[cfg(not(test))]
        {
            (AUTO_MAX_ITEMS, Duration::from_secs(AUTO_MAX_MINUTES as u64 * 60))
        }
    };

    let limits = AutoStopConditions {
        max_items,
        max_minutes: AUTO_MAX_MINUTES,
    };

    let start_repo_gen = st.repo_generation();
    let stop_flag = Arc::new(AtomicBool::new(false));
    let repo_switched_flag = Arc::new(AtomicBool::new(false));
    let done = Arc::new(Notify::new());

    let run_id = Uuid::new_v4().to_string();
    let repo_str = canonical_current.to_string_lossy().to_string();

    // 重複実行を防ぐため active ロック内で排他的に開始を確定する
    let initial_run = {
        let mut guard = st.auto.active.lock().await;
        if guard.is_some() {
            return Err((
                StatusCode::CONFLICT,
                tr_loc(
                    locale,
                    "すでに別の Auto が実行中です。",
                    "Another Auto run is already in progress.",
                )
                .into(),
            ));
        }

        let record = AutoRunRecord {
            id: run_id.clone(),
            repo_root: repo_str.clone(),
            status: AutoRunStatus::Running,
            phase: AutoPhase::Preparing,
            started_at: Utc::now().to_rfc3339(),
            finished_at: None,
            stop_reason: None,
            stop_detail: None,
            stop_requested: false,
            limits,
            planned_count: req.approved_candidates.len(),
            remaining_count: req.approved_candidates.len(),
            current_item: None,
            items: Vec::new(),
            unverified_acknowledged: true,
        };

        st.auto.running_atomic.store(true, Ordering::SeqCst);
        *guard = Some(ActiveAutoControl {
            run: record.clone(),
            stop_flag: stop_flag.clone(),
            repo_switched_flag: repo_switched_flag.clone(),
            done: done.clone(),
        });
        record
    };

    if let Err(e) = st.auto.upsert_run_record(&canonical_current, &initial_run).await {
        st.auto.running_atomic.store(false, Ordering::SeqCst);
        let mut guard = st.auto.active.lock().await;
        *guard = None;
        done.notify_waiters();
        return Err((StatusCode::INTERNAL_SERVER_ERROR, e.to_string()));
    }

    if let Ok(status) = st.auto.status_for_repo(&canonical_current).await {
        let _ = st.ws_tx.send(WsEvent::AutoUpdated(status));
    }

    let st_bg = st.clone();
    let repo_bg = canonical_current.clone();
    let initial_bg = initial_run.clone();
    tokio::spawn(async move {
        execute_auto_loop(
            st_bg,
            repo_bg,
            start_repo_gen,
            initial_bg,
            req.approved_candidates,
            req.busy_paths,
            max_items,
            max_duration,
            stop_flag,
            repo_switched_flag,
            done,
            locale,
        )
        .await;
    });

    Ok(initial_run)
}

async fn api_auto_start(
    State(st): State<Arc<StudioState>>,
    headers: HeaderMap,
    Json(req): Json<AutoStartRequest>,
) -> ApiResult<AutoRunRecord> {
    let locale = extract_locale(&headers);
    start_auto_run(st, req, locale)
        .await
        .map(Json)
        .map_err(|(code, msg)| err_resp(code, msg))
}

#[allow(clippy::too_many_arguments)]
async fn execute_auto_loop(
    st: Arc<StudioState>,
    target_repo: PathBuf,
    start_repo_gen: u64,
    mut run: AutoRunRecord,
    approved_candidates: Vec<ApprovedAutoCandidate>,
    busy_paths: Vec<String>,
    max_items: usize,
    max_duration: Duration,
    stop_flag: Arc<AtomicBool>,
    repo_switched_flag: Arc<AtomicBool>,
    done: Arc<Notify>,
    locale: Locale,
) {
    let started_instant = Instant::now();
    let busy_set: BTreeSet<&str> = busy_paths.iter().map(String::as_str).collect();

    // 未保存・未適用差分と競合する候補は準備段階で除外し「人の判断待ち」へ振り分ける
    let mut remaining_approved: Vec<ApprovedAutoCandidate> = Vec::new();
    let mut seen_approved_keys: BTreeSet<String> = BTreeSet::new();
    for cand in approved_candidates {
        if !seen_approved_keys.insert(cand.item_key.clone()) {
            continue;
        }
        if is_auto_target_busy(&cand.rule_id, &cand.path, &busy_set) {
            run.items.push(AutoStepRecord {
                item_key: cand.item_key,
                rule_id: cand.rule_id,
                path: cand.path,
                title: cand.title,
                status: AutoItemStatus::NeedsHuman,
                before_sha256: cand.before_sha256,
                after_sha256: cand.after_sha256,
                snapshot_id: None,
                verification: cand.verification,
                detail: Some(
                    tr_loc(
                        locale,
                        "未保存の編集または未適用の差分と競合するため除外しました",
                        "Excluded because it conflicts with an unsaved edit or pending diff",
                    )
                    .into(),
                ),
                rollback_conflicts: Vec::new(),
            });
        } else {
            remaining_approved.push(cand);
        }
    }
    run.remaining_count = remaining_approved.len();

    let mut applied_count: usize = 0;
    let mut attempted_causes: BTreeSet<(String, String)> = BTreeSet::new();
    #[cfg(test)]
    let mut step_index: usize = 0;

    let sample_repo = find_sample_repo();

    let (final_status, final_reason, final_detail) = loop {
        // 停止条件チェック（次の適用を始める前に必ず判定する）
        if repo_switched_flag.load(Ordering::SeqCst) || st.repo_generation() != start_repo_gen {
            break (
                AutoRunStatus::Stopped,
                AutoStopReason::RepoSwitched,
                Some(
                    tr_loc(
                        locale,
                        "リポジトリが切り替わったため次の適用を停止しました",
                        "Stopped because the active repository switched",
                    )
                    .into(),
                ),
            );
        }
        if stop_flag.load(Ordering::SeqCst) {
            break (
                AutoRunStatus::Stopped,
                AutoStopReason::UserStopped,
                Some(
                    tr_loc(
                        locale,
                        "利用者の停止操作により残りの適用を停止しました",
                        "Stopped by user request",
                    )
                    .into(),
                ),
            );
        }
        if remaining_approved.is_empty() {
            break (AutoRunStatus::Completed, AutoStopReason::NoMoreCandidates, None);
        }
        if applied_count >= max_items {
            break (
                AutoRunStatus::Stopped,
                AutoStopReason::MaxItemsReached,
                Some(if locale.is_en() {
                    format!("Reached stop limit ({max_items} changes)")
                } else {
                    format!("上限（最大{max_items}件）に到達したため停止しました")
                }),
            );
        }
        if started_instant.elapsed() >= max_duration {
            break (
                AutoRunStatus::Stopped,
                AutoStopReason::MaxDurationReached,
                Some(if locale.is_en() {
                    format!("Reached stop time limit ({} min)", run.limits.max_minutes)
                } else {
                    format!("制限時間（{}分）に到達したため停止しました", run.limits.max_minutes)
                }),
            );
        }

        #[cfg(test)]
        {
            let maybe_hook = st.auto.hooks.lock().await.clone();
            if let Some(h) = maybe_hook.and_then(|h| h.before_step_scan) {
                h(step_index, &target_repo);
            }
        }

        // 最新の優先順で通常診断・Doctor を再実行し、残る候補の最優先1件を再生成する
        let repo_for_scan = target_repo.clone();
        let sample_for_scan = sample_repo.clone();
        let busy_for_scan = busy_paths.clone();
        let scan_res = tokio::task::spawn_blocking(move || {
            with_locale(locale, || {
                let graph = scan_repository(&repo_for_scan)?;
                let doctor = hc_doctor::diagnose(&repo_for_scan, &Default::default())?;
                let mut items =
                    collect_core_and_doctor(&graph, Some(&doctor), sample_for_scan.as_deref());
                sort_items(&mut items);
                let preview = evaluate_auto_preview(
                    &repo_for_scan,
                    &graph,
                    &mut items,
                    &busy_for_scan,
                );
                let pre_issue_counts = count_issue_signatures(&items);
                let pre_hashes = collect_harness_file_hashes(&repo_for_scan)?;
                Ok::<_, anyhow::Error>((items, preview, pre_issue_counts, pre_hashes))
            })
        })
        .await;

        let (items, preview, pre_issue_counts, pre_hashes) = match scan_res {
            Ok(Ok(data)) => data,
            Ok(Err(err)) => {
                break (
                    AutoRunStatus::Failed,
                    AutoStopReason::DiagnosticUnavailable,
                    Some(err.to_string()),
                );
            }
            Err(err) => {
                break (
                    AutoRunStatus::Failed,
                    AutoStopReason::DiagnosticUnavailable,
                    Some(err.to_string()),
                );
            }
        };

        let remaining_map: BTreeMap<String, ApprovedAutoCandidate> = remaining_approved
            .iter()
            .map(|c| (c.item_key.clone(), c.clone()))
            .collect();

        // 最新の優先順に沿って、承認済みマニフェストに含まれる最優先の1件を探す
        let next_item = items
            .iter()
            .find(|it| !it.sample && remaining_map.contains_key(&it.key));

        let Some(next_item) = next_item else {
            // 承認済みの残件がすべて診断一覧から消えていれば完了（既に解消済み）
            remaining_approved.clear();
            run.remaining_count = 0;
            break (AutoRunStatus::Completed, AutoStopReason::NoMoreCandidates, None);
        };

        let approved = remaining_map[&next_item.key].clone();
        let regenerated = preview
            .candidates
            .iter()
            .find(|c| c.item_key == approved.item_key)
            .cloned();

        let Some(candidate) = regenerated else {
            let reason_detail = exclusion_detail(next_item.auto_exclusion, locale);
            run.items.push(AutoStepRecord {
                item_key: approved.item_key.clone(),
                rule_id: approved.rule_id.clone(),
                path: approved.path.clone(),
                title: approved.title.clone(),
                status: AutoItemStatus::NeedsHuman,
                before_sha256: approved.before_sha256.clone(),
                after_sha256: approved.after_sha256.clone(),
                snapshot_id: None,
                verification: approved.verification.clone(),
                detail: Some(reason_detail.clone()),
                rollback_conflicts: Vec::new(),
            });
            remaining_approved.retain(|c| c.item_key != approved.item_key);
            run.remaining_count = remaining_approved.len();
            break (
                AutoRunStatus::Stopped,
                AutoStopReason::ConflictOrChanged,
                Some(reason_detail),
            );
        };

        // 事前提示した内容（前後ハッシュ・パス・ルール）と完全一致する場合だけ適用する
        if candidate.before_sha256 != approved.before_sha256
            || candidate.after_sha256 != approved.after_sha256
            || candidate.path != approved.path
            || candidate.rule_id != approved.rule_id
        {
            let msg: String = tr_loc(
                locale,
                "開始後にファイル内容が変化し、事前提示した差分と一致しないため適用を見送りました",
                "File content changed after start and no longer matches the approved diff",
            )
            .into();
            run.items.push(AutoStepRecord {
                item_key: approved.item_key.clone(),
                rule_id: approved.rule_id.clone(),
                path: approved.path.clone(),
                title: candidate.title.clone(),
                status: AutoItemStatus::NeedsHuman,
                before_sha256: approved.before_sha256.clone(),
                after_sha256: approved.after_sha256.clone(),
                snapshot_id: None,
                verification: candidate.verification.clone(),
                detail: Some(msg.clone()),
                rollback_conflicts: Vec::new(),
            });
            remaining_approved.retain(|c| c.item_key != approved.item_key);
            run.remaining_count = remaining_approved.len();
            break (
                AutoRunStatus::Stopped,
                AutoStopReason::ConflictOrChanged,
                Some(msg),
            );
        }

        // 同一原因の再発チェック
        let cause_key = (candidate.rule_id.clone(), candidate.path.clone());
        if attempted_causes.contains(&cause_key) {
            let msg: String = tr_loc(
                locale,
                "同一原因の指摘が再発したため安全のため停止しました",
                "Stopped because the same cause reappeared during this run",
            )
            .into();
            break (
                AutoRunStatus::Stopped,
                AutoStopReason::RepeatedFailure,
                Some(msg),
            );
        }

        // 書き込み排他制御を取得し、適用→検証→（失敗時）復元を不可分に進める
        let _write_guard = st.write_lock.lock().await;

        // 書き込み直前に停止・リポジトリ切替を再確認（未書き込みなら即停止）
        if repo_switched_flag.load(Ordering::SeqCst) || st.repo_generation() != start_repo_gen {
            break (
                AutoRunStatus::Stopped,
                AutoStopReason::RepoSwitched,
                Some(
                    tr_loc(
                        locale,
                        "リポジトリが切り替わったため適用を停止しました",
                        "Stopped because the active repository switched",
                    )
                    .into(),
                ),
            );
        }
        if stop_flag.load(Ordering::SeqCst) {
            break (
                AutoRunStatus::Stopped,
                AutoStopReason::UserStopped,
                Some(
                    tr_loc(
                        locale,
                        "利用者の停止操作により適用を停止しました",
                        "Stopped by user request",
                    )
                    .into(),
                ),
            );
        }

        // 適用開始を永続化（万一クラッシュした場合は未検証レコードとして起動後リカバリされる）
        run.phase = AutoPhase::Applying;
        run.current_item = Some(AutoCurrentStep {
            item_key: candidate.item_key.clone(),
            rule_id: candidate.rule_id.clone(),
            path: candidate.path.clone(),
            title: candidate.title.clone(),
            phase: AutoPhase::Applying,
            verification: candidate.verification.clone(),
            snapshot_id: None,
        });
        sync_active_and_notify(&st, &target_repo, &run).await;

        let repo_apply = target_repo.clone();
        let plan_apply = candidate.plan.clone();
        let expected_before = candidate.before_sha256.clone();
        let target_rel = candidate.path.clone();
        let apply_res = tokio::task::spawn_blocking(move || {
            with_locale(locale, || {
                let current_bytes = fs::read(repo_apply.join(&target_rel))
                    .with_context(|| format!("{target_rel} の読み込みに失敗"))?;
                if sha256_hex(&current_bytes) != expected_before {
                    anyhow::bail!(
                        "{}: {}",
                        target_rel,
                        tr(
                            "適用直前にファイル内容が変化したため書き込みを中止しました",
                            "File content changed just before apply; write aborted"
                        )
                    );
                }
                apply_transaction(&repo_apply, &plan_apply, None)
            })
        })
        .await;

        let snapshot = match apply_res {
            Ok(Ok(snap)) => snap,
            Ok(Err(err)) => {
                let msg = err.to_string();
                run.current_item = None;
                run.items.push(AutoStepRecord {
                    item_key: candidate.item_key.clone(),
                    rule_id: candidate.rule_id.clone(),
                    path: candidate.path.clone(),
                    title: candidate.title.clone(),
                    status: AutoItemStatus::NeedsHuman,
                    before_sha256: candidate.before_sha256.clone(),
                    after_sha256: candidate.after_sha256.clone(),
                    snapshot_id: None,
                    verification: candidate.verification.clone(),
                    detail: Some(msg.clone()),
                    rollback_conflicts: Vec::new(),
                });
                remaining_approved.retain(|c| c.item_key != candidate.item_key);
                run.remaining_count = remaining_approved.len();
                break (
                    AutoRunStatus::Stopped,
                    AutoStopReason::ConflictOrChanged,
                    Some(msg),
                );
            }
            Err(err) => {
                run.current_item = None;
                break (
                    AutoRunStatus::Failed,
                    AutoStopReason::ConflictOrChanged,
                    Some(err.to_string()),
                );
            }
        };

        // 書き込み済みになったので検証フェーズへ（ここで停止操作が来ても検証または復元まで完了させる）
        run.phase = AutoPhase::Verifying;
        if let Some(cur) = run.current_item.as_mut() {
            cur.phase = AutoPhase::Verifying;
            cur.snapshot_id = Some(snapshot.id.clone());
        }
        sync_active_and_notify(&st, &target_repo, &run).await;

        #[cfg(test)]
        {
            let maybe_hook = st.auto.hooks.lock().await.clone();
            if let Some(h) = maybe_hook.and_then(|h| h.after_apply_before_verify) {
                h(step_index, candidate.clone(), target_repo.clone()).await;
            }
        }

        // Step 3: 検証（通常診断 + Doctor + 意図しない変更なし）
        let repo_verify = target_repo.clone();
        let sample_verify = sample_repo.clone();
        let cand_verify = candidate.clone();
        let pre_counts_verify = pre_issue_counts.clone();
        let pre_hashes_verify = pre_hashes.clone();

        #[cfg(test)]
        let extra_verify_hook = st
            .auto
            .hooks
            .lock()
            .await
            .clone()
            .and_then(|h| h.extra_verify);

        let verify_res = tokio::task::spawn_blocking(move || {
            with_locale(locale, || {
                let outcome = verify_applied_step(
                    &repo_verify,
                    sample_verify.as_deref(),
                    &cand_verify,
                    &pre_counts_verify,
                    &pre_hashes_verify,
                );
                #[cfg(test)]
                if outcome.is_ok() {
                    if let Some(hook) = extra_verify_hook {
                        if let Err(msg) = hook(step_index, &cand_verify, &repo_verify) {
                            return Err(msg);
                        }
                    }
                }
                outcome
            })
        })
        .await;

        let verify_outcome = match verify_res {
            Ok(res) => res,
            Err(err) => Err(err.to_string()),
        };

        match verify_outcome {
            Ok(verified_detail) => {
                applied_count += 1;
                attempted_causes.insert(cause_key);
                remaining_approved.retain(|c| c.item_key != candidate.item_key);
                run.remaining_count = remaining_approved.len();
                run.current_item = None;
                run.items.push(AutoStepRecord {
                    item_key: candidate.item_key,
                    rule_id: candidate.rule_id,
                    path: candidate.path,
                    title: candidate.title,
                    status: AutoItemStatus::Resolved,
                    before_sha256: candidate.before_sha256,
                    after_sha256: candidate.after_sha256,
                    snapshot_id: Some(snapshot.id),
                    verification: candidate.verification,
                    detail: Some(verified_detail),
                    rollback_conflicts: Vec::new(),
                });
                #[cfg(test)]
                {
                    step_index += 1;
                }
                sync_active_and_notify(&st, &target_repo, &run).await;
            }
            Err(failure_reason) => {
                // Step 4: 検証失敗・悪化・検証不能 → 直前の1件だけ復元して停止する
                run.phase = AutoPhase::RollingBack;
                if let Some(cur) = run.current_item.as_mut() {
                    cur.phase = AutoPhase::RollingBack;
                }
                sync_active_and_notify(&st, &target_repo, &run).await;

                let repo_rb = target_repo.clone();
                let snap_id_rb = snapshot.id.clone();
                let rb_res = tokio::task::spawn_blocking(move || {
                    with_locale(locale, || rollback_snapshot_checked(&repo_rb, &snap_id_rb))
                })
                .await;

                remaining_approved.retain(|c| c.item_key != candidate.item_key);
                run.remaining_count = remaining_approved.len();
                run.current_item = None;

                match rb_res {
                    Ok(Ok(RollbackResult::Restored { .. })) => {
                        let detail = format!(
                            "{} — {}",
                            failure_reason,
                            tr_loc(
                                locale,
                                "直前の変更を自動復元して停止しました",
                                "Automatically rolled back the last change and stopped"
                            )
                        );
                        run.items.push(AutoStepRecord {
                            item_key: candidate.item_key,
                            rule_id: candidate.rule_id,
                            path: candidate.path,
                            title: candidate.title,
                            status: AutoItemStatus::RolledBack,
                            before_sha256: candidate.before_sha256,
                            after_sha256: candidate.after_sha256,
                            snapshot_id: Some(snapshot.id),
                            verification: candidate.verification,
                            detail: Some(detail.clone()),
                            rollback_conflicts: Vec::new(),
                        });
                        break (
                            AutoRunStatus::Failed,
                            AutoStopReason::VerificationFailedRolledBack,
                            Some(detail),
                        );
                    }
                    Ok(Ok(RollbackResult::Deferred { conflicts })) => {
                        let detail = format!(
                            "{} — {}",
                            failure_reason,
                            tr_loc(
                                locale,
                                "復元前の内容照合で外部編集を検知したため上書きせず復元を保留しました",
                                "Rollback deferred because external edits were detected after apply"
                            )
                        );
                        run.items.push(AutoStepRecord {
                            item_key: candidate.item_key,
                            rule_id: candidate.rule_id,
                            path: candidate.path,
                            title: candidate.title,
                            status: AutoItemStatus::RollbackDeferred,
                            before_sha256: candidate.before_sha256,
                            after_sha256: candidate.after_sha256,
                            snapshot_id: Some(snapshot.id),
                            verification: candidate.verification,
                            detail: Some(detail.clone()),
                            rollback_conflicts: conflicts,
                        });
                        break (
                            AutoRunStatus::Failed,
                            AutoStopReason::RollbackDeferred,
                            Some(detail),
                        );
                    }
                    Ok(Err(err)) => {
                        let detail = format!("{failure_reason} — rollback error: {err}");
                        run.items.push(AutoStepRecord {
                            item_key: candidate.item_key,
                            rule_id: candidate.rule_id,
                            path: candidate.path,
                            title: candidate.title,
                            status: AutoItemStatus::RollbackDeferred,
                            before_sha256: candidate.before_sha256,
                            after_sha256: candidate.after_sha256,
                            snapshot_id: Some(snapshot.id),
                            verification: candidate.verification,
                            detail: Some(detail.clone()),
                            rollback_conflicts: Vec::new(),
                        });
                        break (
                            AutoRunStatus::Failed,
                            AutoStopReason::RollbackDeferred,
                            Some(detail),
                        );
                    }
                    Err(err) => {
                        let detail = format!("{failure_reason} — rollback task error: {err}");
                        run.items.push(AutoStepRecord {
                            item_key: candidate.item_key,
                            rule_id: candidate.rule_id,
                            path: candidate.path,
                            title: candidate.title,
                            status: AutoItemStatus::RollbackDeferred,
                            before_sha256: candidate.before_sha256,
                            after_sha256: candidate.after_sha256,
                            snapshot_id: Some(snapshot.id),
                            verification: candidate.verification,
                            detail: Some(detail.clone()),
                            rollback_conflicts: Vec::new(),
                        });
                        break (
                            AutoRunStatus::Failed,
                            AutoStopReason::RollbackDeferred,
                            Some(detail),
                        );
                    }
                }
            }
        }
    };

    // 未着手の承認済み候補を「未着手 (Pending)」として記録する
    for rem in remaining_approved {
        run.items.push(AutoStepRecord {
            item_key: rem.item_key,
            rule_id: rem.rule_id,
            path: rem.path,
            title: rem.title,
            status: AutoItemStatus::Pending,
            before_sha256: rem.before_sha256,
            after_sha256: rem.after_sha256,
            snapshot_id: None,
            verification: rem.verification,
            detail: None,
            rollback_conflicts: Vec::new(),
        });
    }

    run.status = final_status;
    run.phase = AutoPhase::Finished;
    run.finished_at = Some(Utc::now().to_rfc3339());
    run.stop_reason = Some(final_reason);
    run.stop_detail = final_detail;
    run.current_item = None;
    run.remaining_count = 0;

    let _ = st.auto.upsert_run_record(&target_repo, &run).await;

    // 実行中状態を解除し、キャッシュ無効化＋単一の最終通知を送信する
    {
        let mut guard = st.auto.active.lock().await;
        *guard = None;
    }
    st.auto.running_atomic.store(false, Ordering::SeqCst);
    st.invalidate_scan_cache().await;

    let current_repo = st.repo_root.read().await.clone();
    if current_repo == target_repo {
        if let Ok(status) = st.auto.status_for_repo(&target_repo).await {
            let _ = st.ws_tx.send(WsEvent::AutoUpdated(status));
        }
        let _ = st.ws_tx.send(WsEvent::GraphChanged {
            repo_root: target_repo.to_string_lossy().to_string(),
        });
    }

    done.notify_waiters();
}

async fn sync_active_and_notify(st: &Arc<StudioState>, target_repo: &Path, run: &AutoRunRecord) {
    {
        let mut guard = st.auto.active.lock().await;
        if let Some(ctrl) = guard.as_mut() {
            if ctrl.run.id == run.id {
                let stop_req = ctrl.run.stop_requested;
                ctrl.run = run.clone();
                ctrl.run.stop_requested = stop_req;
            }
        }
    }
    let _ = st.auto.upsert_run_record(target_repo, run).await;
    let current_repo = st.repo_root.read().await.clone();
    if current_repo == target_repo {
        if let Ok(status) = st.auto.status_for_repo(target_repo).await {
            let _ = st.ws_tx.send(WsEvent::AutoUpdated(status));
        }
    }
}

type IssueSignature = (Option<&'static str>, Option<String>, String, Option<String>);

fn count_issue_signatures(
    items: &[crate::improvements::Improvement],
) -> BTreeMap<IssueSignature, usize> {
    let mut counts = BTreeMap::new();
    for i in items.iter().filter(|i| !i.sample) {
        let sig = (i.rule_id, i.code.clone(), i.path.clone(), i.field.clone());
        *counts.entry(sig).or_insert(0) += 1;
    }
    counts
}

/// 適用後の4条件（対象解消・当該ルールがunknownでない・新規失敗なし・意図外変更なし）を検証する。
fn verify_applied_step(
    repo: &Path,
    sample: Option<&Path>,
    candidate: &AutoCandidate,
    pre_issue_counts: &BTreeMap<IssueSignature, usize>,
    pre_hashes: &BTreeMap<String, String>,
) -> std::result::Result<String, String> {
    // 1. 意図した箇所以外に変更がないこと（ハッシュ照合）
    let post_hashes = collect_harness_file_hashes(repo).map_err(|e| e.to_string())?;
    if post_hashes.get(&candidate.path).map(String::as_str) != Some(candidate.after_sha256.as_str())
    {
        return Err(tr(
            "対象ファイルの内容が適用後の期待ハッシュと一致しません",
            "Target file hash does not match the expected post-apply content",
        )
        .into());
    }
    for (path, before_hash) in pre_hashes {
        if path == &candidate.path {
            continue;
        }
        if post_hashes.get(path) != Some(before_hash) {
            return Err(format!(
                "{}: {path}",
                tr(
                    "意図した箇所以外のファイルに変更または削除を検出しました",
                    "Detected an unintended modification or deletion outside the target file"
                )
            ));
        }
    }
    for path in post_hashes.keys() {
        if path != &candidate.path && !pre_hashes.contains_key(path) {
            return Err(format!(
                "{}: {path}",
                tr(
                    "意図した箇所以外に新規ファイルの作成を検出しました",
                    "Detected an unintended new file outside the target file"
                )
            ));
        }
    }

    // 2. 通常診断と Doctor を再実行
    let post_graph = scan_repository(repo).map_err(|e| {
        format!(
            "{}: {e}",
            tr("再診断（通常診断）に失敗しました", "Failed to re-run Studio scan")
        )
    })?;
    let post_doctor = hc_doctor::diagnose(repo, &Default::default()).map_err(|e| {
        format!(
            "{}: {e}",
            tr("再診断（Doctor）に失敗しました", "Failed to re-run Harness Doctor")
        )
    })?;

    // 3. 当該ルールが確認不能 (unknown) になっていないこと
    if let Some(rule) = post_doctor.results.iter().find(|r| r.id == candidate.rule_id) {
        if rule.status == "unknown" {
            return Err(format!(
                "{} ({})",
                tr(
                    "適用後に当該ルールが確認不能 (unknown) になりました",
                    "Target rule became unknown after apply"
                ),
                candidate.rule_id
            ));
        }
    } else {
        return Err(format!(
            "{} ({})",
            tr(
                "再診断結果に当該ルールが含まれていません",
                "Target rule missing from post-apply diagnostics"
            ),
            candidate.rule_id
        ));
    }

    // 4. 対象が解消し、新たな失敗が増えていないこと
    let post_items = collect_core_and_doctor(&post_graph, Some(&post_doctor), sample);
    if post_items
        .iter()
        .any(|i| !i.sample && i.rule_id == Some(candidate.rule_id.as_str()) && i.path == candidate.path)
    {
        return Err(format!(
            "{}: {}",
            tr(
                "適用後も対象の指摘が解消されていません",
                "Target finding was not resolved after apply"
            ),
            candidate.path
        ));
    }

    // LOP-001 固有検証: フロントマター内の単一フレームの max_iterations が 5 になっていること
    if candidate.rule_id == "LOP-001" {
        let max_iter_ok =
            hc_doctor::quickfix::verify_lop001_single_frame_limit(repo, &candidate.path, 5)
                .map_err(|e| e.to_string())?;
        if !max_iter_ok {
            return Err(format!(
                "{}: {}",
                tr(
                    "フレームの上限値が 5 として読み込まれませんでした",
                    "Workflow loop frame did not verify with max_iterations: 5"
                ),
                candidate.path
            ));
        }
    }

    // CTX-005 固有検証: 統合前と同じ指示が @AGENTS.md 経由で読み込まれること
    if candidate.rule_id == "CTX-005" {
        let consolidated =
            hc_doctor::quickfix::verify_ctx005_consolidated(repo, &candidate.before_sha256)
                .map_err(|e| e.to_string())?;
        if !consolidated {
            return Err(tr(
                "統合後の指示内容が統合前と同じであることを確認できませんでした",
                "Could not confirm that the consolidated instructions match the original",
            )
            .into());
        }
    }

    // 新たな失敗が 1 件も増えていないこと（挿入による行番号ずれでの誤検知を防ぎつつ増分を厳密検査）
    let post_counts = count_issue_signatures(&post_items);
    let mut new_failures: Vec<String> = Vec::new();
    for (sig, &post_count) in &post_counts {
        let pre_count = pre_issue_counts.get(sig).copied().unwrap_or(0);
        if post_count > pre_count {
            let code = sig
                .0
                .map(String::from)
                .or_else(|| sig.1.clone())
                .unwrap_or_default();
            if sig.2.is_empty() {
                new_failures.push(code);
            } else {
                new_failures.push(format!("{code} ({})", sig.2));
            }
        }
    }

    if !new_failures.is_empty() {
        return Err(format!(
            "{}: {}",
            tr(
                "適用後に新たな指摘が発生しました",
                "New findings appeared after apply"
            ),
            new_failures.join(", ")
        ));
    }

    Ok(format!(
        "{} ({})",
        tr(
            "検証通過: 対象解消・新規失敗0件・意図外変更なし",
            "Verified: finding resolved, 0 new failures, no unintended changes"
        ),
        candidate.verification
    ))
}

/// リポジトリ内のハーネス許可スコープに属する全ファイルの SHA-256 ハッシュを収集する。
fn collect_harness_file_hashes(repo: &Path) -> Result<BTreeMap<String, String>> {
    let mut map = BTreeMap::new();
    let walker = WalkBuilder::new(repo)
        .hidden(false)
        .git_ignore(false)
        .git_global(false)
        .git_exclude(false)
        .filter_entry(|entry| {
            let name = entry.file_name().to_string_lossy();
            !matches!(name.as_ref(), ".git" | "node_modules" | "target" | ".snapshots")
        })
        .build();

    for entry in walker.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let Ok(rel_os) = path.strip_prefix(repo) else {
            continue;
        };
        let rel = rel_os.to_string_lossy().replace('\\', "/");
        if is_allowed_path(&rel) {
            let bytes = fs::read(path)
                .with_context(|| format!("{rel} のハッシュ計算に失敗"))?;
            map.insert(rel, sha256_hex(&bytes));
        }
    }
    Ok(map)
}

fn exclusion_detail(reason: Option<AutoExclusionReason>, locale: Locale) -> String {
    match reason {
        Some(AutoExclusionReason::ConflictOrDirty) => tr_loc(
            locale,
            "未保存の編集または未適用の差分と競合するため見送りました",
            "Skipped due to conflict with an unsaved edit or pending diff",
        )
        .into(),
        Some(AutoExclusionReason::ExistingValueChange) => tr_loc(
            locale,
            "既存の上限値が設定されたため個別対応へ回しました",
            "Existing limit value detected; deferred to manual review",
        )
        .into(),
        Some(AutoExclusionReason::LimitMismatch) => tr_loc(
            locale,
            "説明・引き継ぎ条件の上限指定が既定値5と一致しなくなったため見送りました",
            "Description or escalation limit no longer matches default 5",
        )
        .into(),
        Some(AutoExclusionReason::ContentMismatch) => tr_loc(
            locale,
            "AGENTS.md と CLAUDE.md が完全一致しなくなったため見送りました",
            "AGENTS.md and CLAUDE.md are no longer identical",
        )
        .into(),
        Some(AutoExclusionReason::ImportsNotPreserved) => tr_loc(
            locale,
            "@参照の展開後に同じ指示が保たれると確認できないため見送りました",
            "Could not confirm that @imports would still expand to the same instructions",
        )
        .into(),
        _ => tr_loc(
            locale,
            "開始後にファイル内容または条件が変化したため個別確認へ回しました",
            "File content or eligibility changed after start; deferred to manual review",
        )
        .into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::improvements::scan_full;
    use hc_core::sandbox::rollback_snapshot;
    use std::sync::atomic::AtomicUsize;
    use tempfile::tempdir;

    fn workflow_missing_limit(name: &str) -> String {
        format!(
            "\
---
name: {name}
description: Feature workflow
# keep this comment intact
loop_frames:
  - id: f1
    label: Feature loop
    node_ids:
      - impl
    exit_condition: tests pass
    escalation_target: 5回失敗時は人間へエスカレーション
---

# {name}
Stop after 5 failed attempts.
"
        )
    }

    fn setup_two_workflow_repo() -> (tempfile::TempDir, PathBuf, String, String) {
        let dir = tempdir().unwrap();
        let wf_dir = dir.path().join(".harness/workflows");
        fs::create_dir_all(&wf_dir).unwrap();
        let content_a = workflow_missing_limit("a-loop");
        let content_b = workflow_missing_limit("b-loop");
        fs::write(wf_dir.join("a-loop.md"), &content_a).unwrap();
        fs::write(wf_dir.join("b-loop.md"), &content_b).unwrap();
        let root = dir.path().canonicalize().unwrap();
        (dir, root, content_a, content_b)
    }

    fn approved_from_preview(repo: &Path) -> Vec<ApprovedAutoCandidate> {
        let overview = scan_full(repo, None, &[], &[], 1).unwrap();
        overview
            .auto_preview
            .candidates
            .into_iter()
            .map(|c| ApprovedAutoCandidate {
                item_key: c.item_key,
                rule_id: c.rule_id,
                path: c.path,
                before_sha256: c.before_sha256,
                after_sha256: c.after_sha256,
                title: c.title,
                verification: c.verification,
            })
            .collect()
    }

    #[tokio::test]
    async fn unattended_auto_resolves_two_files_supports_individual_rollback_and_safe_rerun() {
        let (_dir, repo, orig_a, _orig_b) = setup_two_workflow_repo();
        let state = StudioState::new_for_test(repo.clone());
        let approved = approved_from_preview(&repo);
        assert_eq!(approved.len(), 2);

        start_auto_run(
            state.clone(),
            AutoStartRequest {
                repo_root: repo.to_string_lossy().into(),
                approved_candidates: approved.clone(),
                busy_paths: vec![],
            },
            Locale::Ja,
        )
        .await
        .unwrap();
        state.auto.wait_until_idle().await;

        let status = state.auto.status_for_repo(&repo).await.unwrap();
        assert!(status.active_run.is_none());
        let run = status.latest_run.unwrap();
        assert_eq!(
            run.status,
            AutoRunStatus::Completed,
            "stop_reason={:?} stop_detail={:?} items={:?}",
            run.stop_reason,
            run.stop_detail,
            run.items
        );
        assert_eq!(run.stop_reason, Some(AutoStopReason::NoMoreCandidates));
        assert_eq!(run.items.len(), 2);
        assert!(run.items.iter().all(|i| i.status == AutoItemStatus::Resolved));
        assert!(run.items.iter().all(|i| i.snapshot_id.is_some()));

        let after_a = fs::read_to_string(repo.join(".harness/workflows/a-loop.md")).unwrap();
        let after_b = fs::read_to_string(repo.join(".harness/workflows/b-loop.md")).unwrap();
        assert!(after_a.contains("max_iterations: 5"));
        assert!(after_a.contains("# keep this comment intact"));
        assert!(after_b.contains("max_iterations: 5"));

        // Doctor の LOP-001 が pass になっていること
        let post_overview = scan_full(&repo, None, &[], &[], 2).unwrap();
        assert_eq!(post_overview.auto_preview.candidates.len(), 0);
        let lop = post_overview
            .doctor
            .unwrap()
            .results
            .into_iter()
            .find(|r| r.id == "LOP-001")
            .unwrap();
        assert_eq!(lop.status, "pass");

        // 同じ承認リストで再実行しても意図しない変更は 0 件
        start_auto_run(
            state.clone(),
            AutoStartRequest {
                repo_root: repo.to_string_lossy().into(),
                approved_candidates: approved,
                busy_paths: vec![],
            },
            Locale::Ja,
        )
        .await
        .unwrap();
        state.auto.wait_until_idle().await;
        assert_eq!(
            fs::read_to_string(repo.join(".harness/workflows/a-loop.md")).unwrap(),
            after_a
        );
        assert_eq!(
            fs::read_to_string(repo.join(".harness/workflows/b-loop.md")).unwrap(),
            after_b
        );

        // 成功済みの 1 件目だけを履歴から個別復元できる
        let snap_a = run
            .items
            .iter()
            .find(|i| i.path == ".harness/workflows/a-loop.md")
            .unwrap()
            .snapshot_id
            .as_deref()
            .unwrap();
        rollback_snapshot(&repo, snap_a).unwrap();
        assert_eq!(
            fs::read_to_string(repo.join(".harness/workflows/a-loop.md")).unwrap(),
            orig_a
        );
        assert_eq!(
            fs::read_to_string(repo.join(".harness/workflows/b-loop.md")).unwrap(),
            after_b
        );
    }

    const ROOT_GUIDE: &str = "# Guide\n\n- Never edit generated files.\n- Run `cargo test` before finishing.\n\n@docs/style.md\n";

    fn setup_identical_guides() -> (tempfile::TempDir, PathBuf) {
        let dir = tempdir().unwrap();
        fs::create_dir(dir.path().join("docs")).unwrap();
        fs::write(dir.path().join("docs/style.md"), "Use short names.\n").unwrap();
        fs::write(dir.path().join("AGENTS.md"), ROOT_GUIDE).unwrap();
        fs::write(dir.path().join("CLAUDE.md"), ROOT_GUIDE).unwrap();
        let root = dir.path().canonicalize().unwrap();
        (dir, root)
    }

    async fn run_auto(
        state: &Arc<StudioState>,
        repo: &Path,
        approved: Vec<ApprovedAutoCandidate>,
        busy_paths: Vec<String>,
    ) -> AutoRunRecord {
        let req = AutoStartRequest {
            repo_root: repo.to_string_lossy().into(),
            approved_candidates: approved,
            busy_paths,
        };
        start_auto_run(state.clone(), req, Locale::Ja).await.unwrap();
        state.auto.wait_until_idle().await;
        state.auto.status_for_repo(repo).await.unwrap().latest_run.unwrap()
    }

    #[tokio::test]
    async fn identical_root_guides_are_consolidated_and_can_be_restored() {
        let (_dir, repo) = setup_identical_guides();
        let state = StudioState::new_for_test(repo.clone());
        let approved = approved_from_preview(&repo);
        assert_eq!(approved.len(), 1);

        let run = run_auto(&state, &repo, approved, vec![]).await;
        assert_eq!(run.status, AutoRunStatus::Completed, "{:?}", run.items);
        assert_eq!(run.items[0].status, AutoItemStatus::Resolved);
        assert_eq!(fs::read_to_string(repo.join("CLAUDE.md")).unwrap(), "@AGENTS.md\n");
        assert_eq!(fs::read_to_string(repo.join("AGENTS.md")).unwrap(), ROOT_GUIDE);
        assert!(approved_from_preview(&repo).is_empty());

        rollback_snapshot(&repo, run.items[0].snapshot_id.as_deref().unwrap()).unwrap();
        assert_eq!(fs::read_to_string(repo.join("CLAUDE.md")).unwrap(), ROOT_GUIDE);
    }

    #[tokio::test]
    async fn guides_that_differ_or_are_being_edited_after_approval_are_not_written() {
        let (_dir, repo) = setup_identical_guides();
        let state = StudioState::new_for_test(repo.clone());
        let approved = approved_from_preview(&repo);

        let run = run_auto(&state, &repo, approved.clone(), vec!["AGENTS.md".into()]).await;
        assert_eq!(run.items[0].status, AutoItemStatus::NeedsHuman);
        assert_eq!(fs::read_to_string(repo.join("CLAUDE.md")).unwrap(), ROOT_GUIDE);

        // 承認後に正本だけが変わると、CLAUDE.md のハッシュは同じでも統合しない
        let edited = format!("{ROOT_GUIDE}\n");
        fs::write(repo.join("AGENTS.md"), &edited).unwrap();
        let run = run_auto(&state, &repo, approved, vec![]).await;
        assert_eq!(run.stop_reason, Some(AutoStopReason::ConflictOrChanged));
        assert_eq!(run.items[0].status, AutoItemStatus::NeedsHuman);
        assert_eq!(fs::read_to_string(repo.join("CLAUDE.md")).unwrap(), ROOT_GUIDE);
        assert_eq!(fs::read_to_string(repo.join("AGENTS.md")).unwrap(), edited);
    }

    #[tokio::test]
    async fn consolidation_is_rolled_back_when_agents_md_changes_before_verification() {
        let (_dir, repo) = setup_identical_guides();
        let state = StudioState::new_for_test(repo.clone());
        let approved = approved_from_preview(&repo);
        state
            .auto
            .set_test_hooks(AutoTestHooks {
                after_apply_before_verify: Some(Arc::new(|_, _, repo| {
                    Box::pin(async move {
                        fs::write(repo.join("AGENTS.md"), "# Replaced\n").unwrap();
                    })
                })),
                ..Default::default()
            })
            .await;

        let run = run_auto(&state, &repo, approved, vec![]).await;
        assert_eq!(run.stop_reason, Some(AutoStopReason::VerificationFailedRolledBack));
        assert_eq!(run.items[0].status, AutoItemStatus::RolledBack);
        assert_eq!(fs::read_to_string(repo.join("CLAUDE.md")).unwrap(), ROOT_GUIDE);
        assert_eq!(fs::read_to_string(repo.join("AGENTS.md")).unwrap(), "# Replaced\n");
    }

    #[tokio::test]
    async fn second_item_verification_failure_rolls_back_only_second_item() {
        let (_dir, repo, _orig_a, orig_b) = setup_two_workflow_repo();
        let state = StudioState::new_for_test(repo.clone());
        let approved = approved_from_preview(&repo);
        assert_eq!(approved.len(), 2);

        state
            .auto
            .set_test_hooks(AutoTestHooks {
                extra_verify: Some(Arc::new(|idx, _cand, _repo| {
                    if idx == 1 {
                        Err("simulated verification regression on 2nd item".into())
                    } else {
                        Ok(())
                    }
                })),
                ..Default::default()
            })
            .await;

        start_auto_run(
            state.clone(),
            AutoStartRequest {
                repo_root: repo.to_string_lossy().into(),
                approved_candidates: approved,
                busy_paths: vec![],
            },
            Locale::Ja,
        )
        .await
        .unwrap();
        state.auto.wait_until_idle().await;

        let run = state.auto.status_for_repo(&repo).await.unwrap().latest_run.unwrap();
        assert_eq!(run.status, AutoRunStatus::Failed);
        assert_eq!(
            run.stop_reason,
            Some(AutoStopReason::VerificationFailedRolledBack)
        );
        assert_eq!(run.items.len(), 2);
        assert_eq!(run.items[0].status, AutoItemStatus::Resolved);
        assert_eq!(run.items[1].status, AutoItemStatus::RolledBack);

        // 1件目は適用維持、2件目だけ元に戻る
        assert!(
            fs::read_to_string(repo.join(".harness/workflows/a-loop.md"))
                .unwrap()
                .contains("max_iterations: 5")
        );
        assert_eq!(
            fs::read_to_string(repo.join(".harness/workflows/b-loop.md")).unwrap(),
            orig_b
        );
    }

    #[tokio::test]
    async fn external_edit_after_apply_defers_rollback_with_diff_without_overwriting() {
        let (_dir, repo, _orig_a, orig_b) = setup_two_workflow_repo();
        let state = StudioState::new_for_test(repo.clone());
        let approved = approved_from_preview(&repo);

        state
            .auto
            .set_test_hooks(AutoTestHooks {
                after_apply_before_verify: Some(Arc::new(|idx, cand, repo_root| {
                    Box::pin(async move {
                        if idx == 0 {
                            let p = repo_root.join(&cand.path);
                            let mut text = fs::read_to_string(&p).unwrap();
                            text.push_str("\n# external human edit\n");
                            fs::write(&p, text).unwrap();
                        }
                    })
                })),
                ..Default::default()
            })
            .await;

        start_auto_run(
            state.clone(),
            AutoStartRequest {
                repo_root: repo.to_string_lossy().into(),
                approved_candidates: approved,
                busy_paths: vec![],
            },
            Locale::Ja,
        )
        .await
        .unwrap();
        state.auto.wait_until_idle().await;

        let run = state.auto.status_for_repo(&repo).await.unwrap().latest_run.unwrap();
        assert_eq!(run.status, AutoRunStatus::Failed);
        assert_eq!(run.stop_reason, Some(AutoStopReason::RollbackDeferred));
        assert_eq!(run.items[0].status, AutoItemStatus::RollbackDeferred);
        assert_eq!(run.items[0].rollback_conflicts.len(), 1);
        assert!(
            run.items[0].rollback_conflicts[0]
                .unified_diff
                .contains("+# external human edit")
        );
        assert_eq!(run.items[1].status, AutoItemStatus::Pending);

        // 外部編集が上書きされず残り、2件目も未着手のまま
        assert!(
            fs::read_to_string(repo.join(".harness/workflows/a-loop.md"))
                .unwrap()
                .contains("# external human edit")
        );
        assert_eq!(
            fs::read_to_string(repo.join(".harness/workflows/b-loop.md")).unwrap(),
            orig_b
        );
    }

    #[tokio::test]
    async fn external_edit_before_apply_skips_second_item_with_zero_unintended_writes() {
        let (_dir, repo, _orig_a, orig_b) = setup_two_workflow_repo();
        let state = StudioState::new_for_test(repo.clone());
        let approved = approved_from_preview(&repo);
        let edited_b = format!("{orig_b}\n# edited before 2nd step\n");
        let edited_b_clone = edited_b.clone();

        state
            .auto
            .set_test_hooks(AutoTestHooks {
                before_step_scan: Some(Arc::new(move |idx, repo_root| {
                    if idx == 1 {
                        fs::write(
                            repo_root.join(".harness/workflows/b-loop.md"),
                            &edited_b_clone,
                        )
                        .unwrap();
                    }
                })),
                ..Default::default()
            })
            .await;

        start_auto_run(
            state.clone(),
            AutoStartRequest {
                repo_root: repo.to_string_lossy().into(),
                approved_candidates: approved,
                busy_paths: vec![],
            },
            Locale::Ja,
        )
        .await
        .unwrap();
        state.auto.wait_until_idle().await;

        let run = state.auto.status_for_repo(&repo).await.unwrap().latest_run.unwrap();
        assert_eq!(run.status, AutoRunStatus::Stopped);
        assert_eq!(run.stop_reason, Some(AutoStopReason::ConflictOrChanged));
        assert_eq!(run.items[0].status, AutoItemStatus::Resolved);
        assert_eq!(run.items[1].status, AutoItemStatus::NeedsHuman);
        assert_eq!(
            fs::read_to_string(repo.join(".harness/workflows/b-loop.md")).unwrap(),
            edited_b
        );
    }

    #[tokio::test]
    async fn user_stop_finishes_written_item_and_leaves_remaining_pending() {
        let (_dir, repo, _orig_a, orig_b) = setup_two_workflow_repo();
        let state = StudioState::new_for_test(repo.clone());
        let approved = approved_from_preview(&repo);
        let st_for_hook = state.clone();

        state
            .auto
            .set_test_hooks(AutoTestHooks {
                after_apply_before_verify: Some(Arc::new(move |idx, _cand, _repo| {
                    let st = st_for_hook.clone();
                    Box::pin(async move {
                        if idx == 0 {
                            // 書き込み直後に停止を要求
                            st.auto.request_stop(false).await;
                        }
                    })
                })),
                ..Default::default()
            })
            .await;

        start_auto_run(
            state.clone(),
            AutoStartRequest {
                repo_root: repo.to_string_lossy().into(),
                approved_candidates: approved,
                busy_paths: vec![],
            },
            Locale::Ja,
        )
        .await
        .unwrap();
        state.auto.wait_until_idle().await;

        let run = state.auto.status_for_repo(&repo).await.unwrap().latest_run.unwrap();
        assert_eq!(run.status, AutoRunStatus::Stopped);
        assert_eq!(run.stop_reason, Some(AutoStopReason::UserStopped));
        assert_eq!(run.items[0].status, AutoItemStatus::Resolved);
        assert_eq!(run.items[1].status, AutoItemStatus::Pending);
        assert_eq!(
            fs::read_to_string(repo.join(".harness/workflows/b-loop.md")).unwrap(),
            orig_b
        );
    }

    #[tokio::test]
    async fn crash_recovery_on_restart_surfaces_unverified_record_and_blocks_new_auto() {
        let (_dir, repo, orig_a, orig_b) = setup_two_workflow_repo();
        let auto_dir = tempdir().unwrap();
        let approved = approved_from_preview(&repo);

        // 異常終了直前の Running + Verifying 状態の台帳を書き込んで再起動を再現する
        let mgr_before_crash = AutoManager::new(Some(auto_dir.path().to_path_buf()));
        let crashed_run = AutoRunRecord {
            id: "crashed-run-1".into(),
            repo_root: repo.to_string_lossy().into(),
            status: AutoRunStatus::Running,
            phase: AutoPhase::Verifying,
            started_at: Utc::now().to_rfc3339(),
            finished_at: None,
            stop_reason: None,
            stop_detail: None,
            stop_requested: false,
            limits: AutoStopConditions {
                max_items: AUTO_MAX_ITEMS,
                max_minutes: AUTO_MAX_MINUTES,
            },
            planned_count: 1,
            remaining_count: 1,
            current_item: Some(AutoCurrentStep {
                item_key: approved[0].item_key.clone(),
                rule_id: "LOP-001".into(),
                path: approved[0].path.clone(),
                title: approved[0].title.clone(),
                phase: AutoPhase::Verifying,
                verification: approved[0].verification.clone(),
                snapshot_id: Some("20261219-000000-abcdef".into()),
            }),
            items: Vec::new(),
            unverified_acknowledged: false,
        };
        mgr_before_crash
            .write_raw_ledger_for_test(&repo, &[crashed_run])
            .unwrap();

        // 再起動後の StudioState
        let restarted =
            StudioState::new_for_test_with_auto_dir(repo.clone(), auto_dir.path().to_path_buf());
        let status = restarted.auto.status_for_repo(&repo).await.unwrap();
        let unverified = status
            .unverified_record
            .expect("unverified record must be surfaced after abnormal termination");
        assert_eq!(unverified.status, AutoRunStatus::Interrupted);
        assert_eq!(unverified.stop_reason, Some(AutoStopReason::AbnormalTermination));
        assert_eq!(unverified.items.len(), 1);
        assert_eq!(unverified.items[0].status, AutoItemStatus::Unverified);
        assert_eq!(
            unverified.items[0].snapshot_id.as_deref(),
            Some("20261219-000000-abcdef")
        );

        // 起動後に新たな変更を自動で始めないこと
        assert_eq!(
            fs::read_to_string(repo.join(".harness/workflows/a-loop.md")).unwrap(),
            orig_a
        );
        assert_eq!(
            fs::read_to_string(repo.join(".harness/workflows/b-loop.md")).unwrap(),
            orig_b
        );

        // 未確認のまま新たな Auto を開始しようとしても 409 で拒否される
        let blocked = start_auto_run(
            restarted.clone(),
            AutoStartRequest {
                repo_root: repo.to_string_lossy().into(),
                approved_candidates: approved.clone(),
                busy_paths: vec![],
            },
            Locale::Ja,
        )
        .await
        .unwrap_err();
        assert_eq!(blocked.0, StatusCode::CONFLICT);

        // 確認済みにすれば開始可能になる
        let acked = restarted
            .auto
            .acknowledge_unverified(&repo, "crashed-run-1")
            .await
            .unwrap();
        assert!(acked.unverified_record.is_none());
    }

    #[tokio::test]
    async fn duplicate_start_conflict_limit_and_repo_switch_prevent_unintended_writes() {
        let (_dir_a, repo_a, orig_a, orig_b) = setup_two_workflow_repo();
        let (_dir_b, repo_b, orig_b_repo, _) = setup_two_workflow_repo();
        let state = StudioState::new_for_test(repo_a.clone());
        let approved_a = approved_from_preview(&repo_a);

        // 1. 実行中の重複開始を 409 で拒否し、最大件数 1 件で停止することを確認
        state.auto.set_test_limits(1, Duration::from_secs(300)).await;
        let duplicate_blocked = Arc::new(AtomicUsize::new(0));
        let dup_clone = duplicate_blocked.clone();
        let st_hook = state.clone();
        let approved_dup = approved_a.clone();
        let repo_a_str = repo_a.to_string_lossy().to_string();

        state
            .auto
            .set_test_hooks(AutoTestHooks {
                after_apply_before_verify: Some(Arc::new(move |idx, _cand, _repo| {
                    let st = st_hook.clone();
                    let repo_a_str = repo_a_str.clone();
                    let approved_dup = approved_dup.clone();
                    let dup_clone = dup_clone.clone();
                    Box::pin(async move {
                        if idx == 0 {
                            let req = AutoStartRequest {
                                repo_root: repo_a_str,
                                approved_candidates: approved_dup,
                                busy_paths: vec![],
                            };
                            let err = start_auto_run(st, req, Locale::Ja).await.unwrap_err();
                            if err.0 == StatusCode::CONFLICT {
                                dup_clone.fetch_add(1, Ordering::SeqCst);
                            }
                        }
                    })
                })),
                ..Default::default()
            })
            .await;

        start_auto_run(
            state.clone(),
            AutoStartRequest {
                repo_root: repo_a.to_string_lossy().into(),
                approved_candidates: approved_a.clone(),
                busy_paths: vec![],
            },
            Locale::Ja,
        )
        .await
        .unwrap();
        state.auto.wait_until_idle().await;

        assert_eq!(duplicate_blocked.load(Ordering::SeqCst), 1);
        let run = state
            .auto
            .status_for_repo(&repo_a)
            .await
            .unwrap()
            .latest_run
            .unwrap();
        assert_eq!(run.status, AutoRunStatus::Stopped);
        assert_eq!(run.stop_reason, Some(AutoStopReason::MaxItemsReached));
        assert_eq!(run.items[0].status, AutoItemStatus::Resolved);
        assert_eq!(run.items[1].status, AutoItemStatus::Pending);
        assert_eq!(
            fs::read_to_string(repo_a.join(".harness/workflows/b-loop.md")).unwrap(),
            orig_b
        );

        // 2. busy_paths にあるファイルは NeedsHuman に除外され書き込まれない
        state.auto.set_test_limits(5, Duration::from_secs(300)).await;
        state.auto.set_test_hooks(AutoTestHooks::default()).await;
        let remaining_approved = approved_from_preview(&repo_a);
        assert_eq!(remaining_approved.len(), 1);
        start_auto_run(
            state.clone(),
            AutoStartRequest {
                repo_root: repo_a.to_string_lossy().into(),
                approved_candidates: remaining_approved,
                busy_paths: vec![".harness/workflows/b-loop.md".into()],
            },
            Locale::Ja,
        )
        .await
        .unwrap();
        state.auto.wait_until_idle().await;
        let run_busy = state
            .auto
            .status_for_repo(&repo_a)
            .await
            .unwrap()
            .latest_run
            .unwrap();
        assert_eq!(run_busy.items[0].status, AutoItemStatus::NeedsHuman);
        assert_eq!(
            fs::read_to_string(repo_a.join(".harness/workflows/b-loop.md")).unwrap(),
            orig_b
        );

        // 3. リポジトリ切替後に旧リポジトリ向けの開始要求は 409、また切替先リポジトリへの意図外書き込みは 0 件
        state.set_repo(repo_b.clone()).await.unwrap();
        let wrong_repo = start_auto_run(
            state.clone(),
            AutoStartRequest {
                repo_root: repo_a.to_string_lossy().into(),
                approved_candidates: approved_a,
                busy_paths: vec![],
            },
            Locale::Ja,
        )
        .await
        .unwrap_err();
        assert_eq!(wrong_repo.0, StatusCode::CONFLICT);
        assert_eq!(
            fs::read_to_string(repo_b.join(".harness/workflows/a-loop.md")).unwrap(),
            orig_b_repo
        );
        // orig_a を使って警告回避
        assert!(!orig_a.is_empty());
    }

    #[tokio::test]
    async fn pocket_ledger_feature_loop_copy_auto_restores_max_iterations_to_5() {
        let sample = crate::server::find_sample_repo().unwrap();
        let src_wf = sample.join(".harness/workflows/feature-loop.md");
        let original = fs::read_to_string(&src_wf).unwrap();
        let without_limit: String = original
            .lines()
            .filter(|l| !l.trim_start().starts_with("max_iterations:"))
            .collect::<Vec<_>>()
            .join("\n")
            + "\n";
        assert_ne!(original, without_limit);

        let tmp = tempdir().unwrap();
        let wf_dir = tmp.path().join(".harness/workflows");
        fs::create_dir_all(&wf_dir).unwrap();
        fs::write(wf_dir.join("feature-loop.md"), &without_limit).unwrap();
        let repo = tmp.path().canonicalize().unwrap();

        let state = StudioState::new_for_test(repo.clone());
        let approved = approved_from_preview(&repo);
        assert_eq!(approved.len(), 1);
        assert_eq!(approved[0].path, ".harness/workflows/feature-loop.md");

        start_auto_run(
            state.clone(),
            AutoStartRequest {
                repo_root: repo.to_string_lossy().into(),
                approved_candidates: approved,
                busy_paths: vec![],
            },
            Locale::Ja,
        )
        .await
        .unwrap();
        state.auto.wait_until_idle().await;

        let run = state.auto.status_for_repo(&repo).await.unwrap().latest_run.unwrap();
        assert_eq!(run.status, AutoRunStatus::Completed);
        assert_eq!(run.items.len(), 1);
        assert_eq!(run.items[0].status, AutoItemStatus::Resolved);
        let restored = fs::read_to_string(repo.join(".harness/workflows/feature-loop.md")).unwrap();
        assert!(restored.contains("max_iterations: 5"));
        assert!(hc_doctor::quickfix::verify_lop001_single_frame_limit(
            &repo,
            ".harness/workflows/feature-loop.md",
            5
        )
        .unwrap());
    }

    #[tokio::test]
    async fn mid_run_repo_switch_finishes_written_item_and_stops_without_touching_new_repo() {
        let (_dir_a, repo_a, _orig_a, orig_b) = setup_two_workflow_repo();
        let (_dir_b, repo_b, orig_b_repo_a, orig_b_repo_b) = setup_two_workflow_repo();
        let state = StudioState::new_for_test(repo_a.clone());
        let approved_a = approved_from_preview(&repo_a);
        let st_hook = state.clone();
        let repo_b_clone = repo_b.clone();

        state
            .auto
            .set_test_hooks(AutoTestHooks {
                after_apply_before_verify: Some(Arc::new(move |idx, _cand, _repo| {
                    let st = st_hook.clone();
                    let next_repo = repo_b_clone.clone();
                    Box::pin(async move {
                        if idx == 0 {
                            st.set_repo(next_repo).await.unwrap();
                        }
                    })
                })),
                ..Default::default()
            })
            .await;

        start_auto_run(
            state.clone(),
            AutoStartRequest {
                repo_root: repo_a.to_string_lossy().into(),
                approved_candidates: approved_a,
                busy_paths: vec![],
            },
            Locale::Ja,
        )
        .await
        .unwrap();
        state.auto.wait_until_idle().await;

        let run_a = state
            .auto
            .status_for_repo(&repo_a)
            .await
            .unwrap()
            .latest_run
            .unwrap();
        assert_eq!(run_a.status, AutoRunStatus::Stopped);
        assert_eq!(run_a.stop_reason, Some(AutoStopReason::RepoSwitched));
        assert_eq!(run_a.items[0].status, AutoItemStatus::Resolved);
        assert_eq!(run_a.items[1].status, AutoItemStatus::Pending);
        assert_eq!(
            fs::read_to_string(repo_a.join(".harness/workflows/b-loop.md")).unwrap(),
            orig_b
        );
        // 切替先リポジトリへの意図しない変更は 0 件
        assert_eq!(
            fs::read_to_string(repo_b.join(".harness/workflows/a-loop.md")).unwrap(),
            orig_b_repo_a
        );
        assert_eq!(
            fs::read_to_string(repo_b.join(".harness/workflows/b-loop.md")).unwrap(),
            orig_b_repo_b
        );
    }
}
