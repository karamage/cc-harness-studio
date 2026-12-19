//! Context Stack Simulator（コンテキスト積層シミュレータ）＆重複・矛盾ディテクタ。

use crate::i18n::{current_locale, tr};
use crate::ir::{
    ContextDuplicationReport, ContextLayer, ContextScope, ContextSimulationResult, HarnessGraph,
    SimulatedContextLayer, TransactionPlan,
};
use crate::sandbox::build_single_file_plan;
use crate::tokens::estimate_tokens;
use anyhow::{Result, bail};
use globset::Glob;
use std::collections::{BTreeSet, HashSet};
use std::path::Path;

/// 任意のファイルパス・タスク入力に対して、AIのコンテキストウィンドウへ
/// 実際に読み込まれる順序・レイヤー・トークン内訳をシミュレートする。
pub fn simulate_context_stack(
    graph: &HarnessGraph,
    target_path: &str,
    task_prompt: &str,
) -> ContextSimulationResult {
    let en = current_locale().is_en();
    let norm_target = target_path.replace('\\', "/").trim_start_matches("./").to_string();
    let mut layers = Vec::new();
    let mut seen_paths: HashSet<String> = HashSet::new();
    let mut order = 0usize;
    let mut warnings = Vec::new();

    // 1. 常時読込: ルート CLAUDE.md / AGENTS.md / GEMINI.md
    for ctx in graph
        .contexts
        .iter()
        .filter(|c| c.scope == ContextScope::GlobalRoot)
    {
        if seen_paths.insert(ctx.rel_path.clone()) {
            order += 1;
            layers.push(SimulatedContextLayer {
                order,
                phase: "Always-On Root".to_string(),
                label: ctx.name.clone(),
                rel_path: ctx.rel_path.clone(),
                tokens: ctx.own_tokens,
                reason: tr("リポジトリルート常時読込", "Always loaded at repository root")
                    .to_string(),
                exists: true,
            });
            // 再帰 @import 展開
            push_imports(graph, ctx, &mut layers, &mut seen_paths, &mut order, &mut warnings);
        }
    }

    // 2. 常時読込: 全スキルのフロントマター（Progressive Disclosure の常駐メタデータ）
    let skill_meta_tokens: usize = graph.skills.iter().map(|s| s.frontmatter_tokens).sum();
    if skill_meta_tokens > 0 {
        order += 1;
        layers.push(SimulatedContextLayer {
            order,
            phase: "Skill Index".to_string(),
            label: if en {
                format!("All skill trigger metadata ({} skills)", graph.skills.len())
            } else {
                format!("全スキル記述メタデータ ({}件)", graph.skills.len())
            },
            rel_path: ".claude/skills/*/SKILL.md (frontmatter)".to_string(),
            tokens: skill_meta_tokens,
            reason: tr(
                "発火判定のため常時プロンプトに注入",
                "Always injected into prompt for skill matching",
            )
            .to_string(),
            exists: true,
        });
    }

    // 3. 常時読込: MCP ツール定義オーバーヘッド
    let mcp_tokens: usize = graph.mcps.iter().map(|m| m.estimated_token_overhead).sum();
    if mcp_tokens > 0 {
        order += 1;
        layers.push(SimulatedContextLayer {
            order,
            phase: "MCP Schemas".to_string(),
            label: if en {
                format!("MCP server tool schemas ({} servers)", graph.mcps.len())
            } else {
                format!("MCP サーバーツール定義 ({}台)", graph.mcps.len())
            },
            rel_path: ".mcp.json".to_string(),
            tokens: mcp_tokens,
            reason: tr(
                "接続中 MCP サーバーのツールスキーマ常駐コスト",
                "Always-on tool schema overhead for connected MCP servers",
            )
            .to_string(),
            exists: true,
        });
    }

    // 4. パス連動読込: 対象ファイルの上位ディレクトリにある AGENTS.md / CLAUDE.md
    for ctx in graph
        .contexts
        .iter()
        .filter(|c| c.scope == ContextScope::DirectoryScoped)
    {
        let dir = crate::scan::logical_scope_dir(&ctx.rel_path).unwrap_or_default();
        if !dir.is_empty() && (norm_target.starts_with(&format!("{dir}/")) || norm_target == dir) {
            if seen_paths.insert(ctx.rel_path.clone()) {
                order += 1;
                layers.push(SimulatedContextLayer {
                    order,
                    phase: "Directory Scoped".to_string(),
                    label: ctx.name.clone(),
                    rel_path: ctx.rel_path.clone(),
                    tokens: ctx.own_tokens,
                    reason: if en {
                        format!("Auto-loaded because target is under `{dir}/`")
                    } else {
                        format!("対象パスが `{dir}/` 配下のため自動読込")
                    },
                    exists: true,
                });
                push_imports(graph, ctx, &mut layers, &mut seen_paths, &mut order, &mut warnings);
            }
        }
    }

    // 5. Glob ルール連動読込: `.claude/rules/*.md`
    for ctx in graph
        .contexts
        .iter()
        .filter(|c| c.scope == ContextScope::GlobRule)
    {
        let matched_pattern = if ctx.path_patterns.is_empty() {
            Some(tr("**/* (常時適用)", "**/* (always applied)").to_string())
        } else {
            ctx.path_patterns
                .iter()
                .find(|pat| glob_matches(pat, &norm_target))
                .cloned()
        };
        if let Some(pat) = matched_pattern {
            if seen_paths.insert(ctx.rel_path.clone()) {
                order += 1;
                layers.push(SimulatedContextLayer {
                    order,
                    phase: "Glob Rule".to_string(),
                    label: ctx.name.clone(),
                    rel_path: ctx.rel_path.clone(),
                    tokens: ctx.own_tokens,
                    reason: if en {
                        format!("Matched pattern `{pat}`")
                    } else {
                        format!("パターン `{pat}` に一致")
                    },
                    exists: true,
                });
                push_imports(graph, ctx, &mut layers, &mut seen_paths, &mut order, &mut warnings);
            }
        }
    }

    // 6. タスクプロンプトによりトリガーされる Skill 本文（Progressive Disclosure 段階展開）
    let mut triggered_skills = Vec::new();
    let task_lower = task_prompt.to_ascii_lowercase();
    if !task_lower.trim().is_empty() {
        let task_words: Vec<&str> = task_lower
            .split(|c: char| !c.is_alphanumeric() && c != '-' && c != '_')
            .filter(|w| w.len() >= 2)
            .collect();

        for skill in &graph.skills {
            let name_lower = skill.name.to_ascii_lowercase();
            let desc_lower = skill.description.to_ascii_lowercase();
            let direct_hit = task_lower.contains(&name_lower);
            let keyword_hits = task_words
                .iter()
                .filter(|w| desc_lower.contains(**w) || name_lower.contains(**w))
                .count();
            if direct_hit || keyword_hits >= 2 {
                triggered_skills.push(skill.name.clone());
                order += 1;
                layers.push(SimulatedContextLayer {
                    order,
                    phase: "Triggered Skill".to_string(),
                    label: format!("skill: {}", skill.name),
                    rel_path: skill.skill_md_path.clone(),
                    tokens: skill.body_tokens,
                    reason: if direct_hit {
                        tr(
                            "タスク記述内でスキル名が直接一致",
                            "Skill name directly matched in task prompt",
                        )
                        .to_string()
                    } else if en {
                        format!("Matched {keyword_hits} keywords in trigger description")
                    } else {
                        format!("発火条件 description と {keyword_hits} キーワード一致")
                    },
                    exists: true,
                });
            }
        }
    }

    let total_tokens: usize = layers.iter().map(|l| l.tokens).sum();
    if total_tokens > graph.token_budget {
        warnings.push(if en {
            format!(
                "Composed context exceeds recommended budget ({} tokens) by {} tokens",
                graph.token_budget,
                total_tokens - graph.token_budget
            )
        } else {
            format!(
                "合成コンテキストが推奨予算（{} tokens）を {} tokens 超過しています",
                graph.token_budget,
                total_tokens - graph.token_budget
            )
        });
    }

    ContextSimulationResult {
        target_path: norm_target,
        task_prompt: task_prompt.to_string(),
        total_tokens,
        token_budget: graph.token_budget,
        layers,
        triggered_skills,
        warnings,
    }
}

fn push_imports(
    graph: &HarnessGraph,
    ctx: &ContextLayer,
    layers: &mut Vec<SimulatedContextLayer>,
    seen: &mut HashSet<String>,
    order: &mut usize,
    warnings: &mut Vec<String>,
) {
    let en = current_locale().is_en();
    for imp in &ctx.imports {
        if !imp.exists {
            warnings.push(if en {
                format!(
                    "`@import` target `{}` in {} does not exist (broken link)",
                    imp.resolved_path, ctx.rel_path
                )
            } else {
                format!(
                    "{} 内の `@import` 先 `{}` が存在しません（リンク切れ）",
                    ctx.rel_path, imp.resolved_path
                )
            });
            *order += 1;
            layers.push(SimulatedContextLayer {
                order: *order,
                phase: "@import (Broken)".to_string(),
                label: imp.raw_ref.clone(),
                rel_path: imp.resolved_path.clone(),
                tokens: 0,
                reason: if en {
                    format!("Referenced from {} but file is missing", ctx.rel_path)
                } else {
                    format!("{} から参照されていますがファイル不在", ctx.rel_path)
                },
                exists: false,
            });
            continue;
        }
        if seen.insert(imp.resolved_path.clone()) {
            *order += 1;
            layers.push(SimulatedContextLayer {
                order: *order,
                phase: "@import Expansion".to_string(),
                label: imp.raw_ref.clone(),
                rel_path: imp.resolved_path.clone(),
                tokens: imp.tokens,
                reason: if en {
                    format!("@import expansion from {}", ctx.rel_path)
                } else {
                    format!("{} からの @import 展開", ctx.rel_path)
                },
                exists: true,
            });
            if let Some(child_ctx) = graph
                .contexts
                .iter()
                .find(|c| c.rel_path == imp.resolved_path)
            {
                push_imports(graph, child_ctx, layers, seen, order, warnings);
            }
        }
    }
}

fn glob_matches(pattern: &str, target: &str) -> bool {
    let clean = pattern.trim().trim_start_matches("./").trim_start_matches('/');
    if clean.is_empty() {
        return false;
    }
    if clean == "**" || clean == "**/*" || clean == "*" {
        return true;
    }
    if let Ok(glob) = Glob::new(clean) {
        if glob.compile_matcher().is_match(target) {
            return true;
        }
    }
    if let Ok(glob) = Glob::new(&format!("**/{clean}")) {
        if glob.compile_matcher().is_match(target) {
            return true;
        }
    }
    target.starts_with(clean.trim_end_matches('*'))
}

/// ルートの `AGENTS.md` と `CLAUDE.md` の重複率と差分を解析する。
pub fn analyze_context_duplication(contexts: &[ContextLayer]) -> Option<ContextDuplicationReport> {
    let agents = contexts.iter().find(|c| c.rel_path == "AGENTS.md")?;
    let claude = contexts.iter().find(|c| c.rel_path == "CLAUDE.md")?;

    let already_imports_agents = claude.content.contains("@AGENTS.md")
        || claude.imports.iter().any(|i| i.resolved_path == "AGENTS.md");

    let normalize_lines = |s: &str| -> BTreeSet<String> {
        s.lines()
            .map(|l| l.trim().to_string())
            .filter(|l| l.len() >= 8 && !l.starts_with("```"))
            .collect()
    };

    let a_lines = normalize_lines(&agents.content);
    let c_lines = normalize_lines(&claude.content);

    let duplicated: Vec<String> = a_lines.intersection(&c_lines).cloned().collect();
    let only_a: Vec<String> = a_lines.difference(&c_lines).cloned().collect();
    let only_c: Vec<String> = c_lines.difference(&a_lines).cloned().collect();

    let denom = a_lines.len().min(c_lines.len()).max(1);
    let overlap_ratio = duplicated.len() as f64 / denom as f64;

    Some(ContextDuplicationReport {
        agents_md_path: agents.rel_path.clone(),
        claude_md_path: claude.rel_path.clone(),
        overlap_ratio,
        duplicated_lines: duplicated,
        only_in_agents: only_a,
        only_in_claude: only_c,
        already_imports_agents,
    })
}

/// `CLAUDE.md` を `@AGENTS.md` インポート＋Claude Code固有差分のみへ統合するリファクタリング案を生成する。
pub fn build_consolidate_claude_md_plan(
    repo_root: &Path,
    graph: &HarnessGraph,
) -> Result<TransactionPlan> {
    let Some(dup) = &graph.duplication else {
        bail!(
            "{}",
            tr(
                "AGENTS.md と CLAUDE.md の両方が存在しません",
                "Both AGENTS.md and CLAUDE.md must exist to consolidate"
            )
        );
    };

    let mut new_claude = String::new();
    new_claude.push_str("# Claude Code Harness Entry\n\n");
    new_claude.push_str("@AGENTS.md\n\n");
    if !dup.only_in_claude.is_empty() {
        new_claude.push_str("## Claude Code Specific Notes\n\n");
        for line in &dup.only_in_claude {
            if line.starts_with('#') || line.starts_with('-') {
                new_claude.push_str(line);
            } else {
                new_claude.push_str(&format!("- {line}"));
            }
            new_claude.push('\n');
        }
    } else {
        new_claude.push_str(
            "<!-- 共通ルール・コマンドは AGENTS.md を正本として @AGENTS.md で読み込みます。Claude Code 固有の指示のみここに追記してください。 -->\n",
        );
    }

    let saved = graph
        .contexts
        .iter()
        .find(|c| c.rel_path == "CLAUDE.md")
        .map(|c| c.own_tokens.saturating_sub(estimate_tokens(&new_claude)))
        .unwrap_or(0);

    build_single_file_plan(
        repo_root,
        "CLAUDE.md",
        new_claude,
        if current_locale().is_en() {
            format!("Consolidate CLAUDE.md to @AGENTS.md import (saves ~{saved} tokens)")
        } else {
            format!("CLAUDE.md を @AGENTS.md 参照へ統合（約 {saved} tokens 削減）")
        },
    )
}
