//! 保存済みの PR 診断結果を、表示する言語に合わせる。
//!
//! 保存ファイルにはルールベースの文言を日本語で持ち、英語の文言を `text_en` に併せて持つ。
//! API と CLI は結果を返す直前に `localize_state` を通すので、言語を切り替えても再調査は要らない。
//! PR の本文・レビューコメント・人の入力と、AI が書いた文章は翻訳せずそのまま返す。

use super::analyzer::{CHECKLIST_LABEL, pattern_text_en};
use super::model::{
    ImprovementActionItem, ImprovementTextEn, PatternTextEn, PrReviewWorkspaceState,
    RecurringPattern, ReviewSignal, ScanEngine, SignalSource,
};
use super::past_bugs::{CAUSE_LABEL, CHANGED_FILES_LABEL, RELATED_ISSUE_LABEL};
use hc_core::i18n::{current_locale, tr};
use std::borrow::Cow;

pub const MANUAL_GAP_JA: &str = "手動登録された改善アクション";
pub const MANUAL_GAP_EN: &str = "Improvement action added manually";
pub const NO_SIGNALS_JA: &str = "分析対象のレビュー指摘がありませんでした。";
pub const NO_SIGNALS_EN: &str = "There was no review feedback to analyze.";

/// 保存形式の状態を、現在のロケールの表示用に変換する。戻り値は保存に使わない。
pub fn localize_state(mut state: PrReviewWorkspaceState) -> PrReviewWorkspaceState {
    let en = current_locale().is_en();
    for p in &mut state.patterns {
        let text = p.text_en.take();
        if !en {
            continue;
        }
        if let Some(t) = text {
            p.title = t.title;
            p.summary = t.summary;
            p.rationale = t.rationale;
            p.existing_gap = t.existing_gap;
            p.suggested_check_title = t.suggested_check_title;
            p.suggested_check_snippet = t.suggested_check_snippet;
        }
        for s in &mut p.signals {
            s.body = signal_body(s).into_owned();
        }
    }
    for i in &mut state.improvements {
        if let Some(t) = i.text_en.take().filter(|_| en) {
            i.title = t.title;
            i.description = t.description;
            i.existing_gap = t.existing_gap;
            i.suggested_check_snippet = t.suggested_check_snippet;
        }
    }
    if let Some(scan) = &mut state.ai_scan {
        if scan.summary == NO_SIGNALS_JA || scan.summary == NO_SIGNALS_EN {
            scan.summary = tr(NO_SIGNALS_JA, NO_SIGNALS_EN).to_string();
        }
    }
    state
}

/// シグナル本文のうち、Studio が付けた見出しだけを現在のロケールに合わせる。
pub fn signal_body(signal: &ReviewSignal) -> Cow<'_, str> {
    let body = signal.body.as_str();
    if !current_locale().is_en() {
        return Cow::Borrowed(body);
    }
    if signal.source == SignalSource::PrChecklist {
        return match body.strip_prefix(CHECKLIST_LABEL) {
            Some(rest) => Cow::Owned(format!("[PR checklist]{rest}")),
            None => Cow::Borrowed(body),
        };
    }
    if !signal.source.is_past_bug() {
        return Cow::Borrowed(body);
    }
    let body = body
        .replacen(&format!("\n{CHANGED_FILES_LABEL}"), "\nChanged files: ", 1)
        .replacen(&format!("\n{CAUSE_LABEL}"), "\nCause: ", 1)
        .replace(&format!("\n{RELATED_ISSUE_LABEL}"), "\nRelated issue #");
    Cow::Owned(body)
}

/// パターンの英語の文言から、改善アイテムの英語の文言を作る。
pub fn improvement_text_en(text: &PatternTextEn) -> ImprovementTextEn {
    ImprovementTextEn {
        title: text.suggested_check_title.clone(),
        description: format!("{} {}", text.summary, text.rationale),
        existing_gap: text.existing_gap.clone(),
        suggested_check_snippet: text.suggested_check_snippet.clone(),
    }
}

/// 英語の文言を持たない旧バージョンの保存データに、分かる範囲で英語の文言を補う。
pub fn backfill_text_en(state: &mut PrReviewWorkspaceState) {
    // AI が書いた文章はルールベースの文言で置き換えない
    if state.scan_engine == ScanEngine::Rules {
        for p in state.patterns.iter_mut().filter(|p| p.text_en.is_none()) {
            p.text_en = pattern_text_en(p, &state.inventory);
        }
    }
    let patterns = &state.patterns;
    for item in state.improvements.iter_mut().filter(|i| i.text_en.is_none()) {
        if item.existing_gap == MANUAL_GAP_JA {
            item.text_en = Some(ImprovementTextEn {
                title: item.title.clone(),
                description: item.description.clone(),
                existing_gap: MANUAL_GAP_EN.to_string(),
                suggested_check_snippet: item.suggested_check_snippet.clone(),
            });
            continue;
        }
        let pattern = patterns
            .iter()
            .find(|p| Some(p.id.as_str()) == item.pattern_id.as_deref());
        if let Some((p, en)) = pattern.and_then(|p| Some((p, p.text_en.as_ref()?))) {
            item.text_en = Some(match_saved_text(item, p, en));
        }
    }
}

/// パターンの文言と一致する項目だけを英語にし、人が編集した項目は元の文字列を残す。
fn match_saved_text(
    item: &ImprovementActionItem,
    pattern: &RecurringPattern,
    en: &PatternTextEn,
) -> ImprovementTextEn {
    let generated = improvement_text_en(en);
    let pick = |saved: &str, ja: &str, en: String| if saved == ja { en } else { saved.to_string() };
    ImprovementTextEn {
        title: pick(&item.title, &pattern.suggested_check_title, generated.title),
        // 説明の件数は初回検出時のままなので、件数を含まない理由の部分で判定する
        description: if item.description.ends_with(&pattern.rationale) {
            generated.description
        } else {
            item.description.clone()
        },
        existing_gap: pick(&item.existing_gap, &pattern.existing_gap, generated.existing_gap),
        suggested_check_snippet: pick(
            &item.suggested_check_snippet,
            &pattern.suggested_check_snippet,
            generated.suggested_check_snippet,
        ),
    }
}

/// 英語の文言に日本語が残っていないかをテストで確かめる。
#[cfg(test)]
pub(super) fn contains_japanese(text: &str) -> bool {
    text.chars().any(|c| {
        matches!(c, '\u{3000}'..='\u{30ff}' | '\u{3400}'..='\u{9fff}' | '\u{ff00}'..='\u{ffef}')
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pr_review::{
        CreateImprovementInput, ScanRequest, UpdateImprovementPatch, create_improvement,
        load_or_init_state, plan_gen, run_scan, store, update_improvement,
    };
    use hc_core::i18n::{Locale, with_locale};
    use std::path::Path;

    fn scan(repo: &Path, locale: Locale) -> PrReviewWorkspaceState {
        let req = ScanRequest {
            repo_slug: Some("acme/billing-api".into()),
            days: 30,
            include_bots: false,
            max_prs: 50,
            demo_mode: true,
        };
        with_locale(locale, || run_scan(repo, &req)).unwrap()
    }

    fn view(state: &PrReviewWorkspaceState, locale: Locale) -> PrReviewWorkspaceState {
        with_locale(locale, || localize_state(state.clone()))
    }

    fn with_store(test: impl FnOnce(&Path)) {
        let cfg = tempfile::tempdir().unwrap();
        let repo = tempfile::tempdir().unwrap();
        store::set_test_store_dir(Some(cfg.path().to_path_buf()));
        test(repo.path());
        store::set_test_store_dir(None);
    }

    /// 診断が生成した文言のうち、PR やコメントを引用しない欄を集める。
    fn generated(state: &PrReviewWorkspaceState) -> Vec<String> {
        let patterns = state.patterns.iter().flat_map(|p| {
            [&p.rationale, &p.existing_gap, &p.suggested_check_title]
        });
        let items = state.improvements.iter().flat_map(|i| [&i.title, &i.existing_gap]);
        patterns.chain(items).cloned().collect()
    }

    #[test]
    fn english_results_have_no_japanese() {
        with_store(|repo| {
            let state = view(&scan(repo, Locale::En), Locale::En);
            assert!(!state.patterns.is_empty() && !state.improvements.is_empty());
            let json = serde_json::to_string_pretty(&state).unwrap();
            let left: Vec<_> = json.lines().filter(|l| contains_japanese(l)).collect();
            assert!(left.is_empty(), "{left:#?}");
            assert!(!json.contains("text_en"));

            with_locale(Locale::En, || {
                let mut texts = vec![
                    plan_gen::export_markdown_report(&state),
                    plan_gen::build_workspace_fix_prompt(&state).unwrap(),
                ];
                for p in &state.patterns {
                    texts.push(plan_gen::build_pattern_fix_prompt(&state, &p.id).unwrap());
                }
                for item in &state.improvements {
                    texts.push(plan_gen::build_improvement_fix_prompt(&state, &item.id).unwrap());
                    let pattern =
                        state.patterns.iter().find(|p| Some(&p.id) == item.pattern_id.as_ref());
                    for target in [
                        plan_gen::ApplyTargetKind::HarnessRule,
                        plan_gen::ApplyTargetKind::StopHook,
                        plan_gen::ApplyTargetKind::ProseSpec,
                    ] {
                        // テンプレートがない原因では、計画の代わりに英語の案内が返る
                        let plan = plan_gen::build_improvement_plan(repo, item, pattern, target);
                        texts.push(match plan {
                            Ok(plan) => serde_json::to_string(&plan).unwrap(),
                            Err(e) => e.to_string(),
                        });
                    }
                }
                for text in &texts {
                    let left: Vec<_> = text.lines().filter(|l| contains_japanese(l)).collect();
                    assert!(left.is_empty(), "{left:#?}");
                }
            });
        });
    }

    #[test]
    fn language_switches_without_rescan_and_japanese_is_unchanged() {
        with_store(|repo| {
            let scanned = scan(repo, Locale::Ja);
            let saved = load_or_init_state(repo);
            let ja = view(&saved, Locale::Ja);
            // 日本語の表示は、英語の文言を外した保存内容と同じになる
            let mut expected = scanned.clone();
            expected.patterns.iter_mut().for_each(|p| p.text_en = None);
            expected.improvements.iter_mut().for_each(|i| i.text_en = None);
            assert_eq!(
                serde_json::to_value(&ja).unwrap(),
                serde_json::to_value(&expected).unwrap()
            );

            let en = view(&saved, Locale::En);
            for text in generated(&en) {
                assert!(!contains_japanese(&text), "{text}");
            }
            // 引用したレビューコメントは翻訳しない
            assert!(en.patterns.iter().flat_map(|p| &p.signals).any(|s| contains_japanese(&s.body)));
            assert_eq!(
                en.patterns.iter().map(|p| &p.id).collect::<Vec<_>>(),
                ja.patterns.iter().map(|p| &p.id).collect::<Vec<_>>()
            );

            // 英語で調査した結果も日本語に戻せる
            let ja = view(&scan(repo, Locale::En), Locale::Ja);
            assert!(ja.patterns.iter().all(|p| contains_japanese(&p.rationale)));
        });
    }

    #[test]
    fn user_input_is_kept_in_both_languages() {
        with_store(|repo| {
            let state = scan(repo, Locale::Ja);
            let id = state.improvements[0].id.clone();
            let patch = UpdateImprovementPatch {
                id: id.clone(),
                title: Some("独自の題名".into()),
                ..Default::default()
            };
            update_improvement(repo, patch).unwrap();
            // 再調査しても、人が付けた題名は両方の言語で残る
            let state = scan(repo, Locale::En);
            for locale in [Locale::Ja, Locale::En] {
                let state = view(&state, locale);
                let item = state.improvements.iter().find(|i| i.id == id).unwrap();
                assert_eq!(item.title, "独自の題名");
                assert_eq!(contains_japanese(&item.existing_gap), !locale.is_en());
            }

            let req = CreateImprovementInput {
                title: "Add a check".into(),
                description: "Why".into(),
                category: state.improvements[0].category,
                mechanizability: state.improvements[0].mechanizability,
                mechanism: state.improvements[0].mechanism,
                priority: "high".into(),
                owner: String::new(),
                suggested_check_snippet: String::new(),
                evidence_prs: vec![],
            };
            let state = create_improvement(repo, req).unwrap();
            let gap = |locale| {
                let state = view(&state, locale);
                state.improvements.iter().find(|i| i.title == "Add a check").unwrap().existing_gap.clone()
            };
            assert_eq!(gap(Locale::Ja), MANUAL_GAP_JA);
            assert_eq!(gap(Locale::En), MANUAL_GAP_EN);
        });
    }

    #[test]
    fn saved_data_without_english_text_is_backfilled() {
        with_store(|repo| {
            let current = scan(repo, Locale::Ja);
            let mut legacy = current.clone();
            legacy.patterns.iter_mut().for_each(|p| p.text_en = None);
            legacy.improvements.iter_mut().for_each(|i| i.text_en = None);
            legacy.improvements[0].title = "独自の題名".into();
            store::save_state(repo, &legacy).unwrap();

            let en = view(&load_or_init_state(repo), Locale::En);
            assert_eq!(en.improvements[0].title, "独自の題名");
            let expected = view(&current, Locale::En);
            assert_eq!(generated(&en)[..en.patterns.len() * 3], generated(&expected)[..en.patterns.len() * 3]);
            for (got, want) in en.improvements.iter().zip(&expected.improvements).skip(1) {
                assert_eq!((&got.title, &got.description), (&want.title, &want.description));
            }

            // AI が書いた文章は、ルールベースの英語で置き換えない
            legacy.scan_engine = ScanEngine::Ai;
            store::save_state(repo, &legacy).unwrap();
            let en = view(&load_or_init_state(repo), Locale::En);
            assert_eq!(en.patterns[0].title, legacy.patterns[0].title);
        });
    }
}
