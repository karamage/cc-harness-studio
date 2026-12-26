//! PR レビューコメント・PR チェックリストからの反復指摘抽出、
//! 機械的チェックへの置換可能性判定、改善バックログのマージ＆再発追跡エンジン。

use super::ai_scan::AI_PATTERN_PREFIX;
use super::localize;
use super::past_bugs;
use super::model::{
    CategoryStat, ImprovementActionItem, ImprovementStatus, Mechanizability, MechanismKind,
    PatternCategory, PatternTextEn, PrSummary, RawPullRequest, RecurringPattern, RepoCheckInventory,
    ReviewSignal, ScanSnapshot, SignalSource, WorkspaceSummary,
};
use chrono::{DateTime, Utc};
use hc_core::i18n::{Locale, tr, with_locale};
use regex::Regex;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

/// チェックリスト由来のシグナル本文に付ける見出し。英語表示では `localize` が置き換える。
pub(super) const CHECKLIST_LABEL: &str = "[PRチェックリスト]";

/// 解析結果の一式。
pub struct AnalysisOutput {
    pub prs: Vec<PrSummary>,
    /// 分類前の全指摘（AI モードの入力に使う）。
    pub signals: Vec<ReviewSignal>,
    pub patterns: Vec<RecurringPattern>,
}

/// 生の PR 群とリポジトリのチェック資産インベントリから、
/// 反復している指摘・確認事項と機械的チェック置換案を抽出する。
pub fn analyze_pull_requests(
    raw_prs: &[RawPullRequest],
    inventory: &RepoCheckInventory,
    include_bots: bool,
) -> AnalysisOutput {
    let mut signals = Vec::new();
    let mut checklist_occurrences: BTreeMap<String, Vec<(u64, String, String, String, String)>> =
        BTreeMap::new();
    let mut pr_signal_counts: BTreeMap<u64, usize> = BTreeMap::new();

    let checklist_re = Regex::new(r"(?m)^\s*[-*]\s*\[[ xX]\]\s+(.+)$").unwrap();

    for pr in raw_prs {
        // 1. レビューインラインコメント（最優先の一次情報）
        for (idx, c) in pr.review_comments.iter().enumerate() {
            if c.is_bot && !include_bots {
                continue;
            }
            if is_noise_comment(&c.body) {
                continue;
            }
            let (category, keywords) = classify_text(&c.body, c.path.as_deref());
            let sig = ReviewSignal {
                id: format!("pr{}-rc-{}", pr.number, idx),
                pr_number: pr.number,
                pr_title: pr.title.clone(),
                pr_url: pr.url.clone(),
                source: SignalSource::ReviewThread,
                author: c.author.clone(),
                is_bot: c.is_bot,
                created_at: c.created_at.clone(),
                file_path: c.path.clone(),
                line: c.line,
                body: c.body.trim().to_string(),
                excerpt: make_excerpt(&c.body, 160),
                resolved: c.resolved,
                category,
                keywords,
            };
            *pr_signal_counts.entry(pr.number).or_insert(0) += 1;
            signals.push(sig);
        }

        // 2. レビューサマリ本文（CHANGES_REQUESTED / COMMENTED / APPROVED でも指摘があれば収集）
        for (idx, r) in pr.reviews.iter().enumerate() {
            if r.is_bot && !include_bots {
                continue;
            }
            if r.author.eq_ignore_ascii_case(&pr.author) {
                continue;
            }
            if is_noise_comment(&r.body) {
                continue;
            }
            let (category, keywords) = classify_text(&r.body, None);
            let sig = ReviewSignal {
                id: format!("pr{}-rv-{}", pr.number, idx),
                pr_number: pr.number,
                pr_title: pr.title.clone(),
                pr_url: pr.url.clone(),
                source: SignalSource::ReviewBody,
                author: r.author.clone(),
                is_bot: r.is_bot,
                created_at: r.submitted_at.clone(),
                file_path: None,
                line: None,
                body: r.body.trim().to_string(),
                excerpt: make_excerpt(&r.body, 160),
                resolved: None,
                category,
                keywords,
            };
            *pr_signal_counts.entry(pr.number).or_insert(0) += 1;
            signals.push(sig);
        }

        // 3. PR 会話コメント（レビュアーからの指摘・確認要求）
        for (idx, c) in pr.issue_comments.iter().enumerate() {
            if c.is_bot && !include_bots {
                continue;
            }
            if c.author.eq_ignore_ascii_case(&pr.author) {
                continue;
            }
            if is_noise_comment(&c.body) || !looks_like_review_feedback(&c.body) {
                continue;
            }
            let (category, keywords) = classify_text(&c.body, None);
            let sig = ReviewSignal {
                id: format!("pr{}-ic-{}", pr.number, idx),
                pr_number: pr.number,
                pr_title: pr.title.clone(),
                pr_url: pr.url.clone(),
                source: SignalSource::IssueComment,
                author: c.author.clone(),
                is_bot: c.is_bot,
                created_at: c.created_at.clone(),
                file_path: None,
                line: None,
                body: c.body.trim().to_string(),
                excerpt: make_excerpt(&c.body, 160),
                resolved: None,
                category,
                keywords,
            };
            *pr_signal_counts.entry(pr.number).or_insert(0) += 1;
            signals.push(sig);
        }

        // 4. PR 本文のチェックリスト（複数 PR で繰り返される手作業確認を抽出）
        for cap in checklist_re.captures_iter(&pr.body) {
            let item = cap.get(1).map(|m| m.as_str().trim()).unwrap_or("");
            if item.chars().count() < 8 || is_trivial_checklist_item(item) {
                continue;
            }
            let norm = normalize_checklist_key(item);
            if norm.is_empty() {
                continue;
            }
            checklist_occurrences.entry(norm).or_default().push((
                pr.number,
                pr.title.clone(),
                pr.url.clone(),
                pr.author.clone(),
                format!("{}|{}", pr.created_at, item),
            ));
        }

        // 5. PR 自体が過去の障害・バグの修正であれば、直した原因を 1 件として加える
        if let Some(sig) = past_bugs::extract_signal(pr) {
            *pr_signal_counts.entry(pr.number).or_insert(0) += 1;
            signals.push(sig);
        }
    }

    // 2件以上の PR に繰り返し現れる手作業チェックリスト項目をシグナル化
    for (norm, entries) in checklist_occurrences {
        let item_key = short_hash(&norm);
        let distinct_prs: BTreeSet<u64> = entries.iter().map(|e| e.0).collect();
        if distinct_prs.len() < 2 {
            continue;
        }
        for (idx, (pr_number, pr_title, pr_url, author, payload)) in entries.into_iter().enumerate()
        {
            let (created_at, text) = payload.split_once('|').unwrap_or(("", &payload));
            let (category, mut keywords) = classify_text(text, None);
            if !keywords.iter().any(|k| k == "manual-checklist") {
                keywords.push("manual-checklist".to_string());
            }
            let sig = ReviewSignal {
                // 同じ PR の別項目と ID が衝突しないよう、項目のハッシュを含める
                id: format!("pr{pr_number}-chk-{item_key}-{idx}"),
                pr_number,
                pr_title,
                pr_url,
                source: SignalSource::PrChecklist,
                author,
                is_bot: false,
                created_at: created_at.to_string(),
                file_path: None,
                line: None,
                body: format!("{CHECKLIST_LABEL} {text}"),
                excerpt: make_excerpt(text, 160),
                resolved: Some(true),
                category,
                keywords,
            };
            *pr_signal_counts.entry(pr_number).or_insert(0) += 1;
            signals.push(sig);
        }
    }

    // クラスタリングして反復パターンを生成
    // 保存する文言は常に日本語にし、英語の文言を別に持たせる
    let mut patterns = with_locale(Locale::Ja, || {
        let mut patterns = cluster_into_patterns(&signals, inventory);
        patterns.extend(past_bugs::build_patterns(&signals, inventory));
        patterns
    });
    for p in &mut patterns {
        p.text_en = pattern_text_en(p, inventory);
    }
    sort_patterns(&mut patterns);

    // PR サマリ生成
    let prs = raw_prs
        .iter()
        .map(|pr| {
            let review_count = pr
                .reviews
                .iter()
                .filter(|r| include_bots || !r.is_bot)
                .count();
            let comment_count = pr
                .review_comments
                .iter()
                .filter(|c| include_bots || !c.is_bot)
                .count()
                + pr
                    .issue_comments
                    .iter()
                    .filter(|c| include_bots || !c.is_bot)
                    .count();
            let changes_requested_count = pr
                .reviews
                .iter()
                .filter(|r| (include_bots || !r.is_bot) && r.state == "CHANGES_REQUESTED")
                .count();

            PrSummary {
                number: pr.number,
                title: pr.title.clone(),
                url: pr.url.clone(),
                state: pr.state.clone(),
                author: pr.author.clone(),
                created_at: pr.created_at.clone(),
                updated_at: pr.updated_at.clone(),
                merged_at: pr.merged_at.clone(),
                additions: pr.additions,
                deletions: pr.deletions,
                changed_files: pr.changed_files,
                files: pr.files.clone(),
                review_count,
                comment_count,
                changes_requested_count,
                ci_status: if pr.ci_status.is_empty() {
                    "none".into()
                } else {
                    pr.ci_status.clone()
                },
                ci_checks: pr.ci_checks.clone(),
                signal_count: *pr_signal_counts.get(&pr.number).unwrap_or(&0),
            }
        })
        .collect();

    AnalysisOutput {
        prs,
        signals,
        patterns,
    }
}

/// 挨拶・LGTM・返答のみなどのノイズコメントを除外する。
fn is_noise_comment(raw: &str) -> bool {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return true;
    }
    let clean = strip_markdown_noise(trimmed);
    if clean.chars().count() < 8 {
        return true;
    }
    let lower = clean.to_ascii_lowercase();
    let exact_noise = [
        "lgtm",
        "lgtm!",
        "looks good",
        "looks good to me",
        "approved",
        "thanks",
        "thank you",
        "done",
        "fixed",
        "updated",
        "nice",
        "good catch",
        "ありがとうございます",
        "ありがとう",
        "修正しました",
        "対応しました",
        "承知しました",
        "了解しました",
        "確認しました",
        "問題ありません",
        "よさそうです",
        "良さそうです",
    ];
    if exact_noise
        .iter()
        .any(|n| lower == *n || (lower.chars().count() < 28 && lower.starts_with(n)))
    {
        return true;
    }
    false
}

/// PR 会話コメントのうち、単なる雑談ではなくレビュー指摘・確認要求に見えるかを判定する。
fn looks_like_review_feedback(raw: &str) -> bool {
    let lower = raw.to_ascii_lowercase();
    let cues = [
        "please",
        "should",
        "must",
        "missing",
        "need",
        "fix",
        "test",
        "lint",
        "check",
        "avoid",
        "risk",
        "bug",
        "security",
        "error",
        "してください",
        "お願い",
        "必要",
        "抜け",
        "漏れ",
        "不足",
        "確認",
        "テスト",
        "禁止",
        "修正",
        "エラー",
        "セキュリティ",
        "危険",
        "仕様",
        "互換",
    ];
    cues.iter().any(|c| lower.contains(c))
}

fn is_trivial_checklist_item(item: &str) -> bool {
    let lower = item.to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "ready for review" | "self review done" | "セルフレビュー済み" | "セルフレビューした"
    )
}

fn normalize_checklist_key(item: &str) -> String {
    item.chars()
        .filter(|c| !c.is_whitespace() && !matches!(c, '`' | '*' | '_' | '.' | '。' | '、' | ','))
        .flat_map(|c| c.to_lowercase())
        .collect()
}

fn strip_markdown_noise(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut in_code_fence = false;
    for line in raw.lines() {
        let t = line.trim();
        if t.starts_with("```") {
            in_code_fence = !in_code_fence;
            continue;
        }
        if in_code_fence || t.starts_with('>') {
            continue;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(t);
    }
    out.trim().to_string()
}

pub(super) fn make_excerpt(raw: &str, max_chars: usize) -> String {
    let clean = strip_markdown_noise(raw);
    let collapsed: String = clean.split_whitespace().collect::<Vec<_>>().join(" ");
    let count = collapsed.chars().count();
    if count <= max_chars {
        collapsed
    } else {
        let truncated: String = collapsed.chars().take(max_chars.saturating_sub(1)).collect();
        format!("{truncated}…")
    }
}

struct CategoryRule {
    category: PatternCategory,
    terms: &'static [(&'static str, u32)],
}

const CATEGORY_RULES: &[CategoryRule] = &[
    CategoryRule {
        category: PatternCategory::Security,
        terms: &[
            ("security", 4),
            ("セキュリティ", 4),
            ("sql injection", 5),
            ("xss", 5),
            ("csrf", 4),
            ("secret", 3),
            ("秘密情報", 4),
            ("シークレット", 4),
            ("credential", 4),
            ("token", 2),
            ("auth", 3),
            ("認可", 4),
            ("認証", 3),
            ("権限チェック", 5),
            ("権限", 3),
            ("他テナント", 5),
            ("署名検証", 5),
            ("バリデーション", 3),
            ("サニタイズ", 4),
            ("sanitize", 4),
            ("escape", 2),
            ("vulnerability", 4),
        ],
    },
    CategoryRule {
        category: PatternCategory::SchemaMigration,
        terms: &[
            ("migration", 4),
            ("マイグレーション", 5),
            ("ロールバック", 4),
            ("rollback", 3),
            ("not null", 4),
            ("breaking change", 5),
            ("後方互換", 5),
            ("互換性", 4),
            ("schema", 3),
            ("スキーマ変更", 4),
            (".env.example", 4),
            ("環境変数", 3),
            ("ddl", 4),
            ("alter table", 4),
            ("カラム追加", 3),
        ],
    },
    CategoryRule {
        category: PatternCategory::ErrorHandling,
        terms: &[
            ("握りつぶし", 5),
            ("握りつぶして", 5),
            ("エラーハンドリング", 5),
            ("error handling", 5),
            ("catch", 3),
            ("例外処理", 4),
            ("例外を", 3),
            ("エラーログ", 4),
            ("構造化ログ", 4),
            ("unwrap()", 4),
            ("expect(", 3),
            ("fallback", 2),
            ("リトライ", 3),
            ("retry", 2),
            ("5xx", 3),
            ("panic", 3),
        ],
    },
    CategoryRule {
        category: PatternCategory::TypeSafety,
        terms: &[
            ("`any`", 5),
            ("as any", 5),
            ("any型", 5),
            ("any 型", 5),
            ("any 禁止", 5),
            ("anyが", 4),
            ("型安全", 5),
            ("型定義", 4),
            ("明示的な型", 4),
            ("type safety", 5),
            ("no-explicit-any", 5),
            ("nullable", 3),
            ("undefined", 2),
            ("nullチェック", 4),
            ("null check", 4),
            ("zod", 3),
            ("キャスト", 3),
            ("cast", 2),
            ("interface", 2),
            ("strict", 2),
        ],
    },
    CategoryRule {
        category: PatternCategory::TestCoverage,
        terms: &[
            ("回帰テスト", 5),
            ("ユニットテスト", 5),
            ("テスト追加", 5),
            ("テストを追加", 5),
            ("テストが抜け", 5),
            ("テストが不足", 5),
            ("境界値テスト", 5),
            ("べき等性テスト", 5),
            ("エッジケース", 3),
            ("テストで担保", 5),
            ("regression test", 5),
            ("unit test", 5),
            ("add test", 4),
            ("missing test", 5),
            ("test case", 4),
            ("coverage", 3),
            ("e2e", 3),
            ("テストケース", 4),
        ],
    },
    CategoryRule {
        category: PatternCategory::Performance,
        terms: &[
            ("n+1", 5),
            ("パフォーマンス", 4),
            ("performance", 4),
            ("メモリリーク", 5),
            ("memory leak", 5),
            ("インデックス", 3),
            ("index", 2),
            ("クエリ", 3),
            ("query", 2),
            ("再レンダリング", 4),
            ("計算量", 4),
            ("timeout", 3),
            ("タイムアウト", 3),
            ("一括取得", 4),
            ("batch", 2),
        ],
    },
    CategoryRule {
        category: PatternCategory::ArchitectureBoundary,
        terms: &[
            ("依存境界", 5),
            ("レイヤー違反", 5),
            ("循環依存", 5),
            ("アーキテクチャ", 4),
            ("直接 import", 4),
            ("責務分離", 4),
            ("責務", 3),
            ("層から", 3),
            ("layer violation", 5),
            ("circular dependency", 5),
            ("architecture", 3),
            ("separation of concerns", 4),
            ("boundary", 3),
            ("coupling", 3),
        ],
    },
    CategoryRule {
        category: PatternCategory::FormattingStyle,
        terms: &[
            ("未使用", 5),
            ("unused", 5),
            ("フォーマット", 5),
            ("format", 3),
            ("lint", 4),
            ("prettier", 4),
            ("eslint", 4),
            ("clippy", 4),
            ("rustfmt", 4),
            ("インデント", 4),
            ("キャメルケース", 4),
            ("スネークケース", 4),
            ("命名", 3),
            ("naming", 3),
            ("typo", 4),
            ("タイポ", 4),
            ("規約", 2),
        ],
    },
    CategoryRule {
        category: PatternCategory::DocsPrHygiene,
        terms: &[
            ("pr説明", 5),
            ("pr 説明", 5),
            ("スクリーンショット", 5),
            ("screenshot", 4),
            ("変更理由", 4),
            ("動作確認手順", 4),
            ("影響範囲", 3),
            ("readme", 4),
            ("changelog", 4),
            ("jsdoc", 3),
            ("ドキュメント", 3),
            ("description", 3),
            ("チケット", 3),
            ("issue番号", 4),
        ],
    },
    CategoryRule {
        category: PatternCategory::BusinessLogic,
        terms: &[
            ("電卓", 5),
            ("手計算", 5),
            ("手動で", 4),
            ("目視確認", 4),
            ("検算", 5),
            ("業務仕様", 5),
            ("仕様確認", 4),
            ("未合意", 5),
            ("経理", 4),
            ("月またぎ", 4),
            ("按分", 4),
            ("業務ロジック", 4),
            ("仕様の境界", 4),
            ("manual", 3),
            ("spec", 2),
        ],
    },
];

/// コメントテキストと対象ファイルパスからカテゴリとヒットしたキーワードを分類する。
pub fn classify_text(text: &str, file_path: Option<&str>) -> (PatternCategory, Vec<String>) {
    let lower = text.to_ascii_lowercase();
    let mut best_cat = PatternCategory::BusinessLogic;
    let mut best_score = 0u32;
    let mut best_hits: Vec<String> = Vec::new();

    for rule in CATEGORY_RULES {
        let mut score = 0u32;
        let mut hits = Vec::new();
        for (term, weight) in rule.terms {
            if lower.contains(term) {
                score += *weight;
                hits.push((*term).to_string());
            }
        }
        // ファイルパスの文脈ブースト
        if let Some(path) = file_path {
            let p_lower = path.to_ascii_lowercase();
            if rule.category == PatternCategory::SchemaMigration
                && (p_lower.contains("migration") || p_lower.ends_with(".sql"))
            {
                score += 2;
            }
            if rule.category == PatternCategory::Security
                && (p_lower.contains("auth") || p_lower.contains("webhook"))
            {
                score += 1;
            }
        }
        if score > best_score {
            best_score = score;
            best_cat = rule.category;
            best_hits = hits;
        }
    }

    (best_cat, best_hits)
}

/// シグナル群を「同じ指摘・確認事項」単位でクラスタリングし、機械的チェック案を生成する。
fn cluster_into_patterns(
    signals: &[ReviewSignal],
    inventory: &RepoCheckInventory,
) -> Vec<RecurringPattern> {
    if signals.is_empty() {
        return Vec::new();
    }

    // グループキー: (Source種別が PrChecklist かどうか, カテゴリ, サブトピックキー)
    let mut buckets: BTreeMap<String, Vec<ReviewSignal>> = BTreeMap::new();

    // 障害・バグの修正 PR は原因ごとに別途まとめる（`past_bugs::build_patterns`）
    for sig in signals.iter().filter(|s| !s.source.is_past_bug()) {
        let key = if sig.source == SignalSource::PrChecklist {
            let norm = normalize_checklist_key(
                sig.body
                    .strip_prefix(CHECKLIST_LABEL)
                    .unwrap_or(&sig.body),
            );
            let short = short_hash(&norm);
            format!("checklist:{}:{}", sig.category.as_slug(), short)
        } else {
            let sub = detect_subtopic(sig);
            format!("review:{}:{}", sig.category.as_slug(), sub)
        };
        buckets.entry(key).or_default().push(sig.clone());
    }

    // 2件以上のシグナルまたは 2 PR 以上に跨るものを反復パターンとして優先採用。
    // もしデータ全体が小さく反復が 0 件の場合のみ、単発の重要指摘も候補として残す。
    let has_any_recurring = buckets.values().any(|group| {
        let prs: BTreeSet<u64> = group.iter().map(|s| s.pr_number).collect();
        prs.len() >= 2 || group.len() >= 2
    });

    let mut patterns = Vec::new();
    for (bucket_key, mut group) in buckets {
        let pr_set: BTreeSet<u64> = group.iter().map(|s| s.pr_number).collect();
        let is_recurring = pr_set.len() >= 2 || group.len() >= 2;
        if has_any_recurring && !is_recurring {
            continue;
        }

        // 新しい順に並べる
        group.sort_by(|a, b| b.created_at.cmp(&a.created_at));

        let category = group[0].category;
        let is_checklist = group[0].source == SignalSource::PrChecklist;
        let subtopic = bucket_key.split(':').nth(2).unwrap_or("general");
        let reviewers: Vec<String> = group
            .iter()
            .map(|s| s.author.clone())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        let affected_paths: Vec<String> = group
            .iter()
            .filter_map(|s| s.file_path.clone())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        let pr_numbers: Vec<u64> = pr_set.into_iter().rev().collect();
        let pr_count = pr_numbers.len();
        let occurrence_count = group.len();

        let guidance = build_pattern_guidance(
            category,
            subtopic,
            is_checklist,
            &group,
            &affected_paths,
            inventory,
        );

        let priority_score = compute_priority_score(
            pr_count,
            occurrence_count,
            reviewers.len(),
            guidance.mechanizability,
            category,
        );
        let priority = priority_label(priority_score).to_string();

        let stable_id = format!("pat-{}", short_hash(&bucket_key));

        patterns.push(RecurringPattern {
            id: stable_id,
            title: guidance.title,
            summary: guidance.summary,
            category,
            mechanizability: guidance.mechanizability,
            recommended_mechanism: guidance.mechanism,
            rationale: guidance.rationale,
            existing_gap: guidance.existing_gap,
            occurrence_count,
            pr_count,
            pr_numbers,
            reviewers,
            affected_paths,
            priority_score,
            priority,
            suggested_check_title: guidance.suggested_check_title,
            suggested_check_snippet: guidance.suggested_check_snippet,
            can_apply_to_harness: guidance.can_apply_to_harness,
            signals: group,
            text_en: None,
        });
    }

    patterns
}

/// ルールベースのパターンの英語の文言を、根拠のシグナルから作る。
pub(super) fn pattern_text_en(
    pattern: &RecurringPattern,
    inventory: &RepoCheckInventory,
) -> Option<PatternTextEn> {
    let first = pattern.signals.first()?;
    with_locale(Locale::En, || {
        if first.source.is_past_bug() {
            let p = past_bugs::build_pattern_for(&pattern.signals, inventory)?;
            return Some(PatternTextEn {
                title: p.title,
                summary: p.summary,
                rationale: p.rationale,
                existing_gap: p.existing_gap,
                suggested_check_title: p.suggested_check_title,
                suggested_check_snippet: p.suggested_check_snippet,
            });
        }
        let is_checklist = first.source == SignalSource::PrChecklist;
        let g = build_pattern_guidance(
            pattern.category,
            detect_subtopic(first),
            is_checklist,
            &pattern.signals,
            &pattern.affected_paths,
            inventory,
        );
        Some(PatternTextEn {
            title: g.title,
            summary: g.summary,
            rationale: g.rationale,
            existing_gap: g.existing_gap,
            suggested_check_title: g.suggested_check_title,
            suggested_check_snippet: g.suggested_check_snippet,
        })
    })
}

fn sort_patterns(patterns: &mut [RecurringPattern]) {
    patterns.sort_by(|a, b| {
        b.priority_score
            .cmp(&a.priority_score)
            .then_with(|| b.pr_count.cmp(&a.pr_count))
            .then_with(|| b.occurrence_count.cmp(&a.occurrence_count))
            .then_with(|| a.id.cmp(&b.id))
    });
}

/// カテゴリ内の具体的なサブトピック（同じ指摘を精緻にまとめるキー）を判定する。
fn detect_subtopic(sig: &ReviewSignal) -> &'static str {
    let lower = sig.body.to_ascii_lowercase();
    match sig.category {
        PatternCategory::TypeSafety => {
            if lower.contains("any") {
                "no-explicit-any"
            } else if lower.contains("null") || lower.contains("undefined") {
                "null-guard"
            } else {
                "type-definition"
            }
        }
        PatternCategory::ErrorHandling => {
            if lower.contains("握りつぶ") || lower.contains("catch") {
                "swallowed-error"
            } else if lower.contains("unwrap") || lower.contains("expect") || lower.contains("panic") {
                "no-unwrap"
            } else {
                "error-logging"
            }
        }
        PatternCategory::FormattingStyle => {
            if lower.contains("未使用") || lower.contains("unused") {
                "unused-code"
            } else if lower.contains("命名") || lower.contains("naming") || lower.contains("ケース") {
                "naming-convention"
            } else {
                "lint-format"
            }
        }
        PatternCategory::TestCoverage => "missing-tests",
        PatternCategory::Security => "security-validation",
        PatternCategory::SchemaMigration => {
            if lower.contains("ロールバック") || lower.contains("rollback") || lower.contains("後方互換") || lower.contains("not null") {
                "safe-migration"
            } else {
                "schema-env-sync"
            }
        }
        PatternCategory::DocsPrHygiene => {
            if lower.contains("スクリーンショット") || lower.contains("screenshot") || lower.contains("pr説明") || lower.contains("pr 説明") {
                "pr-description"
            } else {
                "docs-sync"
            }
        }
        PatternCategory::ArchitectureBoundary => "layer-boundary",
        PatternCategory::Performance => {
            if lower.contains("n+1") || lower.contains("クエリ") || lower.contains("query") {
                "n-plus-one"
            } else {
                "perf-resource"
            }
        }
        PatternCategory::BusinessLogic => {
            if lower.contains("未合意") || lower.contains("経理") || lower.contains("業務仕様") {
                "unagreed-spec"
            } else {
                "manual-verification"
            }
        }
    }
}

struct PatternGuidance {
    title: String,
    summary: String,
    mechanizability: Mechanizability,
    mechanism: MechanismKind,
    rationale: String,
    existing_gap: String,
    suggested_check_title: String,
    suggested_check_snippet: String,
    can_apply_to_harness: bool,
}

fn build_pattern_guidance(
    category: PatternCategory,
    subtopic: &str,
    is_checklist: bool,
    signals: &[ReviewSignal],
    affected_paths: &[String],
    inventory: &RepoCheckInventory,
) -> PatternGuidance {
    let is_ts = inventory
        .languages
        .iter()
        .any(|l| l.contains("TypeScript"));
    let is_rust = inventory.languages.iter().any(|l| l == "Rust");
    let is_py = inventory.languages.iter().any(|l| l == "Python");

    let pr_count = signals
        .iter()
        .map(|s| s.pr_number)
        .collect::<BTreeSet<_>>()
        .len();
    let sample_text = signals.first().map(|s| s.excerpt.as_str()).unwrap_or("");
    let path_hint = if affected_paths.is_empty() {
        tr(
            "リポジトリ全体",
            "the whole repository",
        ).to_string()
    } else {
        affected_paths.iter().take(3).cloned().collect::<Vec<_>>().join(", ")
    };

    if is_checklist {
        let clean_item = sample_text
            .strip_prefix(CHECKLIST_LABEL)
            .unwrap_or(sample_text)
            .trim();
        let is_env_check = clean_item.to_ascii_lowercase().contains(".env");
        if is_env_check {
            return PatternGuidance {
                title: trf!("PRで繰り返される手動確認: {}", "Repeated manual check in PRs: {}", truncate_str(clean_item, 44)),
                summary: trf!(
                    "直近の {pr_count} 件の PR で同じ目視チェック「{clean_item}」が繰り返されています。",
                    "The same visual check \"{clean_item}\" was repeated in {pr_count} recent PR(s)."
                ),
                mechanizability: Mechanizability::FullAuto,
                mechanism: MechanismKind::ClaudeHook,
                rationale: tr(
                    "`.env.example` や環境変数キーの差分検証はシェルスクリプト＋CI/Claude Hook で 100% 機械化でき、目視確認を廃止できます。",
                    "Comparing `.env.example` with the environment variable keys in code can be fully automated with a shell script plus CI or a Claude Hook, so nobody has to check it by eye.",
                ).into(),
                existing_gap: if inventory.harness_hooks.is_empty() {
                    tr(
                        "ローカル／CI で環境変数キーの同期を機械検証するフック・チェックが未設定です。",
                        "No local or CI hook verifies that environment variable keys stay in sync.",
                    ).into()
                } else {
                    tr(
                        "既存フックはあるものの、環境変数テンプレートの整合性チェックが含まれていません。",
                        "Hooks exist, but none of them checks that the environment variable template is consistent.",
                    ).into()
                },
                suggested_check_title: tr("環境変数・設定テンプレート差分チェック自動化", "Automate the environment variable and config template diff check").into(),
                suggested_check_snippet: tr(
                    "#!/usr/bin/env bash\nset -euo pipefail\n# コード内で参照する process.env.* / env::var が .env.example に記載されているか検証\ngit diff --name-only origin/main...HEAD | grep -E '(\\.env\\.example|config/)' >/dev/null || true\necho 'Check .env.example keys against code references'",
                    "#!/usr/bin/env bash\nset -euo pipefail\n# Verify that every process.env.* / env::var used in code is listed in .env.example\ngit diff --name-only origin/main...HEAD | grep -E '(\\.env\\.example|config/)' >/dev/null || true\necho 'Check .env.example keys against code references'",
                ).into(),
                can_apply_to_harness: true,
            };
        }
        return PatternGuidance {
            title: trf!("PRで繰り返される手作業確認: {}", "Repeated manual work in PRs: {}", truncate_str(clean_item, 42)),
            summary: trf!(
                "直近の {pr_count} 件の PR で毎回「{clean_item}」を手動でチェックしています。",
                "\"{clean_item}\" was checked by hand every time across {pr_count} recent PR(s)."
            ),
            mechanizability: Mechanizability::SemiAuto,
            mechanism: MechanismKind::RegressionTest,
            rationale: tr(
                "毎回同じ入出力を手作業で確認している項目は、最小の入力・期待値を1組決めて回帰テスト＋CIジョブに移すことで手確認を削減できます。例外ケースだけ仕様書で人手に残します。",
                "When the same input and output are checked by hand every time, fixing one minimal input and its expected value in a regression test and CI job reduces the manual work. Keep only the exceptional cases for people, documented in a spec.",
            ).into(),
            existing_gap: if inventory.test_runners.is_empty() {
                tr(
                    "自動テストランナーの検出がなく、手作業チェックが最後の砦になっています。",
                    "No automated test runner was detected, so the manual check is the last line of defense.",
                ).into()
            } else {
                trf!(
                    "テスト基盤（{}）はあるものの、この手確認を代替する特定の回帰テストと実行証拠が不足しています。",
                    "A test setup exists ({}), but there is no specific regression test, or evidence of it running, that replaces this manual check.",
                    inventory.test_runners.join(", ")
                )
            },
            suggested_check_title: tr(
                "反復手作業確認の回帰テスト化＋仕様境界の明文化",
                "Turn the repeated manual check into a regression test and document the spec boundary",
            ).into(),
            suggested_check_snippet: trf!(
                "// 繰り返している手確認: {clean_item}\n// 1) 最小入力と期待値を固定した回帰テストを追加\n// 2) CI でテスト名が個別に見える状態で必須実行\n// 3) 例外仕様は specs/ 配下に決定表として分離",
                "// Repeated manual check: {clean_item}\n// 1) Add a regression test with a fixed minimal input and expected value\n// 2) Require it in CI with the test name individually visible\n// 3) Move exceptional rules into a decision table under specs/"
            ),
            can_apply_to_harness: true,
        };
    }

    match (category, subtopic) {
        (PatternCategory::TypeSafety, "no-explicit-any") => PatternGuidance {
            title: tr("`any` 型・安全でない型キャストの繰り返し指摘", "Repeated feedback on `any` and unsafe type casts").into(),
            summary: trf!(
                "{pr_count} 件の PR（{path_hint}）で `any` / `as any` の使用が繰り返し指摘されています。",
                "Use of `any` / `as any` was repeatedly flagged in {pr_count} PR(s) ({path_hint})."
            ),
            mechanizability: Mechanizability::FullAuto,
            mechanism: MechanismKind::LinterRule,
            rationale: tr(
                "`any` の禁止は Linter（ESLint `@typescript-eslint/no-explicit-any: error` / Biome `noExplicitAny: error`）と Claude Hook で 100% 機械的に検出・遮断できます。レビューでの指摘をゼロにできます。",
                "Banning `any` can be fully automated with a linter (ESLint `@typescript-eslint/no-explicit-any: error` / Biome `noExplicitAny: error`) and a Claude Hook. Reviewers no longer need to point it out.",
            ).into(),
            existing_gap: if inventory.linters.iter().any(|l| l.contains("ESLint") || l.contains("Biome")) {
                trf!(
                    "Linter（{}）は検出されましたが、`no-explicit-any` が error になっていないか PR 前の自動実行が抜けています。",
                    "A linter was detected ({}), but either `no-explicit-any` is not set to error or it does not run automatically before a PR.",
                    inventory.linters.join(", ")
                )
            } else {
                tr(
                    "ESLint / Biome による `no-explicit-any` 強制ルールおよび PR 前チェックが未導入です。",
                    "There is no enforced `no-explicit-any` rule in ESLint / Biome and no pre-PR check.",
                ).into()
            },
            suggested_check_title: tr(
                "ESLint/Biome の `no-explicit-any: error` 強制 + Claude Hook",
                "Enforce `no-explicit-any: error` in ESLint/Biome + Claude Hook",
            ).into(),
            suggested_check_snippet: "{\n  \"rules\": {\n    \"@typescript-eslint/no-explicit-any\": \"error\",\n    \"@typescript-eslint/consistent-type-assertions\": [\"error\", { \"assertionStyle\": \"never\" }]\n  }\n}".into(),
            can_apply_to_harness: true,
        },
        (PatternCategory::FormattingStyle, _) => {
            let snippet = if is_rust {
                "cargo fmt --all -- --check\ncargo clippy --workspace --all-targets -- -D warnings"
            } else if is_py {
                "ruff check .\nruff format --check ."
            } else {
                tr(
                    "npx biome check . # または npx eslint . --max-warnings=0",
                    "npx biome check . # or: npx eslint . --max-warnings=0",
                )
            };
            PatternGuidance {
                title: tr("未使用コード・命名・フォーマット規約の繰り返し指摘", "Repeated feedback on unused code, naming and formatting").into(),
                summary: trf!(
                    "{pr_count} 件の PR（{path_hint}）で未使用 import/変数・フォーマット・命名の指摘が発生しています。",
                    "Unused imports/variables, formatting and naming were flagged in {pr_count} PR(s) ({path_hint})."
                ),
                mechanizability: Mechanizability::FullAuto,
                mechanism: MechanismKind::LinterRule,
                rationale: tr(
                    "フォーマット・未使用コード・命名規約は人がレビューで指摘する領域ではありません。Linter/Formatter と PostToolUse / Stop Hook・CI で完全に機械化できます。",
                    "Formatting, unused code and naming conventions should not need human review. A linter/formatter with PostToolUse / Stop Hooks and CI can automate them completely.",
                ).into(),
                existing_gap: if inventory.linters.is_empty() {
                    tr(
                        "リポジトリに自動 Formatter / Linter 設定が検出されませんでした。",
                        "No automatic formatter or linter configuration was detected in the repository.",
                    ).into()
                } else {
                    trf!(
                        "既存ツール（{}）は存在しますが、コミット前または PR CI での `--max-warnings=0` / `-D warnings` 強制が不足しています。",
                        "Tools exist ({}), but `--max-warnings=0` / `-D warnings` is not enforced before commit or in PR CI.",
                        inventory.linters.join(", ")
                    )
                },
                suggested_check_title: tr(
                    "Formatter / Linter の厳格化と自動フック適用",
                    "Tighten the formatter / linter and run them automatically from hooks",
                ).into(),
                suggested_check_snippet: snippet.into(),
                can_apply_to_harness: true,
            }
        }
        (PatternCategory::ErrorHandling, "swallowed-error") | (PatternCategory::ErrorHandling, "no-unwrap") => {
            let snippet = if is_rust {
                "# Cargo.toml / clippy.toml\ncargo clippy --workspace -- -D clippy::unwrap_used -D clippy::expect_used"
            } else {
                tr(
                    "// ESLint: 空の catch やエラー握りつぶしを禁止\n{\n  \"rules\": {\n    \"no-empty\": [\"error\", { \"allowEmptyCatch\": false }],\n    \"@typescript-eslint/no-floating-promises\": \"error\"\n  }\n}",
                    "// ESLint: forbid empty catch blocks and swallowed errors\n{\n  \"rules\": {\n    \"no-empty\": [\"error\", { \"allowEmptyCatch\": false }],\n    \"@typescript-eslint/no-floating-promises\": \"error\"\n  }\n}",
                )
            };
            PatternGuidance {
                title: tr(
                    "エラー握りつぶし・例外ハンドリング漏れの繰り返し指摘",
                    "Repeated feedback on swallowed errors and missing exception handling",
                ).into(),
                summary: trf!(
                    "{pr_count} 件の PR（{path_hint}）で `catch` 内の握りつぶしや例外・ログ出力漏れが指摘されています。",
                    "Errors swallowed in `catch`, or missing exception handling and logging, were flagged in {pr_count} PR(s) ({path_hint})."
                ),
                mechanizability: Mechanizability::FullAuto,
                mechanism: MechanismKind::ClaudeHook,
                rationale: tr(
                    "空の `catch` や `unwrap()`、ログなしの例外返却は Linter ルール（`no-empty` / `clippy::unwrap_used`）と差分スキャン Hook で機械的にブロックできます。",
                    "Empty `catch` blocks, `unwrap()` and exceptions returned without logging can be blocked automatically with linter rules (`no-empty` / `clippy::unwrap_used`) and a diff-scanning hook.",
                ).into(),
                existing_gap: tr(
                    "既存テストは正常系中心で、エラー握りつぶしパターンを静的に検出するルール・フックが未設定です。",
                    "Existing tests focus on the happy path, and no rule or hook statically detects swallowed errors.",
                ).into(),
                suggested_check_title: tr(
                    "エラー握りつぶし検出 Linter ルール & Stop Hook 追加",
                    "Add a linter rule and Stop Hook that detect swallowed errors",
                ).into(),
                suggested_check_snippet: snippet.into(),
                can_apply_to_harness: true,
            }
        }
        (PatternCategory::ErrorHandling, _) => PatternGuidance {
            title: tr("エラー処理・構造化ログ出力の不足", "Insufficient error handling and structured logging").into(),
            summary: trf!(
                "{pr_count} 件の PR でエラー時のログ出力・ステータス返却・リトライ設計が指摘されています。",
                "Error logging, status responses or retry design were flagged in {pr_count} PR(s)."
            ),
            mechanizability: Mechanizability::SemiAuto,
            mechanism: MechanismKind::HarnessRule,
            rationale: tr(
                "エラー処理の規約を `.claude/rules/` に明文化し、異常系パターン検査スクリプトと組み合わせることで再発を抑えられます。",
                "Writing the error handling conventions into `.claude/rules/` and combining them with a script that checks failure paths helps prevent recurrence.",
            ).into(),
            existing_gap: tr(
                "エラーハンドリング方針がレビュー時の暗黙知になっており、機械検査ルールがありません。",
                "The error handling policy is unwritten knowledge applied during review, and no automated rule checks it.",
            ).into(),
            suggested_check_title: tr("エラーハンドリング規約のルール化と静的チェック", "Write down error handling conventions and check them statically").into(),
            suggested_check_snippet: tr(
                "1. すべての catch ブロックで構造化エラーログまたは上位への再送出を必須化\n2. 外部API失敗時は 5xx / リトライ可能エラーを区別して返却",
                "1. Require every catch block to write a structured error log or rethrow to the caller\n2. When an external API fails, distinguish 5xx from retryable errors in the response",
            ).into(),
            can_apply_to_harness: true,
        },
        (PatternCategory::TestCoverage, _) => {
            let runner = if !inventory.test_runners.is_empty() {
                inventory.test_runners.join(", ")
            } else if is_rust {
                "cargo test".into()
            } else if is_ts {
                "vitest / jest".into()
            } else if is_py {
                "pytest".into()
            } else {
                "test runner".into()
            };
            PatternGuidance {
                title: tr("境界値・回帰テスト不足の繰り返し指摘", "Repeated feedback on missing boundary and regression tests").into(),
                summary: trf!(
                    "{pr_count} 件の PR（{path_hint}）でユニットテスト・境界値・回帰テストの追加が繰り返し求められています。",
                    "Reviewers repeatedly asked for unit, boundary or regression tests in {pr_count} PR(s) ({path_hint})."
                ),
                mechanizability: Mechanizability::SemiAuto,
                mechanism: MechanismKind::CiCheck,
                rationale: tr(
                    "対象ディレクトリ（例: `src/api/`, `src/billing/`）の変更時にテストファイル差分を必須とする差分ガード＋テスト実行（およびカバレッジ差分チェック）で大部分を機械化できます。",
                    "Most of this can be automated with a diff guard that requires test changes when target directories (e.g. `src/api/`, `src/billing/`) change, plus a test run (and a coverage diff check).",
                ).into(),
                existing_gap: trf!(
                    "テスト実行環境（{runner}）はありますが、「業務ロジック変更時に対応するテスト追加を必須にするチェック」が PR ゲートにありません。",
                    "A test environment is available ({runner}), but no PR gate requires matching tests when business logic changes."
                ),
                suggested_check_title: tr("変更ファイル連動のテスト追加必須チェック（PR ガード）", "Require added tests for changed files (PR guard)").into(),
                suggested_check_snippet: tr(
                    "#!/usr/bin/env bash\nset -euo pipefail\nCHANGED=$(git diff --name-only origin/main...HEAD)\nif echo \"$CHANGED\" | grep -qE '^src/(billing|api|domain)/'; then\n  if ! echo \"$CHANGED\" | grep -qE '(test|spec)\\.'; then\n    echo 'ERROR: src/{billing,api,domain} の変更には対応するテスト追加が必要です' >&2\n    exit 1\n  fi\nfi",
                    "#!/usr/bin/env bash\nset -euo pipefail\nCHANGED=$(git diff --name-only origin/main...HEAD)\nif echo \"$CHANGED\" | grep -qE '^src/(billing|api|domain)/'; then\n  if ! echo \"$CHANGED\" | grep -qE '(test|spec)\\.'; then\n    echo 'ERROR: changes to src/{billing,api,domain} must include matching tests' >&2\n    exit 1\n  fi\nfi",
                ).into(),
                can_apply_to_harness: true,
            }
        }
        (PatternCategory::Security, _) => PatternGuidance {
            title: tr(
                "認可・署名検証・入力バリデーション漏れの指摘",
                "Missing authorization, signature verification or input validation",
            ).into(),
            summary: trf!(
                "{pr_count} 件の PR（{path_hint}）で権限チェック・署名検証・入力バリデーション漏れが指摘されています。",
                "Missing permission checks, signature verification or input validation were flagged in {pr_count} PR(s) ({path_hint})."
            ),
            mechanizability: Mechanizability::SemiAuto,
            mechanism: MechanismKind::ClaudeHook,
            rationale: tr(
                "API/Webhook 配下の変更時に認可ミドルウェア・バリデーション呼び出し・セキュリティテストの存在を静的解析（Semgrep/カスタムフック）で検査し、危険パターンの見落としを機械的に防げます。",
                "When API/Webhook code changes, static analysis (Semgrep or a custom hook) can check that authorization middleware, validation calls and security tests are present, so dangerous patterns are not overlooked.",
            ).into(),
            existing_gap: tr(
                "セキュリティ検査がレビュアーの目視依存になっており、静的セキュリティルールやガードレールフックが未配線です。",
                "Security checks depend on reviewers noticing problems, and no static security rules or guardrail hooks are wired up.",
            ).into(),
            suggested_check_title: tr(
                "API/認証変更時のセキュリティ静的チェック & ガードレールルール",
                "Static security checks and guardrail rules for API/auth changes",
            ).into(),
            suggested_check_snippet: tr(
                "# Semgrep またはカスタムチェック例:\n# 1. src/api/** の新規ハンドラに authGuard / verifySignature の呼び出しを必須化\n# 2. 401/403 拒否テストの存在を PR チェックで検証",
                "# Example Semgrep or custom checks:\n# 1. Require new handlers in src/api/** to call authGuard / verifySignature\n# 2. Verify in a PR check that 401/403 rejection tests exist",
            ).into(),
            can_apply_to_harness: true,
        },
        (PatternCategory::SchemaMigration, _) => PatternGuidance {
            title: tr(
                "マイグレーション後方互換性・ロールバック手順の確認漏れ",
                "Missing checks for migration compatibility and rollback steps",
            ).into(),
            summary: trf!(
                "{pr_count} 件の PR（{path_hint}）で DB マイグレーションの安全な適用（NOT NULL 制約やロールバック手順）が指摘されています。",
                "Safe rollout of DB migrations (NOT NULL constraints, rollback steps) was flagged in {pr_count} PR(s) ({path_hint})."
            ),
            mechanizability: Mechanizability::FullAuto,
            mechanism: MechanismKind::CiCheck,
            rationale: tr(
                "SQL マイグレーションファイルに対する破壊的操作（`ADD COLUMN ... NOT NULL` で DEFAULT なし、`DROP COLUMN` 等）は正規表現／Squawk 等のリンタと Hook で 100% 機械検出できます。",
                "Destructive operations in SQL migration files (`ADD COLUMN ... NOT NULL` without DEFAULT, `DROP COLUMN` and so on) can be detected fully automatically with regular expressions or a linter such as Squawk, run from a hook.",
            ).into(),
            existing_gap: tr(
                "マイグレーション SQL に対する自動リンタ（例: squawk / sqlfluff）や変更検知フックが CI に組み込まれていません。",
                "CI has no automatic linter for migration SQL (e.g. squawk / sqlfluff) and no hook that detects these changes.",
            ).into(),
            suggested_check_title: tr(
                "マイグレーション破壊的変更チェックスクリプト（CI / Hook）",
                "Script to detect breaking migration changes (CI / Hook)",
            ).into(),
            suggested_check_snippet: tr(
                "#!/usr/bin/env bash\nset -euo pipefail\n# DEFAULT なしの NOT NULL カラム追加や DROP TABLE を機械検知\ngit diff -- '*.sql' | grep -iE '^\\+.*ADD\\s+COLUMN.*NOT\\s+NULL' | grep -iv 'DEFAULT' && {\n  echo 'ERROR: DEFAULT なしの NOT NULL 追加は後方互換性を壊します（2段階マイグレーションを使用してください）' >&2\n  exit 1\n} || true",
                "#!/usr/bin/env bash\nset -euo pipefail\n# Detect NOT NULL columns added without DEFAULT, and DROP TABLE\ngit diff -- '*.sql' | grep -iE '^\\+.*ADD\\s+COLUMN.*NOT\\s+NULL' | grep -iv 'DEFAULT' && {\n  echo 'ERROR: adding NOT NULL without DEFAULT breaks backward compatibility (use a two-step migration)' >&2\n  exit 1\n} || true",
            ).into(),
            can_apply_to_harness: true,
        },
        (PatternCategory::DocsPrHygiene, _) => PatternGuidance {
            title: tr(
                "PR 説明・変更理由・スクリーンショット不足の繰り返し指摘",
                "Repeated feedback on missing PR descriptions, reasons and screenshots",
            ).into(),
            summary: trf!(
                "{pr_count} 件の PR で変更理由・動作確認手順・UIスクリーンショットなどの記載不足が指摘されています。",
                "Missing change reasons, verification steps or UI screenshots were flagged in {pr_count} PR(s)."
            ),
            mechanizability: Mechanizability::FullAuto,
            mechanism: MechanismKind::PrGuard,
            rationale: tr(
                "PR テンプレート（`.github/pull_request_template.md`）と GitHub Actions の PR 本文チェック（必須セクション未記入や UI 変更時の画像添付チェック）で完全に機械化できます。",
                "A PR template (`.github/pull_request_template.md`) and a GitHub Actions check of the PR body (empty required sections, missing images for UI changes) can automate this completely.",
            ).into(),
            existing_gap: if inventory.has_pr_template {
                tr(
                    "PR テンプレートは存在しますが、必須項目の記入を自動チェックする PR ワークフローがありません。",
                    "A PR template exists, but no PR workflow checks that the required fields are filled in.",
                ).into()
            } else {
                tr(
                    "`.github/pull_request_template.md` および PR 本文の自動バリデーションが未設定です。",
                    "`.github/pull_request_template.md` and automatic validation of the PR body are not set up.",
                ).into()
            },
            suggested_check_title: tr(
                "PR テンプレート整備 + PR 本文必須項目自動チェック",
                "Provide a PR template + automatically check required PR body sections",
            ).into(),
            suggested_check_snippet: tr(
                "# .github/workflows/pr-hygiene.yml\n# PR本文に「変更理由」「検証方法」が含まれ、UI変更時は画像リンクがあることを自動検証",
                "# .github/workflows/pr-hygiene.yml\n# Verify that the PR body contains \"Reason for change\" and \"How to verify\", and that UI changes include an image link",
            ).into(),
            can_apply_to_harness: true,
        },
        (PatternCategory::ArchitectureBoundary, _) => PatternGuidance {
            title: tr("レイヤー・依存境界違反の繰り返し指摘", "Repeated feedback on layer and dependency boundary violations").into(),
            summary: trf!(
                "{pr_count} 件の PR（{path_hint}）で禁止レイヤー間の直接 import などアーキテクチャ境界違反が指摘されています。",
                "Architecture boundary violations, such as direct imports between forbidden layers, were flagged in {pr_count} PR(s) ({path_hint})."
            ),
            mechanizability: Mechanizability::FullAuto,
            mechanism: MechanismKind::LinterRule,
            rationale: tr(
                "モジュール間の依存方向（例: `ui` → `db` 直接 import 禁止）は `eslint-plugin-boundaries` / `dependency-cruiser` / `meta-lang` アーキテクチャ検査で 100% 機械的に強制できます。",
                "Dependency directions between modules (e.g. no direct `ui` → `db` imports) can be enforced fully automatically with `eslint-plugin-boundaries`, `dependency-cruiser` or `meta-lang` architecture checks.",
            ).into(),
            existing_gap: tr(
                "依存境界ルールがコードや Linter に定義されておらず、シニアのレビュー記憶に頼っています。",
                "Dependency boundaries are not defined in code or linter rules, and depend on what senior reviewers remember.",
            ).into(),
            suggested_check_title: tr(
                "依存境界ルール（no-restricted-imports / dependency-cruiser）強制",
                "Enforce dependency boundaries (no-restricted-imports / dependency-cruiser)",
            ).into(),
            suggested_check_snippet: tr(
                "{\n  \"rules\": {\n    \"no-restricted-imports\": [\"error\", {\n      \"patterns\": [{ \"group\": [\"**/db/*\"], \"message\": \"UI/API層から DB 層への直接 import は禁止です\" }]\n    }]\n  }\n}",
                "{\n  \"rules\": {\n    \"no-restricted-imports\": [\"error\", {\n      \"patterns\": [{ \"group\": [\"**/db/*\"], \"message\": \"UI/API layers must not import the DB layer directly\" }]\n    }]\n  }\n}",
            ).into(),
            can_apply_to_harness: true,
        },
        (PatternCategory::Performance, _) => PatternGuidance {
            title: tr("N+1 クエリ・パフォーマンス劣化リスクの指摘", "N+1 queries and performance regression risks").into(),
            summary: trf!(
                "{pr_count} 件の PR（{path_hint}）でループ内クエリ（N+1）やリソース効率が指摘されています。",
                "Queries inside loops (N+1) or resource efficiency were flagged in {pr_count} PR(s) ({path_hint})."
            ),
            mechanizability: Mechanizability::SemiAuto,
            mechanism: MechanismKind::HarnessRule,
            rationale: tr(
                "ループ内 DB/API 呼び出しを警告する静的ルール＋クエリ件数アサーションテスト・レビュー観点ルールで早期検出できます。",
                "Static rules that warn about DB/API calls inside loops, tests that assert the number of queries, and a written review rule catch these problems early.",
            ).into(),
            existing_gap: tr(
                "クエリ発行回数の自動検証やループ内 I/O 禁止の機械ルールが未整備です。",
                "Nothing verifies the number of queries automatically, and no rule forbids I/O inside loops.",
            ).into(),
            suggested_check_title: tr(
                "N+1 防止ルール（.claude/rules）＋クエリ数上限テスト",
                "N+1 prevention rule (.claude/rules) + query count limit test",
            ).into(),
            suggested_check_snippet: tr(
                "// テスト内で SQL 発行回数を計測し、一覧取得 API でレコード数に比例したクエリ増加を検知する",
                "// Count the SQL queries issued in a test, and detect list APIs whose query count grows with the number of records",
            ).into(),
            can_apply_to_harness: true,
        },
        (PatternCategory::BusinessLogic, "unagreed-spec") => PatternGuidance {
            title: tr("未合意の業務仕様・例外ケースの判断待ち", "Business rules and exceptions waiting for a decision").into(),
            summary: trf!(
                "{pr_count} 件の PR（{path_hint}）で業務仕様の例外扱いについて人による合意・確認が発生しています。",
                "People had to agree on or confirm exceptions to business rules in {pr_count} PR(s) ({path_hint})."
            ),
            mechanizability: Mechanizability::HumanOnly,
            mechanism: MechanismKind::SpecGate,
            rationale: tr(
                "業務ルールの意思決定自体は人が行うべき領域です。ただし、決定済みケースと未決の例外ケースを Prose/Spec Studio の決定表として明文化しておけば、実装着手前の手戻りとレビューでの認識齟齬を防げます。",
                "Deciding business rules is a job for people. Still, writing the decided cases and the open exceptions into a Prose/Spec Studio decision table prevents rework before implementation and misunderstandings during review.",
            ).into(),
            existing_gap: if inventory.has_specs {
                tr(
                    "仕様ファイルはありますが、この例外ケースの決定表が最新化されていません。",
                    "Spec files exist, but the decision table for this exception is not up to date.",
                ).into()
            } else {
                tr(
                    "業務仕様・例外条件の決定表（`specs/*.spec.md`）がなく、PR レビュー時に初めて仕様確認が起きています。",
                    "There is no decision table for business rules and exceptions (`specs/*.spec.md`), so specs are first confirmed during PR review.",
                ).into()
            },
            suggested_check_title: tr(
                "業務仕様・例外境界の決定表化（Prose Studio）",
                "Put business rules and exception boundaries into a decision table (Prose Studio)",
            ).into(),
            suggested_check_snippet: tr(
                "# 決定表で「自動テスト化する確定仕様」と「人が判断する例外仕様」の境界を固定する",
                "# Use a decision table to fix the boundary between settled rules covered by automated tests and exceptions decided by people",
            ).into(),
            can_apply_to_harness: true,
        },
        _ => PatternGuidance {
            title: trf!("{} に関する繰り返し指摘", "Repeated feedback on {}", category.label()),
            summary: trf!(
                "{pr_count} 件の PR で「{}」に関する確認・指摘が繰り返されています。",
                "Checks or feedback about \"{}\" were repeated in {pr_count} PR(s).",
                category.label()
            ),
            mechanizability: Mechanizability::SemiAuto,
            mechanism: MechanismKind::HarnessRule,
            rationale: tr(
                "繰り返し発生する確認観点を `.claude/rules/` と検証スクリプトに落とし込むことで、PR 提出前の自己チェック率を高められます。",
                "Turning recurring review points into `.claude/rules/` and verification scripts increases how often they are checked before a PR is submitted.",
            ).into(),
            existing_gap: tr(
                "対象領域の自動チェックおよびエージェント向け明文化ルールが不足しています。",
                "This area lacks automated checks and written rules for agents.",
            ).into(),
            suggested_check_title: trf!("{} の機械チェック・ルール整備", "Automated checks and rules for {}", category.label()),
            suggested_check_snippet: trf!(
                "# 根拠コメント抜粋:\n# {}\n# → チェックルールと検証手順を自動化する",
                "# Excerpt from the evidence:\n# {}\n# → Automate the check rule and verification steps",
                truncate_str(sample_text, 100)
            ),
            can_apply_to_harness: true,
        },
    }
}

pub(super) fn priority_label(score: u32) -> &'static str {
    match score {
        70.. => "high",
        45.. => "medium",
        _ => "low",
    }
}

pub(super) fn compute_priority_score(
    pr_count: usize,
    occurrence_count: usize,
    reviewer_count: usize,
    mechanizability: Mechanizability,
    category: PatternCategory,
) -> u32 {
    let freq_score = (pr_count.min(6) as u32 * 9) + (occurrence_count.min(8) as u32 * 3);
    let breadth_score = (reviewer_count.min(3) as u32) * 4;
    let auto_bonus = match mechanizability {
        Mechanizability::FullAuto => 20,
        Mechanizability::SemiAuto => 12,
        Mechanizability::HumanOnly => 4,
    };
    let severity_bonus = match category {
        PatternCategory::Security | PatternCategory::SchemaMigration => 14,
        PatternCategory::ErrorHandling | PatternCategory::TestCoverage => 10,
        PatternCategory::TypeSafety | PatternCategory::ArchitectureBoundary => 8,
        _ => 4,
    };
    (freq_score + breadth_score + auto_bonus + severity_bonus).min(100)
}

/// 既存の改善バックログと最新スキャンの反復パターンをマージし、
/// ステータス・担当者・メモを保持しつつ「再発検知」「検証可能通知」を自動計算する。
///
/// `fallback` は AI モードのときのルールベースの分類結果。AI が既知パターンを返さなくても、
/// ルール由来の項目を誤って「再発 0 件」にしないための実測値として使い、新規項目は作らない。
/// `ai_absence_known` が `false` なら、AI 由来の項目は見つからなくても未計測として前回の値を残す
/// （ルールモードでの調査と、一部の指摘しか AI に渡せなかった調査が該当する）。
pub fn merge_improvements(
    existing: &[ImprovementActionItem],
    patterns: &[RecurringPattern],
    fallback: &[RecurringPattern],
    ai_absence_known: bool,
    now_iso: &str,
) -> Vec<ImprovementActionItem> {
    // 同じ ID があれば後から入れる `patterns` を優先する
    let pattern_map: BTreeMap<&str, &RecurringPattern> = fallback
        .iter()
        .chain(patterns)
        .map(|p| (p.id.as_str(), p))
        .collect();
    let mut seen_pattern_ids = BTreeSet::new();
    let mut merged = Vec::new();

    for item in existing {
        let mut next = item.clone();
        if let Some(pid) = item.pattern_id.as_deref() {
            seen_pattern_ids.insert(pid.to_string());
            if let Some(pat) = pattern_map.get(pid) {
                next.latest_pr_count = pat.pr_count;
                next.latest_occurrence_count = pat.occurrence_count;
                next.evidence_prs = pat.pr_numbers.clone();
                next.affected_paths = pat.affected_paths.clone();
                next.priority_score = pat.priority_score;
                next.priority = pat.priority.clone();
                next.existing_gap = pat.existing_gap.clone();
                let pat_en = pat.text_en.as_ref();
                if let Some(text) = &mut next.text_en {
                    text.existing_gap =
                        pat_en.map_or(&pat.existing_gap, |t| &t.existing_gap).clone();
                    if text.suggested_check_snippet.trim().is_empty() {
                        text.suggested_check_snippet = pat_en
                            .map_or(&pat.suggested_check_snippet, |t| &t.suggested_check_snippet)
                            .clone();
                    }
                }
                if next.suggested_check_snippet.trim().is_empty() {
                    next.suggested_check_snippet = pat.suggested_check_snippet.clone();
                }

                // 導入済み・検証済みなのに、導入後に再発したかチェック
                let is_post_impl = matches!(
                    next.status,
                    ImprovementStatus::Implemented | ImprovementStatus::Verified
                );
                if is_post_impl {
                    let recurred_after_impl = match next.implemented_at.as_deref() {
                        Some(impl_ts) => has_signal_after(&pat.signals, impl_ts),
                        None => pat.pr_count > 0,
                    };
                    next.recurrence_alert = recurred_after_impl;
                    next.ready_to_verify =
                        next.status == ImprovementStatus::Implemented && !recurred_after_impl;
                } else {
                    next.recurrence_alert = false;
                    next.ready_to_verify = false;
                }
            } else if ai_absence_known || !pid.starts_with(AI_PATTERN_PREFIX) {
                // 最新スキャンでこのパターンが 0 件になった！
                next.latest_pr_count = 0;
                next.latest_occurrence_count = 0;
                next.recurrence_alert = false;
                next.ready_to_verify = next.status == ImprovementStatus::Implemented;
            }
        }
        merged.push(next);
    }

    // 新規検出された反復パターンを Open の改善アイテムとして自動追加
    for pat in patterns {
        if seen_pattern_ids.contains(&pat.id) {
            continue;
        }
        merged.push(ImprovementActionItem {
            id: format!("imp-{}", short_hash(&pat.id)),
            pattern_id: Some(pat.id.clone()),
            title: pat.suggested_check_title.clone(),
            description: format!("{} {}", pat.summary, pat.rationale),
            category: pat.category,
            mechanizability: pat.mechanizability,
            mechanism: pat.recommended_mechanism,
            priority: pat.priority.clone(),
            priority_score: pat.priority_score,
            status: ImprovementStatus::Open,
            owner: String::new(),
            notes: String::new(),
            implementation_pr: String::new(),
            suggested_check_snippet: pat.suggested_check_snippet.clone(),
            existing_gap: pat.existing_gap.clone(),
            can_apply_to_harness: pat.can_apply_to_harness,
            baseline_pr_count: pat.pr_count,
            latest_pr_count: pat.pr_count,
            latest_occurrence_count: pat.occurrence_count,
            evidence_prs: pat.pr_numbers.clone(),
            affected_paths: pat.affected_paths.clone(),
            recurrence_alert: false,
            ready_to_verify: false,
            created_at: now_iso.to_string(),
            updated_at: now_iso.to_string(),
            status_changed_at: None,
            implemented_at: None,
            text_en: pat.text_en.as_ref().map(localize::improvement_text_en),
        });
    }

    // 再発アラート最優先 → アクティブ状態優先 → 優先度スコア順
    merged.sort_by(|a, b| {
        let rank = |s: ImprovementStatus| match s {
            ImprovementStatus::InProgress => 0u8,
            ImprovementStatus::Open => 1,
            ImprovementStatus::Implemented => 2,
            ImprovementStatus::Verified => 3,
            ImprovementStatus::WontFix => 4,
        };
        (!a.recurrence_alert, rank(a.status), std::cmp::Reverse(a.priority_score), &a.id).cmp(&(
            !b.recurrence_alert,
            rank(b.status),
            std::cmp::Reverse(b.priority_score),
            &b.id,
        ))
    });

    merged
}

fn has_signal_after(signals: &[ReviewSignal], since_iso: &str) -> bool {
    let Ok(since_dt) = DateTime::parse_from_rfc3339(since_iso) else {
        return !signals.is_empty();
    };
    let since_utc = since_dt.with_timezone(&Utc);
    signals.iter().any(|s| {
        DateTime::parse_from_rfc3339(&s.created_at)
            .map(|dt| dt.with_timezone(&Utc) > since_utc)
            .unwrap_or(false)
    })
}

/// 全体サマリ集計を計算する。
pub fn compute_summary(
    prs: &[PrSummary],
    patterns: &[RecurringPattern],
    improvements: &[ImprovementActionItem],
) -> WorkspaceSummary {
    let total_prs = prs.len();
    let prs_with_signals = prs.iter().filter(|p| p.signal_count > 0).count();
    let total_signals: usize = patterns.iter().map(|p| p.occurrence_count).sum();
    let recurring_pattern_count = patterns.len();

    let full_auto_patterns = patterns
        .iter()
        .filter(|p| p.mechanizability == Mechanizability::FullAuto)
        .count();
    let semi_auto_patterns = patterns
        .iter()
        .filter(|p| p.mechanizability == Mechanizability::SemiAuto)
        .count();
    let human_only_patterns = patterns
        .iter()
        .filter(|p| p.mechanizability == Mechanizability::HumanOnly)
        .count();

    let mechanizable_signal_count: usize = patterns
        .iter()
        .filter(|p| p.mechanizability != Mechanizability::HumanOnly)
        .map(|p| p.occurrence_count)
        .sum();
    let mechanizable_ratio_pct = if total_signals == 0 {
        0
    } else {
        ((mechanizable_signal_count as f64 / total_signals as f64) * 100.0).round() as u32
    };

    let open_count = improvements
        .iter()
        .filter(|i| i.status == ImprovementStatus::Open)
        .count();
    let in_progress_count = improvements
        .iter()
        .filter(|i| i.status == ImprovementStatus::InProgress)
        .count();
    let implemented_count = improvements
        .iter()
        .filter(|i| i.status == ImprovementStatus::Implemented)
        .count();
    let verified_count = improvements
        .iter()
        .filter(|i| i.status == ImprovementStatus::Verified)
        .count();
    let wont_fix_count = improvements
        .iter()
        .filter(|i| i.status == ImprovementStatus::WontFix)
        .count();
    let recurrence_alert_count = improvements.iter().filter(|i| i.recurrence_alert).count();
    let ready_to_verify_count = improvements.iter().filter(|i| i.ready_to_verify).count();

    let count_source = |source: SignalSource| {
        patterns
            .iter()
            .flat_map(|p| &p.signals)
            .filter(|s| s.source == source)
            .count()
    };

    let mut cat_map: BTreeMap<PatternCategory, (usize, usize, BTreeSet<u64>)> = BTreeMap::new();
    for p in patterns {
        let entry = cat_map
            .entry(p.category)
            .or_insert_with(|| (0, 0, BTreeSet::new()));
        entry.0 += p.occurrence_count;
        entry.1 += 1;
        for pr_no in &p.pr_numbers {
            entry.2.insert(*pr_no);
        }
    }
    let mut category_counts: Vec<CategoryStat> = cat_map
        .into_iter()
        .map(|(category, (signal_count, pattern_count, pr_set))| CategoryStat {
            category,
            signal_count,
            pattern_count,
            pr_count: pr_set.len(),
        })
        .collect();
    category_counts.sort_by(|a, b| b.signal_count.cmp(&a.signal_count));

    WorkspaceSummary {
        total_prs,
        prs_with_signals,
        total_signals,
        recurring_pattern_count,
        full_auto_patterns,
        semi_auto_patterns,
        human_only_patterns,
        mechanizable_signal_count,
        mechanizable_ratio_pct,
        open_count,
        in_progress_count,
        implemented_count,
        verified_count,
        wont_fix_count,
        recurrence_alert_count,
        ready_to_verify_count,
        incident_fix_count: count_source(SignalSource::IncidentFix),
        bug_fix_count: count_source(SignalSource::BugFix),
        category_counts,
    }
}

/// 履歴比較用のスナップショットを構築する。
pub fn build_snapshot(
    repo_slug: &str,
    days: u32,
    data_source: &str,
    summary: &WorkspaceSummary,
    scanned_at: &str,
) -> ScanSnapshot {
    ScanSnapshot {
        id: format!("snap-{}", short_hash(&format!("{repo_slug}-{scanned_at}"))),
        scanned_at: scanned_at.to_string(),
        repo_slug: repo_slug.to_string(),
        days,
        data_source: data_source.to_string(),
        total_prs: summary.total_prs,
        prs_with_signals: summary.prs_with_signals,
        total_signals: summary.total_signals,
        recurring_pattern_count: summary.recurring_pattern_count,
        mechanizable_signal_count: summary.mechanizable_signal_count,
        mechanizable_ratio_pct: summary.mechanizable_ratio_pct,
        open_improvements: summary.open_count,
        in_progress_improvements: summary.in_progress_count,
        implemented_improvements: summary.implemented_count,
        verified_improvements: summary.verified_count,
        recurrence_alert_count: summary.recurrence_alert_count,
    }
}

pub(super) fn short_hash(input: &str) -> String {
    let mut h = Sha256::new();
    h.update(input.as_bytes());
    format!("{:x}", h.finalize())[..10].to_string()
}

fn truncate_str(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        s.to_string()
    } else {
        let head: String = s.chars().take(max_chars.saturating_sub(1)).collect();
        format!("{head}…")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pr_review::collector::build_demo_dataset;

    #[test]
    fn analyzes_demo_prs_into_recurring_patterns_and_improvements() {
        let raw = build_demo_dataset("acme/billing-api");
        let inv = RepoCheckInventory {
            languages: vec!["TypeScript / JavaScript".into()],
            test_runners: vec!["Vitest".into()],
            ..Default::default()
        };

        let out = analyze_pull_requests(&raw, &inv, false);
        assert_eq!(out.prs.len(), raw.len());
        let ids: BTreeSet<&str> = out.signals.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(ids.len(), out.signals.len(), "指摘 ID が重複している");
        assert!(
            out.patterns.len() >= 5,
            "expected at least 5 recurring patterns, got {}",
            out.patterns.len()
        );
        // `any` 禁止・エラー握りつぶし・手作業チェックリスト・テスト不足が検出される
        assert!(out
            .patterns
            .iter()
            .any(|p| p.category == PatternCategory::TypeSafety
                && p.mechanizability == Mechanizability::FullAuto));
        assert!(out
            .patterns
            .iter()
            .any(|p| p.category == PatternCategory::ErrorHandling));
        assert!(out
            .patterns
            .iter()
            .any(|p| p.signals.iter().any(|s| s.source == SignalSource::PrChecklist)));

        let now = Utc::now().to_rfc3339();
        let mut items = merge_improvements(&[], &out.patterns, &[], true, &now);
        assert_eq!(items.len(), out.patterns.len());

        // 1件を「導入済み（過去時刻）」にして再スキャンすると再発アラートが立つ
        items[0].status = ImprovementStatus::Implemented;
        items[0].implemented_at = Some("2020-01-01T00:00:00Z".into());
        let remapped = merge_improvements(&items, &out.patterns, &[], true, &now);
        assert!(remapped.iter().any(|i| i.recurrence_alert));

        // パターンが消滅した再スキャンでは ready_to_verify が立つ
        let cleared = merge_improvements(&items, &[], &[], true, &now);
        let target = cleared.iter().find(|i| i.id == items[0].id).unwrap();
        assert!(!target.recurrence_alert);
        assert!(target.ready_to_verify);

        // AI モードで AI が返さなくても、ルール側で見つかっていれば再発として扱う
        let ai_missed = merge_improvements(&items, &[], &out.patterns, true, &now);
        assert_eq!(ai_missed.len(), items.len());
        assert!(ai_missed.iter().any(|i| i.recurrence_alert));

        // AI 由来の項目は、ルールモードの調査では「再発 0 件」と判定しない
        items[0].pattern_id = Some(format!("{AI_PATTERN_PREFIX}x"));
        let id = items[0].id.clone();
        let find = |list: Vec<ImprovementActionItem>| list.into_iter().find(|i| i.id == id).unwrap();
        assert!(!find(merge_improvements(&items, &[], &[], false, &now)).ready_to_verify);
        assert!(find(merge_improvements(&items, &[], &[], true, &now)).ready_to_verify);
    }

    #[test]
    fn filters_out_noise_comments() {
        assert!(is_noise_comment("LGTM!"));
        assert!(is_noise_comment("ありがとうございます！"));
        assert!(is_noise_comment("修正しました"));
        assert!(!is_noise_comment("ここ `any` 型が使われています。明示的な型定義にしてください。"));
    }

    #[test]
    fn english_guidance_covers_every_category_and_language() {
        use crate::pr_review::localize::contains_japanese;
        use PatternCategory::*;
        let subtopics = [
            (TypeSafety, "no-explicit-any"),
            (TypeSafety, "null-guard"),
            (TypeSafety, "type-definition"),
            (ErrorHandling, "swallowed-error"),
            (ErrorHandling, "no-unwrap"),
            (ErrorHandling, "error-logging"),
            (FormattingStyle, "unused-code"),
            (FormattingStyle, "naming-convention"),
            (FormattingStyle, "lint-format"),
            (TestCoverage, "missing-tests"),
            (Security, "security-validation"),
            (SchemaMigration, "safe-migration"),
            (SchemaMigration, "schema-env-sync"),
            (DocsPrHygiene, "pr-description"),
            (DocsPrHygiene, "docs-sync"),
            (ArchitectureBoundary, "layer-boundary"),
            (Performance, "n-plus-one"),
            (Performance, "perf-resource"),
            (BusinessLogic, "unagreed-spec"),
            (BusinessLogic, "manual-verification"),
        ];
        let filled = |lang: &str| RepoCheckInventory {
            languages: vec![lang.into()],
            ci_workflows: vec!["ci.yml".into()],
            linters: vec!["linter".into()],
            test_runners: vec!["runner".into()],
            harness_hooks: vec!["hook.sh".into()],
            harness_rules: vec!["rule.md".into()],
            has_pr_template: true,
            has_codeowners: true,
            has_specs: true,
        };
        let inventories = [
            RepoCheckInventory::default(),
            filled("TypeScript / JavaScript"),
            filled("Rust"),
            filled("Python"),
        ];
        let raw = with_locale(Locale::En, || build_demo_dataset("acme/billing-api"));
        let mut signals = analyze_pull_requests(&raw, &inventories[0], false).signals;
        signals.truncate(1);
        let texts = |category, subtopic, checklist, inv: &RepoCheckInventory| {
            let g = build_pattern_guidance(category, subtopic, checklist, &signals, &[], inv);
            [g.title, g.summary, g.rationale, g.existing_gap, g.suggested_check_title, g.suggested_check_snippet]
        };
        for inv in &inventories {
            for (category, subtopic) in subtopics {
                for checklist in [false, true] {
                    let en = with_locale(Locale::En, || texts(category, subtopic, checklist, inv));
                    for text in &en {
                        assert!(!text.is_empty() && !contains_japanese(text), "{subtopic}: {text}");
                    }
                    let ja = with_locale(Locale::Ja, || texts(category, subtopic, checklist, inv));
                    assert!(ja[..4].iter().all(|t| contains_japanese(t)), "{subtopic}: {ja:?}");
                }
            }
        }
    }
}
