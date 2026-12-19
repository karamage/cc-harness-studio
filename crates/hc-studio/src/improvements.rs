//! 同じリポジトリで得た通常診断と Doctor の根拠を対象別に整理する。
use anyhow::Result;
use hc_core::ir::{DiagnosticSeverity, HarnessGraph};
use hc_core::scan::scan_repository;
use hc_doctor::{BaselineMatch, DoctorReport};
use serde::Serialize;
use std::collections::BTreeMap;
use std::path::Path;

#[derive(Serialize)]
pub struct Overview {
    graph: HarnessGraph,
    doctor: Option<DoctorReport>,
    doctor_error: Option<String>,
    items: Vec<Improvement>,
}

#[derive(Serialize, PartialEq, Eq, PartialOrd, Ord, Debug, Copy, Clone)]
#[serde(rename_all = "snake_case")]
enum Priority {
    Critical,
    Warning,
    Improvement,
    Unknown,
}

#[derive(Serialize, PartialEq, Eq, PartialOrd, Ord, Copy, Clone)]
#[serde(rename_all = "snake_case")]
enum Reach {
    Root,
    Multiple,
    Local,
}

#[derive(Serialize)]
struct Improvement {
    key: String,
    // 連番は同一応答内で元の詳細を引くためだけに使う。
    diagnostic_id: Option<String>,
    rule_id: Option<&'static str>,
    preview: bool,
    path: String,
    field: Option<String>,
    line: Option<usize>,
    priority: Priority,
    reach: Reach,
    is_new: bool,
    sample: bool,
}

pub fn scan(repo: &Path, sample: Option<&Path>) -> Result<Overview> {
    let graph = scan_repository(repo)?;
    let (doctor, doctor_error) = match hc_doctor::diagnose(repo, &Default::default()) {
        Ok(report) => (Some(report), None),
        Err(err) => (None, Some(err.to_string())),
    };
    let items = collect(&graph, doctor.as_ref(), sample);
    Ok(Overview { graph, doctor, doctor_error, items })
}

fn reach(path: &str, multiple: bool) -> Reach {
    match path {
        "AGENTS.md" | "CLAUDE.md" | "GEMINI.md" => Reach::Root,
        _ if multiple => Reach::Multiple,
        _ => Reach::Local,
    }
}

fn collect(
    graph: &HarnessGraph,
    doctor: Option<&DoctorReport>,
    sample: Option<&Path>,
) -> Vec<Improvement> {
    let nested_sample = sample
        .and_then(|p| p.strip_prefix(&graph.repo_root).ok())
        .filter(|p| !p.as_os_str().is_empty());
    let is_sample =
        |path: &str| nested_sample.is_some_and(|prefix| Path::new(path).starts_with(prefix));
    let mut items = BTreeMap::new();
    let mut imports: BTreeMap<(&str, usize), Vec<String>> = BTreeMap::new();

    for d in &graph.diagnostics {
        let path = d.file_path.as_deref().unwrap_or_default();
        let soft_rule = d
            .quick_fix_id
            .as_deref()
            .and_then(|id| id.strip_prefix("fix-soft-rule:"))
            .and_then(|id| graph.soft_rules.iter().find(|r| r.id == id));
        let reference = d.broken_import.as_ref();
        let target = reference
            .map(|i| i.raw_ref.as_str())
            .or_else(|| soft_rule.map(|r| r.text.as_str()))
            .or(d.target_node_id.as_deref());
        let key = serde_json::json!([d.code, path, target]).to_string();
        if let Some(i) = reference {
            imports.entry((path, i.line)).or_default().push(key.clone());
        }
        items.insert(
            key.clone(),
            Improvement {
                key,
                diagnostic_id: Some(d.id.clone()),
                rule_id: None,
                preview: d.quick_fix_id.is_some() && !is_sample(path),
                path: path.into(),
                line: reference.map(|i| i.line).or_else(|| soft_rule.map(|r| r.line_number)),
                field: None,
                priority: match d.severity {
                    DiagnosticSeverity::Blocker => Priority::Critical,
                    DiagnosticSeverity::Warning => Priority::Warning,
                    DiagnosticSeverity::Optimization => Priority::Improvement,
                },
                reach: reach(path, d.code == "DUPLICATE_ROOT_CONTEXT"),
                is_new: false,
                sample: is_sample(path),
            },
        );
    }

    for rule in doctor.into_iter().flat_map(|report| &report.results) {
        let priority = match (rule.status, rule.severity) {
            ("unknown", _) => Priority::Unknown,
            ("fail", "critical") => Priority::Critical,
            ("fail", "warning") => Priority::Warning,
            ("fail", _) => Priority::Improvement,
            _ => continue,
        };
        let is_new = rule.baseline_status == Some(BaselineMatch::New);
        // 指示書のペアは一つの修正で解消する。両ファイルの根拠は元のレポートに保持する。
        let shared_target = match rule.id {
            "CTX-001" => Some("AGENTS.md"),
            "CTX-005" | "CTX-006" => Some("CLAUDE.md"),
            _ => None,
        };
        // 証拠が空でも、未設定の指摘そのものは残す。
        for index in 0..rule.evidence.len().max(1) {
            let ev = rule.evidence.get(index);
            if let Some(target) = shared_target
                && rule.evidence.iter().any(|e| e.path == target)
                && ev.is_some_and(|e| e.path != target)
            {
                continue;
            }
            let path = ev.map_or("", |e| e.path.as_str());
            let line = ev.and_then(|e| e.line);
            let field = ev.and_then(|e| e.field.clone());
            // 同じ行に複数の参照先がある場合、Doctor の行情報では一意に決められない。
            if rule.id == "CTX-002"
                && rule.status == "fail"
                && field.as_deref() == Some("reference")
                && let Some(keys) = line.and_then(|n| imports.get(&(path, n)))
                && let [key] = keys.as_slice()
                && let Some(item) = items.get_mut(key)
            {
                item.rule_id = Some(rule.id);
                item.field = field;
                item.is_new = is_new;
                continue;
            }
            let key = serde_json::json!([rule.id, path, field, line]).to_string();
            items.insert(
                key.clone(),
                Improvement {
                    key,
                    diagnostic_id: None,
                    rule_id: Some(rule.id),
                    // 個別の証拠から別の対象までまとめて変更する提案には直接遷移しない。
                    preview: rule.quick_fix.is_some()
                        && !is_sample(path)
                        && (shared_target.is_some() || rule.evidence.len() <= 1),
                    path: path.into(),
                    line,
                    field,
                    priority,
                    reach: reach(path, rule.evidence.len() > 1),
                    is_new,
                    sample: is_sample(path),
                },
            );
        }
    }

    let mut sorted: Vec<_> = items.into_values().collect();
    sorted.sort_by(|a, b| {
        (a.sample, a.priority, a.reach, !a.is_new, &a.path, &a.key)
            .cmp(&(b.sample, b.priority, b.reach, !b.is_new, &b.path, &b.key))
    });
    sorted
}

#[cfg(test)]
mod tests {
    use super::*;
    use hc_core::i18n::{Locale, with_locale};
    use std::fs;
    use tempfile::tempdir;

    #[test]
    fn sample_merges_evidence_and_prioritizes_the_root_reference() {
        let sample = crate::server::find_sample_repo().unwrap();
        let result = scan(&sample, Some(&sample)).unwrap();
        let first = &result.items[0];
        assert_eq!(first.path, "AGENTS.md");
        assert_eq!(first.line, Some(22));
        assert_eq!(first.rule_id, Some("CTX-002"));
        assert!(first.diagnostic_id.is_some());
        assert!(!first.sample);
        assert_eq!(result.items.iter().filter(|i| i.priority == Priority::Critical).count(), 2);
        assert!(result.items.iter().all(|i| !i.is_new));
        let links: Vec<_> = result.items.iter().filter(|i| i.rule_id == Some("CTX-006")).collect();
        assert_eq!(links.len(), 1);
        assert_eq!(links[0].path, "CLAUDE.md");
        assert!(links[0].preview);
    }

    #[test]
    fn references_stay_distinct_and_order_survives_locale_and_input_changes() {
        let repo = tempdir().unwrap();
        fs::write(repo.path().join("AGENTS.md"), "@docs/b.md\n@docs/a.md\n").unwrap();
        let ja = scan(repo.path(), None).unwrap();
        assert_eq!(
            ja.items
                .iter()
                .filter(|i| i.rule_id == Some("CTX-002") && i.diagnostic_id.is_some())
                .count(),
            2
        );
        let mut en = with_locale(Locale::En, || scan(repo.path(), None)).unwrap();
        en.graph.diagnostics.reverse();
        en.doctor.as_mut().unwrap().results.reverse();
        let reordered = collect(&en.graph, en.doctor.as_ref(), None);
        assert!(ja.items.iter().map(|i| &i.key).eq(reordered.iter().map(|i| &i.key)));
        assert_eq!(collect(&en.graph, None, None).len(), en.graph.diagnostics.len());
    }

    #[test]
    fn empty_repo_has_one_starter_action_without_writing_files() {
        let dir = tempdir().unwrap();
        let result = scan(dir.path(), None).unwrap();
        assert_eq!(result.items[0].rule_id, Some("CTX-001"));
        assert!(result.items[0].preview);
        assert_eq!(result.items.iter().filter(|i| i.rule_id == Some("CTX-001")).count(), 1);
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
    }

    #[test]
    fn only_the_known_nested_sample_is_separated() {
        let parent = tempdir().unwrap();
        let sample = parent.path().join("examples/demo");
        for dir in [sample.clone(), parent.path().join("examples/other")] {
            fs::create_dir_all(&dir).unwrap();
            fs::write(dir.join("AGENTS.md"), "@docs/missing.md\n").unwrap();
        }
        let overview = scan(parent.path(), Some(&sample.canonicalize().unwrap())).unwrap();
        assert_eq!(overview.items[0].path, "examples/other/AGENTS.md");
        assert!(!overview.items[0].sample);
        assert!(overview.items.last().unwrap().sample);
    }
}
