//! 高速リポジトリスキャナ＆ Unified Harness Graph IR ビルダー。

use crate::frontmatter::parse_frontmatter;
use crate::ir::*;
use crate::lint::run_diagnostics;
use crate::rules::extract_soft_rules;
use crate::sandbox::{
    is_agent_definition_path, is_command_or_prompt_path, is_context_instruction_path,
    is_context_rule_path, path_has_dir_prefix,
};
use crate::simulator::analyze_context_duplication;
use crate::tokens::estimate_tokens;
use crate::workflow::parse_workflow_md;
use anyhow::{Context, Result};
use chrono::Utc;
use ignore::WalkBuilder;
use regex::Regex;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;
use std::process::Command;
use std::sync::OnceLock;

const DEFAULT_TOKEN_BUDGET: usize = 12_000;
/// 意図せず巨大なディレクトリを開いた場合でもメモリ・CPU 枯渇を防ぐための走査上限。
const MAX_WALK_DEPTH: usize = 24;
const MAX_DISCOVERED_FILES: usize = 100_000;

pub(crate) fn at_import_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    // `@docs/architecture.md` のような相対パス参照を検出（メールや @scope/pkg を除外）
    RE.get_or_init(|| {
        Regex::new(r"(?:^|[\s(])@([A-Za-z0-9._-]+(?:/[A-Za-z0-9._-]+)*\.(?:md|txt|yaml|yml|json))")
            .unwrap()
    })
}

fn md_link_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    // `[label](relative/path.md#anchor)` のような Markdown ローカル文書リンクを検出（画像リンク `![...]` は除外）
    RE.get_or_init(|| {
        Regex::new(
            r#"(?:^|[^!])\[[^\]]*\]\(\s*<?([^)\s>#?]+\.(?:md|markdown|mdc))(?:[?#][^)\s>]*)?>?(?:\s+["'][^"']*["'])?\s*\)"#,
        )
        .unwrap()
    })
}

/// `.gitignore` を尊重しつつ `.claude`, `.harness`, `.mcp.json`, `.github`, `.cursor` の隠しディレクトリは必ず辿る
pub(crate) fn repo_walker(root: &Path) -> ignore::Walk {
    WalkBuilder::new(root)
        .hidden(false)
        .max_depth(Some(MAX_WALK_DEPTH))
        .git_ignore(true)
        .git_global(false)
        .git_exclude(true)
        .filter_entry(|entry| {
            let name = entry.file_name().to_string_lossy();
            !matches!(
                name.as_ref(),
                ".git"
                    | "node_modules"
                    | "target"
                    | "dist"
                    | ".next"
                    | ".turbo"
                    | ".venv"
                    | "__pycache__"
                    | ".cache"
                    | "build"
                    | "out"
                    | "coverage"
                    | ".nuxt"
                    | ".svelte-kit"
                    | "Pods"
                    | "DerivedData"
                    | ".gradle"
            )
        })
        .build()
}

/// 指定リポジトリを走査し、Unified Harness Graph IR（`HarnessGraph`）を構築する。
pub fn scan_repository(repo_root: &Path) -> Result<HarnessGraph> {
    let canonical = repo_root
        .canonicalize()
        .with_context(|| format!("リポジトリが開けません: {}", repo_root.display()))?;
    let repo_name = canonical
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("repository")
        .to_string();

    let git_branch = detect_git_branch(&canonical);

    let mut contexts: Vec<ContextLayer> = Vec::new();
    let mut skills: Vec<SkillBundle> = Vec::new();
    let mut mcps: Vec<McpServer> = Vec::new();
    let mut agents: Vec<AgentRole> = Vec::new();
    let mut commands: Vec<CommandEntry> = Vec::new();
    let mut hooks: Vec<GuardrailHook> = Vec::new();
    let mut permissions = PermissionPolicy {
        source_path: ".claude/settings.json".to_string(),
        ..Default::default()
    };
    let mut workflows: Vec<LoopGraph> = Vec::new();
    let mut skill_dirs: HashSet<String> = HashSet::new();

    let walker = repo_walker(&canonical);

    let mut discovered_files: Vec<String> = Vec::new();
    for entry in walker.flatten() {
        if discovered_files.len() >= MAX_DISCOVERED_FILES {
            break;
        }
        let is_file = match entry.file_type() {
            Some(ft) if ft.is_file() => true,
            Some(ft) if ft.is_symlink() => entry
                .path()
                .canonicalize()
                .map(|p| p.is_file() && p.starts_with(&canonical))
                .unwrap_or(false),
            _ => false,
        };
        if !is_file {
            continue;
        }
        if let Ok(rel) = entry.path().strip_prefix(&canonical) {
            let rel_str = rel.to_string_lossy().replace('\\', "/");
            if rel_str.starts_with(".harness/.snapshots/") {
                continue;
            }
            discovered_files.push(rel_str);
        }
    }
    discovered_files.sort();

    // スキルディレクトリを先に検出
    for rel in &discovered_files {
        if rel.ends_with("/SKILL.md") || rel == "SKILL.md" {
            let dir = Path::new(rel)
                .parent()
                .map(|p| p.to_string_lossy().replace('\\', "/"))
                .unwrap_or_default();
            skill_dirs.insert(dir);
        }
    }

    // 1st pass: 各ファイル種別を解析
    for rel in &discovered_files {
        let full = canonical.join(rel);
        let file_name = Path::new(rel)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("");

        if file_name == "CLAUDE.local.md" {
            continue;
        }

        // Skill bundles（SKILL.md を優先判定）
        if file_name == "SKILL.md" {
            if let Ok(raw) = fs::read_to_string(&full) {
                skills.push(parse_skill_bundle(&canonical, rel, &raw, &discovered_files));
            }
            continue;
        }

        // Context layers（AGENTS / CLAUDE / GEMINI / Copilot instructions / 各ツール rules）
        if is_context_instruction_path(rel) || is_context_rule_path(rel) {
            if let Ok(raw) = fs::read_to_string(&full) {
                contexts.push(parse_context_layer(&canonical, rel, &raw));
            }
            continue;
        }

        // Agents（.claude/agents / .github/agents / .github/chatmodes / .cursor/agents 等）
        if is_agent_definition_path(rel) {
            if let Ok(raw) = fs::read_to_string(&full) {
                agents.push(parse_agent_role(rel, &raw));
            }
            continue;
        }

        // Commands / Prompts（.claude/commands / .github/prompts / .cursor/commands 等）
        if is_command_or_prompt_path(rel) {
            if let Ok(raw) = fs::read_to_string(&full) {
                commands.push(parse_command_entry(rel, &raw));
            }
            continue;
        }

        // Workflows
        if path_has_dir_prefix(rel, ".harness/workflows/") && rel.ends_with(".md") {
            if let Ok(raw) = fs::read_to_string(&full) {
                let mut wf = parse_workflow_md(rel, &raw);
                let cmd_candidate = format!(".claude/commands/run-{}.md", wf.name);
                if canonical.join(&cmd_candidate).is_file() {
                    wf.compiled_command_path = Some(cmd_candidate);
                }
                let gate_candidate = format!(".harness/scripts/run-{}-gate.sh", wf.name);
                if canonical.join(&gate_candidate).is_file() {
                    wf.compiled_gate_script_path = Some(gate_candidate);
                }
                workflows.push(wf);
            }
            continue;
        }

        // .claude/settings.json
        if rel == ".claude/settings.json" {
            if let Ok(raw) = fs::read_to_string(&full) {
                let (parsed_hooks, parsed_perms) = parse_settings_json(&canonical, rel, &raw);
                hooks.extend(parsed_hooks);
                permissions = parsed_perms;
            }
            continue;
        }

        // .mcp.json
        if rel == ".mcp.json" {
            if let Ok(Some(raw)) = crate::mcp::read_file(&canonical, crate::mcp::Client::Claude) {
                mcps.extend(parse_mcp_json(rel, &raw));
            }
            continue;
        }
    }

    // 複数ツール間で同名ファイルが存在する場合にノードIDの衝突を回避する
    dedup_skill_ids(&mut skills);
    dedup_agent_ids(&mut agents);
    dedup_command_ids(&mut commands);

    // 2nd pass: `@import` 先のドキュメント（例: docs/architecture.md）も ImportedDoc ContextLayer として登録
    let mut existing_ctx_paths: HashSet<String> =
        contexts.iter().map(|c| c.rel_path.clone()).collect();
    let mut import_queue: Vec<String> = contexts
        .iter()
        .flat_map(|c| c.imports.iter().filter(|i| i.exists).map(|i| i.resolved_path.clone()))
        .collect();
    while let Some(imp_path) = import_queue.pop() {
        if existing_ctx_paths.insert(imp_path.clone()) {
            let full = canonical.join(&imp_path);
            if let Ok(raw) = fs::read_to_string(&full) {
                let mut layer = parse_context_layer(&canonical, &imp_path, &raw);
                layer.scope = ContextScope::ImportedDoc;
                for nested in &layer.imports {
                    if nested.exists && !existing_ctx_paths.contains(&nested.resolved_path) {
                        import_queue.push(nested.resolved_path.clone());
                    }
                }
                contexts.push(layer);
            }
        }
    }

    // 2.5 pass: プライマリ Context 層から Markdown リンクで直接参照されている既存 .md 文書も ReferencedDoc として登録
    let mut non_context_paths: HashSet<String> = HashSet::new();
    for s in &skills {
        non_context_paths.insert(s.skill_md_path.clone());
    }
    for a in &agents {
        non_context_paths.insert(a.rel_path.clone());
    }
    for c in &commands {
        non_context_paths.insert(c.rel_path.clone());
    }
    for w in &workflows {
        non_context_paths.insert(w.rel_path.clone());
    }
    let linked_doc_paths: Vec<String> = contexts
        .iter()
        .filter(|c| {
            matches!(
                c.scope,
                ContextScope::GlobalRoot | ContextScope::DirectoryScoped | ContextScope::GlobRule
            )
        })
        .flat_map(|c| c.referenced_docs.iter().cloned())
        .collect();
    for ref_path in linked_doc_paths {
        if non_context_paths.contains(&ref_path) {
            continue;
        }
        if existing_ctx_paths.insert(ref_path.clone()) {
            let full = canonical.join(&ref_path);
            if let Ok(raw) = fs::read_to_string(&full) {
                let mut layer = parse_context_layer(&canonical, &ref_path, &raw);
                layer.scope = ContextScope::ReferencedDoc;
                layer.path_patterns.clear();
                contexts.push(layer);
            }
        }
    }

    // 再帰 @import トークン合算を計算
    let ctx_token_map: HashMap<String, (usize, Vec<ImportRef>)> = contexts
        .iter()
        .map(|c| (c.rel_path.clone(), (c.own_tokens, c.imports.clone())))
        .collect();
    for ctx in &mut contexts {
        let mut visited = HashSet::new();
        ctx.effective_tokens = compute_recursive_tokens(&ctx.rel_path, &ctx_token_map, &mut visited);
    }

    // スキル参照元の逆引きを構築
    let mut skill_refs: HashMap<String, Vec<String>> = HashMap::new();
    for ctx in &contexts {
        for skill in &skills {
            if text_mentions_name(&ctx.content, &skill.name) {
                skill_refs
                    .entry(skill.name.clone())
                    .or_default()
                    .push(ctx.id.clone());
            }
        }
    }
    for agent in &mut agents {
        for skill in &skills {
            if text_mentions_name(&agent.raw_content, &skill.name) {
                agent.referenced_skills.push(skill.name.clone());
                skill_refs
                    .entry(skill.name.clone())
                    .or_default()
                    .push(agent.id.clone());
            }
        }
        for ctx in &contexts {
            if agent.raw_content.contains(&ctx.rel_path) {
                agent.referenced_contexts.push(ctx.rel_path.clone());
            }
        }
    }
    for cmd in &mut commands {
        for skill in &skills {
            if text_mentions_name(&cmd.raw_content, &skill.name) {
                cmd.referenced_skills.push(skill.name.clone());
                skill_refs
                    .entry(skill.name.clone())
                    .or_default()
                    .push(cmd.id.clone());
            }
        }
        for agent in &agents {
            if text_mentions_name(&cmd.raw_content, &agent.name) {
                cmd.referenced_agents.push(agent.name.clone());
            }
        }
        for wf in &workflows {
            if text_mentions_name(&cmd.raw_content, &wf.name) || cmd.name == format!("run-{}", wf.name) {
                cmd.referenced_workflows.push(wf.name.clone());
            }
        }
    }
    for wf in &workflows {
        for node in &wf.nodes {
            if node.kind == LoopNodeKind::SkillInvoke {
                if let Some(target) = &node.target_ref {
                    skill_refs
                        .entry(target.clone())
                        .or_default()
                        .push(wf.id.clone());
                }
            }
        }
    }
    for skill in &mut skills {
        if let Some(mut refs) = skill_refs.remove(&skill.name) {
            refs.sort();
            refs.dedup();
            skill.referenced_by = refs;
        }
    }

    // プロジェクトスクリプト自動検出（package.json / Cargo.toml / Makefile）
    let detected_scripts = detect_project_scripts(&canonical);

    // Soft Rules 抽出 & 重複解析
    let soft_rules = extract_soft_rules(&canonical, &contexts, &hooks, &permissions);
    for ctx in &mut contexts {
        ctx.soft_rule_count = soft_rules
            .iter()
            .filter(|r| r.source_path == ctx.rel_path)
            .count();
    }
    let duplication = analyze_context_duplication(&contexts);

    // 常時読込トークン総量（ルートコンテキスト＋再帰import＋全スキルfrontmatter＋MCPスキーマ）
    let mut always_seen = HashSet::new();
    let mut always_on_tokens = 0usize;
    for ctx in contexts.iter().filter(|c| c.scope == ContextScope::GlobalRoot) {
        always_on_tokens += compute_recursive_tokens(&ctx.rel_path, &ctx_token_map, &mut always_seen);
    }
    always_on_tokens += skills.iter().map(|s| s.frontmatter_tokens).sum::<usize>();
    always_on_tokens += mcps.iter().map(|m| m.estimated_token_overhead).sum::<usize>();

    let mut graph = HarnessGraph {
        repo_root: canonical.to_string_lossy().to_string(),
        repo_name,
        git_branch,
        scanned_at: Utc::now().to_rfc3339(),
        always_on_tokens,
        token_budget: DEFAULT_TOKEN_BUDGET,
        contexts,
        skills,
        mcps,
        agents,
        commands,
        hooks,
        permissions,
        workflows,
        detected_scripts,
        topology_nodes: Vec::new(),
        topology_edges: Vec::new(),
        diagnostics: Vec::new(),
        soft_rules,
        duplication,
    };

    // 静的診断を実行
    graph.diagnostics = run_diagnostics(&graph);

    // Topology Canvas 用の統合ノード・型付きエッジを構築
    let (topo_nodes, topo_edges) = build_topology(&graph);
    graph.topology_nodes = topo_nodes;
    graph.topology_edges = topo_edges;

    Ok(graph)
}

fn parse_context_layer(repo_root: &Path, rel_path: &str, raw: &str) -> ContextLayer {
    let parsed = parse_frontmatter(raw);
    let scope = if is_context_rule_path(rel_path) {
        ContextScope::GlobRule
    } else if is_global_root_instruction(rel_path) {
        ContextScope::GlobalRoot
    } else {
        ContextScope::DirectoryScoped
    };

    let mut path_patterns = parsed.get_string_list("paths");
    if path_patterns.is_empty() {
        path_patterns = parsed.get_string_list("globs");
    }
    if path_patterns.is_empty() {
        path_patterns = parsed.get_string_list("applyTo");
    }
    if path_patterns.is_empty() {
        path_patterns = parsed.get_string_list("apply_to");
    }
    if path_patterns.is_empty() {
        if scope == ContextScope::DirectoryScoped {
            if let Some(dir) = logical_scope_dir(rel_path) {
                path_patterns.push(format!("{dir}/**"));
            }
        } else if scope == ContextScope::GlobalRoot {
            path_patterns.push("**/*".to_string());
        }
    }

    let own_tokens = estimate_tokens(raw);
    let imports = extract_imports(repo_root, rel_path, raw);
    let referenced_docs = extract_markdown_doc_links(repo_root, rel_path, raw);
    let extracted_commands = extract_shell_commands(raw);
    let summary = parsed
        .get_str("description")
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| {
            parsed
                .body
                .lines()
                .map(str::trim)
                .find(|l| !l.is_empty() && !l.starts_with('#') && !l.starts_with("```"))
                .unwrap_or("")
                .to_string()
        })
        .chars()
        .take(120)
        .collect();

    let name = if scope == ContextScope::DirectoryScoped {
        rel_path.to_string()
    } else {
        Path::new(rel_path)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or(rel_path)
            .to_string()
    };

    ContextLayer {
        id: format!("ctx:{rel_path}"),
        name,
        rel_path: rel_path.to_string(),
        scope,
        path_patterns,
        own_tokens,
        effective_tokens: own_tokens,
        imports,
        referenced_docs,
        extracted_commands,
        soft_rule_count: 0,
        summary,
        content: raw.to_string(),
    }
}

fn is_global_root_instruction(rel_path: &str) -> bool {
    !rel_path.contains('/')
        || matches!(
            rel_path,
            ".github/copilot-instructions.md"
                | ".claude/CLAUDE.md"
                | ".gemini/GEMINI.md"
                | ".codex/AGENTS.md"
                | ".codex/AGENTS.override.md"
        )
}

/// `packages/web/.github/copilot-instructions.md` 等の場合、隠しツールディレクトリを除いた親ディレクトリを返す。
pub(crate) fn logical_scope_dir(rel_path: &str) -> Option<String> {
    let parent = Path::new(rel_path)
        .parent()
        .map(|p| p.to_string_lossy().replace('\\', "/"))
        .unwrap_or_default();
    if parent.is_empty() {
        return None;
    }
    for tool_dir in ["/.github", "/.claude", "/.gemini", "/.codex"] {
        if let Some(stripped) = parent.strip_suffix(tool_dir) {
            return if stripped.is_empty() {
                None
            } else {
                Some(stripped.to_string())
            };
        }
    }
    Some(parent)
}

/// Markdown リンク `[label](relative/path.md)` からリポジトリ内に実在するローカル文書パスを抽出する。
fn extract_markdown_doc_links(repo_root: &Path, from_rel: &str, raw: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let parent_dir = Path::new(from_rel).parent().unwrap_or_else(|| Path::new(""));
    let mut in_fence = false;

    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            in_fence = !in_fence;
            continue;
        }
        if in_fence {
            continue;
        }
        for cap in md_link_re().captures_iter(line) {
            let target = cap[1].trim();
            if target.is_empty()
                || target.starts_with("//")
                || target.contains("://")
                || target.starts_with("mailto:")
            {
                continue;
            }
            let resolved_rel = if let Some(root_rel) = target.strip_prefix('/') {
                resolve_local_doc_path(repo_root, &repo_root.join(root_rel))
            } else {
                resolve_local_doc_path(repo_root, &repo_root.join(parent_dir).join(target))
                    .or_else(|| {
                        if target.starts_with("./") || target.starts_with("../") {
                            None
                        } else {
                            resolve_local_doc_path(repo_root, &repo_root.join(target))
                        }
                    })
            };
            if let Some(rel) = resolved_rel {
                let fname = Path::new(&rel)
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("");
                if rel != from_rel
                    && fname != "CLAUDE.local.md"
                    && !rel.starts_with(".harness/.snapshots/")
                    && seen.insert(rel.clone())
                {
                    out.push(rel);
                }
            }
        }
    }
    out
}

fn resolve_local_doc_path(repo_root: &Path, candidate: &Path) -> Option<String> {
    let canonical = candidate.canonicalize().ok()?;
    if !canonical.is_file() || !canonical.starts_with(repo_root) {
        return None;
    }
    canonical
        .strip_prefix(repo_root)
        .ok()
        .map(|p| p.to_string_lossy().replace('\\', "/"))
}

/// `dir` から見た `rel` を、`.` と `..` を畳んだリポジトリ相対パスにする。リポジトリの外へ出るなら `None`。
pub(crate) fn join_rel(dir: &str, rel: &str) -> Option<String> {
    let mut out: Vec<&str> = dir.split('/').filter(|s| !s.is_empty()).collect();
    for seg in rel.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                out.pop()?;
            }
            _ => out.push(seg),
        }
    }
    Some(out.join("/"))
}

fn dedup_skill_ids(skills: &mut [SkillBundle]) {
    let mut seen = HashSet::new();
    for s in skills {
        if !seen.insert(s.id.clone()) {
            s.id = format!("skill:{}", s.skill_md_path);
            seen.insert(s.id.clone());
        }
    }
}

fn dedup_agent_ids(agents: &mut [AgentRole]) {
    let mut seen = HashSet::new();
    for a in agents {
        if !seen.insert(a.id.clone()) {
            a.id = format!("agent:{}", a.rel_path);
            seen.insert(a.id.clone());
        }
    }
}

fn dedup_command_ids(commands: &mut [CommandEntry]) {
    let mut seen = HashSet::new();
    for c in commands {
        if !seen.insert(c.id.clone()) {
            c.id = format!("cmd:{}", c.rel_path);
            seen.insert(c.id.clone());
        }
    }
}

fn extract_imports(repo_root: &Path, from_rel: &str, raw: &str) -> Vec<ImportRef> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let parent_dir = Path::new(from_rel).parent().unwrap_or_else(|| Path::new(""));

    let references = raw.lines().enumerate().flat_map(|(i, line)| {
        at_import_re().captures_iter(line).map(move |cap| (i + 1, cap))
    });
    for (line, cap) in references {
        let raw_path = cap[1].trim();
        let raw_ref = format!("@{raw_path}");
        if !seen.insert(raw_ref.clone()) {
            continue;
        }
        // ルート相対優先、なければ親ディレクトリ相対で解決
        let root_cand = repo_root.join(raw_path);
        let rel_cand = repo_root.join(parent_dir).join(raw_path);
        let (resolved_path, exists, tokens) = if root_cand.is_file() {
            let t = fs::read_to_string(&root_cand)
                .map(|s| estimate_tokens(&s))
                .unwrap_or(0);
            (raw_path.to_string(), true, t)
        } else if rel_cand.is_file() {
            let joined = parent_dir.join(raw_path).to_string_lossy().replace('\\', "/");
            let rel_norm = join_rel("", &joined).unwrap_or(joined);
            let t = fs::read_to_string(&rel_cand)
                .map(|s| estimate_tokens(&s))
                .unwrap_or(0);
            (rel_norm, true, t)
        } else {
            (raw_path.to_string(), false, 0)
        };
        out.push(ImportRef {
            line,
            raw_ref,
            resolved_path,
            exists,
            tokens,
        });
    }
    out
}

fn compute_recursive_tokens(
    path: &str,
    map: &HashMap<String, (usize, Vec<ImportRef>)>,
    visited: &mut HashSet<String>,
) -> usize {
    if !visited.insert(path.to_string()) {
        return 0;
    }
    let Some((own, imports)) = map.get(path) else {
        return 0;
    };
    let mut total = *own;
    for imp in imports {
        if imp.exists {
            if map.contains_key(&imp.resolved_path) {
                total += compute_recursive_tokens(&imp.resolved_path, map, visited);
            } else if visited.insert(imp.resolved_path.clone()) {
                total += imp.tokens;
            }
        }
    }
    total
}

fn parse_skill_bundle(
    repo_root: &Path,
    rel_path: &str,
    raw: &str,
    all_files: &[String],
) -> SkillBundle {
    let parsed = parse_frontmatter(raw);
    let dir_path = Path::new(rel_path)
        .parent()
        .map(|p| p.to_string_lossy().replace('\\', "/"))
        .unwrap_or_default();
    let dir_name = Path::new(&dir_path)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("skill")
        .to_string();

    let name = parsed.get_str("name").unwrap_or(dir_name);
    let description = parsed.get_str("description").unwrap_or_default();
    let allowed_tools = {
        let mut t = parsed.get_string_list("allowed-tools");
        if t.is_empty() {
            t = parsed.get_string_list("allowed_tools");
        }
        t
    };

    let auto_invocation_disabled = parsed
        .get_str("disable-model-invocation")
        .is_some_and(|v| v.trim().eq_ignore_ascii_case("true"));

    let frontmatter_tokens = estimate_tokens(parsed.raw_frontmatter.as_deref().unwrap_or(&description));
    let body_tokens = estimate_tokens(&parsed.body);

    let mut scripts = Vec::new();
    let mut references = Vec::new();
    let mut examples = Vec::new();

    let prefix = if dir_path.is_empty() {
        String::new()
    } else {
        format!("{dir_path}/")
    };

    for file_rel in all_files {
        if file_rel == rel_path || !file_rel.starts_with(&prefix) {
            continue;
        }
        let sub = &file_rel[prefix.len()..];
        let kind = if sub.starts_with("scripts/") {
            Some(BundledFileKind::Script)
        } else if sub.starts_with("references/") {
            Some(BundledFileKind::Reference)
        } else if sub.starts_with("examples/") {
            Some(BundledFileKind::Example)
        } else {
            None
        };
        if let Some(kind) = kind {
            let full = repo_root.join(file_rel);
            let content = fs::read_to_string(&full).unwrap_or_default();
            let size_bytes = content.len();
            let tokens = estimate_tokens(&content);
            let executable = is_file_executable(&full);
            let language = detect_language(file_rel);
            let file_name = Path::new(file_rel)
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or(sub)
                .to_string();
            let bf = BundledFile {
                rel_path: file_rel.clone(),
                name: file_name,
                kind,
                language,
                executable,
                size_bytes,
                tokens,
                content,
            };
            match kind {
                BundledFileKind::Script => scripts.push(bf),
                BundledFileKind::Reference => references.push(bf),
                BundledFileKind::Example => examples.push(bf),
            }
        }
    }

    SkillBundle {
        id: format!("skill:{name}"),
        name,
        dir_path,
        skill_md_path: rel_path.to_string(),
        description,
        allowed_tools,
        body: parsed.body,
        raw_content: raw.to_string(),
        frontmatter_tokens,
        body_tokens,
        scripts,
        references,
        examples,
        referenced_by: Vec::new(),
        auto_invocation_disabled,
    }
}

fn parse_agent_role(rel_path: &str, raw: &str) -> AgentRole {
    let parsed = parse_frontmatter(raw);
    let stem = Path::new(rel_path)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("agent");
    let fallback_name = stem
        .strip_suffix(".agent")
        .or_else(|| stem.strip_suffix(".chatmode"))
        .unwrap_or(stem)
        .to_string();
    let name = parsed.get_str("name").unwrap_or(fallback_name);
    let description = parsed.get_str("description").unwrap_or_default();
    let model = parsed.get_str("model").unwrap_or_else(|| "inherit".to_string());
    let tools_list = parsed.get_string_list("tools");
    let disallowed_tools = parsed.get_string_list("disallowedTools");
    let tools = if parsed.fields.contains_key("tools") {
        Some(tools_list.clone())
    } else {
        None
    };

    let permission_matrix = build_permission_matrix(tools.as_deref());
    let handoff_schema = extract_section(&parsed.body, "Handoff");

    AgentRole {
        id: format!("agent:{name}"),
        name,
        rel_path: rel_path.to_string(),
        description,
        model,
        tools,
        disallowed_tools,
        permission_matrix,
        referenced_skills: Vec::new(),
        referenced_contexts: Vec::new(),
        handoff_schema,
        body: parsed.body,
        raw_content: raw.to_string(),
        tokens: estimate_tokens(raw),
    }
}

fn build_permission_matrix(tools: Option<&[String]>) -> ToolPermissionMatrix {
    let Some(list) = tools else {
        return ToolPermissionMatrix {
            read: true,
            grep: true,
            glob: true,
            edit: true,
            write: true,
            bash: true,
            bash_scope: None,
            mcp_tools: vec![],
            unrestricted: true,
        };
    };

    let mut m = ToolPermissionMatrix::default();
    for t in list {
        let trim = t.trim();
        let lower = trim.to_ascii_lowercase();
        if trim == "Read" || matches!(lower.as_str(), "read" | "read_file" | "readfile") {
            m.read = true;
        } else if trim == "Grep" || matches!(lower.as_str(), "grep" | "search" | "codebase") {
            m.grep = true;
        } else if trim == "Glob" || matches!(lower.as_str(), "glob" | "findfiles") {
            m.glob = true;
        } else if trim == "Edit"
            || trim == "MultiEdit"
            || matches!(lower.as_str(), "edit" | "editfiles" | "edit_file")
        {
            m.edit = true;
        } else if trim == "Write" || matches!(lower.as_str(), "write" | "createfile" | "write_file")
        {
            m.write = true;
        } else if trim == "Bash"
            || matches!(lower.as_str(), "bash" | "terminal" | "runinterminal" | "run_command")
        {
            m.bash = true;
        } else if let Some(inner) = trim.strip_prefix("Bash(").and_then(|s| s.strip_suffix(')')) {
            m.bash = true;
            m.bash_scope = Some(inner.to_string());
        } else if trim.starts_with("mcp__") {
            m.mcp_tools.push(trim.to_string());
        }
    }
    m
}

fn parse_command_entry(rel_path: &str, raw: &str) -> CommandEntry {
    let parsed = parse_frontmatter(raw);
    let stem = Path::new(rel_path)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("command");
    let name = stem.strip_suffix(".prompt").unwrap_or(stem).to_string();
    let description = parsed.get_str("description").unwrap_or_else(|| {
        parsed
            .body
            .lines()
            .map(str::trim)
            .find(|l| !l.is_empty() && !l.starts_with('#'))
            .unwrap_or("")
            .to_string()
    });
    let argument_hint = parsed.get_str("argument-hint");

    CommandEntry {
        id: format!("cmd:{name}"),
        slash: format!("/{name}"),
        name,
        rel_path: rel_path.to_string(),
        description,
        argument_hint,
        referenced_skills: Vec::new(),
        referenced_agents: Vec::new(),
        referenced_workflows: Vec::new(),
        body: parsed.body,
        raw_content: raw.to_string(),
        tokens: estimate_tokens(raw),
    }
}

fn parse_settings_json(
    repo_root: &Path,
    rel_path: &str,
    raw: &str,
) -> (Vec<GuardrailHook>, PermissionPolicy) {
    let mut hooks = Vec::new();
    let mut perms = PermissionPolicy {
        source_path: rel_path.to_string(),
        ..Default::default()
    };

    let Ok(val) = serde_json::from_str::<serde_json::Value>(raw) else {
        return (hooks, perms);
    };

    if let Some(p) = val.get("permissions").and_then(|v| v.as_object()) {
        for (key, target) in [
            ("allow", &mut perms.allow),
            ("deny", &mut perms.deny),
            ("ask", &mut perms.ask),
        ] {
            if let Some(arr) = p.get(key).and_then(|v| v.as_array()) {
                *target = arr
                    .iter()
                    .filter_map(|v| v.as_str().map(String::from))
                    .collect();
            }
        }
    }

    if let Some(h_obj) = val.get("hooks").and_then(|v| v.as_object()) {
        for (stage_name, stage_val) in h_obj {
            let Some(stage) = HookStage::from_str(stage_name) else {
                continue;
            };
            let Some(entries) = stage_val.as_array() else {
                continue;
            };
            let mut idx = 0usize;
            for entry in entries {
                let matcher = entry
                    .get("matcher")
                    .and_then(|v| v.as_str())
                    .unwrap_or("*")
                    .to_string();
                let inner_hooks = entry
                    .get("hooks")
                    .and_then(|v| v.as_array())
                    .cloned()
                    .unwrap_or_default();
                for inner in inner_hooks {
                    let action_type = inner
                        .get("type")
                        .and_then(|v| v.as_str())
                        .unwrap_or("command")
                        .to_string();
                    let command = inner
                        .get("command")
                        .or_else(|| inner.get("prompt"))
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string();
                    let timeout_secs = inner.get("timeout").and_then(|v| v.as_u64());
                    let script_path = extract_hook_script_path(&command);
                    let (script_exists, script_executable) = match &script_path {
                        Some(sp) => {
                            let full = repo_root.join(sp);
                            let ex = full.is_file();
                            let exec = if ex { Some(is_file_executable(&full)) } else { None };
                            (Some(ex), exec)
                        }
                        None => (None, None),
                    };
                    let mut issues = Vec::new();
                    if command.contains("$CLAUDE_FILE_PATHS") || command.contains("${CLAUDE_FILE_PATHS}") {
                        issues.push(
                            crate::i18n::tr(
                                "未定義変数 $CLAUDE_FILE_PATHS を参照しています（stdin JSON を読む必要があります）",
                                "References undefined $CLAUDE_FILE_PATHS (must read stdin JSON)",
                            )
                            .into(),
                        );
                    }
                    if script_exists == Some(false) {
                        issues.push(
                            crate::i18n::tr(
                                "参照先スクリプトが存在しません",
                                "Referenced script file does not exist",
                            )
                            .into(),
                        );
                    }
                    hooks.push(GuardrailHook {
                        id: format!("hook:{}:{idx}", stage.as_str()),
                        stage,
                        index: idx,
                        matcher: matcher.clone(),
                        action_type,
                        command,
                        script_path,
                        script_exists,
                        script_executable,
                        timeout_secs,
                        source_path: rel_path.to_string(),
                        issues,
                    });
                    idx += 1;
                }
            }
        }
    }

    (hooks, perms)
}

fn extract_hook_script_path(cmd: &str) -> Option<String> {
    for tok in cmd.split_whitespace() {
        let clean = tok.trim_matches('"').trim_matches('\'').trim_start_matches("./");
        if (clean.starts_with(".harness/") || clean.starts_with(".claude/") || clean.starts_with("scripts/"))
            && (clean.ends_with(".sh") || clean.ends_with(".py") || clean.ends_with(".ts") || clean.ends_with(".js"))
        {
            return Some(clean.to_string());
        }
    }
    None
}

fn parse_mcp_json(rel_path: &str, raw: &str) -> Vec<McpServer> {
    let mut out = Vec::new();
    let Ok(val) = serde_json::from_str::<serde_json::Value>(raw) else {
        return out;
    };
    let Some(servers) = val.get("mcpServers").and_then(|v| v.as_object()) else {
        return out;
    };
    for (name, cfg) in servers {
        let portable = crate::mcp::portable_claude_entry(name, cfg);
        let (transport, command_or_url) = if let Some(url) = cfg.get("url").and_then(|v| v.as_str()) {
            ("http/sse".to_string(), url.to_string())
        } else {
            (
                "stdio".to_string(),
                cfg.get("command")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
            )
        };
        let args = cfg
            .get("args")
            .and_then(|v| v.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|v| v.as_str().map(String::from))
                    .collect()
            })
            .unwrap_or_default();
        let env_keys = cfg
            .get("env")
            .and_then(|v| v.as_object())
            .map(|m| m.keys().cloned().collect())
            .unwrap_or_default();

        // 一般的な MCP サーバー1台あたり約 450 tokens のツールスキーマ常駐コストとして推定
        out.push(McpServer {
            id: format!("mcp:{name}"),
            name: name.clone(),
            source_path: rel_path.to_string(),
            transport,
            command_or_url: if portable { command_or_url } else { "[…]".into() },
            args: if portable { args } else { vec![] },
            env_keys,
            estimated_token_overhead: 450,
        });
    }
    out
}

fn detect_project_scripts(repo_root: &Path) -> Vec<DetectedScript> {
    let mut scripts = Vec::new();

    // package.json
    let pkg_path = repo_root.join("package.json");
    if let Ok(raw) = fs::read_to_string(&pkg_path) {
        if let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) {
            if let Some(map) = val.get("scripts").and_then(|v| v.as_object()) {
                let runner = if repo_root.join("pnpm-lock.yaml").exists()
                    || raw.contains("pnpm")
                    || val.get("workspaces").is_some()
                {
                    "pnpm"
                } else {
                    "npm run"
                };
                for (name, _) in map {
                    let cat = if name.contains("test") {
                        "test"
                    } else if name.contains("lint") || name.contains("type") || name.contains("check") {
                        "lint"
                    } else if name.contains("build") {
                        "build"
                    } else if name.contains("db") || name.contains("migrate") {
                        "database"
                    } else {
                        "script"
                    };
                    scripts.push(DetectedScript {
                        name: name.clone(),
                        command: format!("{runner} {name}"),
                        source: "package.json".to_string(),
                        category: cat.to_string(),
                    });
                }
            }
        }
    }

    // Cargo.toml
    if repo_root.join("Cargo.toml").is_file() {
        scripts.push(DetectedScript {
            name: "cargo test".into(),
            command: "cargo test --workspace".into(),
            source: "Cargo.toml".into(),
            category: "test".into(),
        });
        scripts.push(DetectedScript {
            name: "cargo clippy".into(),
            command: "cargo clippy --workspace --all-targets".into(),
            source: "Cargo.toml".into(),
            category: "lint".into(),
        });
    }

    scripts
}

/// 統合 Topology Canvas のノード群と型付きエッジ群を生成する。
fn build_topology(graph: &HarnessGraph) -> (Vec<TopologyNode>, Vec<TopologyEdge>) {
    let mut nodes: Vec<TopologyNode> = Vec::new();
    let mut edges: Vec<TopologyEdge> = Vec::new();

    // 各ノードの最高診断重要度マップ
    let mut severity_by_node: HashMap<&str, DiagnosticSeverity> = HashMap::new();
    for d in &graph.diagnostics {
        if let Some(nid) = &d.target_node_id {
            severity_by_node
                .entry(nid.as_str())
                .and_modify(|cur| {
                    if d.severity < *cur {
                        *cur = d.severity;
                    }
                })
                .or_insert(d.severity);
        }
    }

    // Lane 1: Context Hierarchy
    let ctx_path_set: HashSet<&str> = graph.contexts.iter().map(|c| c.rel_path.as_str()).collect();
    for ctx in &graph.contexts {
        let scope_label = match ctx.scope {
            ContextScope::GlobalRoot => "Root",
            ContextScope::DirectoryScoped => "Dir",
            ContextScope::GlobRule => {
                if ctx.rel_path.ends_with(".instructions.md")
                    || path_has_dir_prefix(&ctx.rel_path, ".github/instructions/")
                {
                    "Instruction"
                } else {
                    "Rule"
                }
            }
            ContextScope::ImportedDoc => "@import",
            ContextScope::ReferencedDoc => "Ref",
        };
        let mut badges = vec![
            NodeBadge {
                text: scope_label.into(),
                tone: "sky".into(),
            },
            NodeBadge {
                text: format!("{} tok", ctx.effective_tokens),
                tone: "neutral".into(),
            },
        ];
        if ctx.soft_rule_count > 0 {
            badges.push(NodeBadge {
                text: format!("{} rules", ctx.soft_rule_count),
                tone: "amber".into(),
            });
        }
        nodes.push(TopologyNode {
            id: ctx.id.clone(),
            label: ctx.name.clone(),
            subtitle: ctx.rel_path.clone(),
            lane: TopologyLane::ContextHierarchy,
            entity_kind: "context".into(),
            rel_path: Some(ctx.rel_path.clone()),
            tokens: Some(ctx.effective_tokens),
            badges,
            diagnostic_severity: severity_by_node.get(ctx.id.as_str()).copied(),
        });

        let mut imported_targets: HashSet<&str> = HashSet::new();
        for imp in &ctx.imports {
            imported_targets.insert(imp.resolved_path.as_str());
            let target_id = format!("ctx:{}", imp.resolved_path);
            if !imp.exists {
                // リンク切れノードを可視化（キャンバス上で赤く浮き上がる）
                if !nodes.iter().any(|n| n.id == target_id) {
                    nodes.push(TopologyNode {
                        id: target_id.clone(),
                        label: imp.raw_ref.clone(),
                        subtitle: format!(
                            "{} ({})",
                            imp.resolved_path,
                            crate::i18n::tr("不在", "missing")
                        ),
                        lane: TopologyLane::ContextHierarchy,
                        entity_kind: "broken_import".into(),
                        rel_path: Some(imp.resolved_path.clone()),
                        tokens: Some(0),
                        badges: vec![NodeBadge {
                            text: "Broken".into(),
                            tone: "rose".into(),
                        }],
                        diagnostic_severity: Some(DiagnosticSeverity::Blocker),
                    });
                }
            }
            edges.push(TopologyEdge {
                id: format!("edge-imp-{}-{}", ctx.id, target_id),
                source: ctx.id.clone(),
                target: target_id,
                kind: TopologyEdgeKind::Imports,
                label: "@import".into(),
                broken: !imp.exists,
            });
        }

        for ref_path in &ctx.referenced_docs {
            if imported_targets.contains(ref_path.as_str()) || !ctx_path_set.contains(ref_path.as_str()) {
                continue;
            }
            let target_id = format!("ctx:{ref_path}");
            edges.push(TopologyEdge {
                id: format!("edge-ref-{}-{}", ctx.id, target_id),
                source: ctx.id.clone(),
                target: target_id,
                kind: TopologyEdgeKind::ContextRef,
                label: "ref".into(),
                broken: false,
            });
        }
    }

    // Lane 2: Entrypoints (Commands / Prompts)
    for cmd in &graph.commands {
        let badge_label = if cmd.rel_path.ends_with(".prompt.md")
            || path_has_dir_prefix(&cmd.rel_path, ".github/prompts/")
            || path_has_dir_prefix(&cmd.rel_path, ".codex/prompts/")
        {
            "Prompt"
        } else {
            "Command"
        };
        nodes.push(TopologyNode {
            id: cmd.id.clone(),
            label: cmd.slash.clone(),
            subtitle: truncate(&cmd.description, 46),
            lane: TopologyLane::Entrypoints,
            entity_kind: "command".into(),
            rel_path: Some(cmd.rel_path.clone()),
            tokens: Some(cmd.tokens),
            badges: vec![NodeBadge {
                text: badge_label.into(),
                tone: "indigo".into(),
            }],
            diagnostic_severity: severity_by_node.get(cmd.id.as_str()).copied(),
        });

        for wf_name in &cmd.referenced_workflows {
            edges.push(TopologyEdge {
                id: format!("edge-cmd-wf-{}-{wf_name}", cmd.id),
                source: cmd.id.clone(),
                target: format!("wf:{wf_name}"),
                kind: TopologyEdgeKind::TriggersWorkflow,
                label: "runs".into(),
                broken: false,
            });
        }
        for sk in &cmd.referenced_skills {
            edges.push(TopologyEdge {
                id: format!("edge-cmd-sk-{}-{sk}", cmd.id),
                source: cmd.id.clone(),
                target: format!("skill:{sk}"),
                kind: TopologyEdgeKind::InvokesSkill,
                label: "skill".into(),
                broken: false,
            });
        }
        for ag in &cmd.referenced_agents {
            edges.push(TopologyEdge {
                id: format!("edge-cmd-ag-{}-{ag}", cmd.id),
                source: cmd.id.clone(),
                target: format!("agent:{ag}"),
                kind: TopologyEdgeKind::DelegatesAgent,
                label: "delegate".into(),
                broken: false,
            });
        }
    }

    // Lane 3: Agents & Workflows
    for wf in &graph.workflows {
        let mut badges = vec![
            NodeBadge {
                text: format!("{} steps", wf.nodes.len()),
                tone: "amber".into(),
            },
        ];
        if !wf.loop_frames.is_empty() {
            badges.push(NodeBadge {
                text: format!("{} loop", wf.loop_frames.len()),
                tone: "emerald".into(),
            });
        }
        if wf.compiled_command_path.is_some() {
            badges.push(NodeBadge {
                text: "Compiled".into(),
                tone: "indigo".into(),
            });
        }
        nodes.push(TopologyNode {
            id: wf.id.clone(),
            label: wf.name.clone(),
            subtitle: truncate(&wf.description, 48),
            lane: TopologyLane::AgentsAndWorkflows,
            entity_kind: "workflow".into(),
            rel_path: Some(wf.rel_path.clone()),
            tokens: None,
            badges,
            diagnostic_severity: severity_by_node.get(wf.id.as_str()).copied(),
        });

        for n in &wf.nodes {
            if n.kind == LoopNodeKind::SkillInvoke {
                if let Some(target) = &n.target_ref {
                    let exists = graph.skills.iter().any(|s| s.name == *target);
                    edges.push(TopologyEdge {
                        id: format!("edge-wf-sk-{}-{target}", wf.id),
                        source: wf.id.clone(),
                        target: format!("skill:{target}"),
                        kind: TopologyEdgeKind::InvokesSkill,
                        label: "skill".into(),
                        broken: !exists,
                    });
                }
            }
            if matches!(n.kind, LoopNodeKind::AgentDelegate | LoopNodeKind::CriticGate) {
                if let Some(target) = &n.target_ref {
                    let exists = graph.agents.iter().any(|a| a.name == *target);
                    edges.push(TopologyEdge {
                        id: format!("edge-wf-ag-{}-{target}", wf.id),
                        source: wf.id.clone(),
                        target: format!("agent:{target}"),
                        kind: TopologyEdgeKind::DelegatesAgent,
                        label: "delegate".into(),
                        broken: !exists,
                    });
                }
            }
        }
    }

    for agent in &graph.agents {
        let perm_badge = if agent.permission_matrix.unrestricted {
            NodeBadge {
                text: "All Tools!".into(),
                tone: "rose".into(),
            }
        } else if !agent.permission_matrix.edit && !agent.permission_matrix.write && !agent.permission_matrix.bash {
            NodeBadge {
                text: "Read-Only".into(),
                tone: "emerald".into(),
            }
        } else {
            NodeBadge {
                text: "Scoped".into(),
                tone: "violet".into(),
            }
        };
        nodes.push(TopologyNode {
            id: agent.id.clone(),
            label: agent.name.clone(),
            subtitle: format!("model: {} · {}", agent.model, truncate(&agent.description, 32)),
            lane: TopologyLane::AgentsAndWorkflows,
            entity_kind: "agent".into(),
            rel_path: Some(agent.rel_path.clone()),
            tokens: Some(agent.tokens),
            badges: vec![perm_badge],
            diagnostic_severity: severity_by_node.get(agent.id.as_str()).copied(),
        });

        for sk in &agent.referenced_skills {
            edges.push(TopologyEdge {
                id: format!("edge-ag-sk-{}-{sk}", agent.id),
                source: agent.id.clone(),
                target: format!("skill:{sk}"),
                kind: TopologyEdgeKind::InvokesSkill,
                label: "uses".into(),
                broken: false,
            });
        }
        for ref_ctx in &agent.referenced_contexts {
            if ctx_path_set.contains(ref_ctx.as_str()) {
                edges.push(TopologyEdge {
                    id: format!("edge-ag-ctx-{}-{ref_ctx}", agent.id),
                    source: agent.id.clone(),
                    target: format!("ctx:{ref_ctx}"),
                    kind: TopologyEdgeKind::ContextRef,
                    label: "ref".into(),
                    broken: false,
                });
            }
        }
        for mcp_tool in &agent.permission_matrix.mcp_tools {
            if let Some(mcp_name) = mcp_tool.strip_prefix("mcp__").and_then(|s| s.split("__").next()) {
                if graph.mcps.iter().any(|m| m.name == mcp_name) {
                    edges.push(TopologyEdge {
                        id: format!("edge-ag-mcp-{}-{mcp_name}", agent.id),
                        source: agent.id.clone(),
                        target: format!("mcp:{mcp_name}"),
                        kind: TopologyEdgeKind::UsesMcp,
                        label: "MCP".into(),
                        broken: false,
                    });
                }
            }
        }
    }

    // Lane 4: Skill & Script Bundles
    for skill in &graph.skills {
        let mut badges = vec![NodeBadge {
            text: format!("{} tok", skill.body_tokens),
            tone: "neutral".into(),
        }];
        if !skill.scripts.is_empty() {
            badges.push(NodeBadge {
                text: format!("{} scripts", skill.scripts.len()),
                tone: "emerald".into(),
            });
        }
        if skill.is_orphan() {
            badges.push(NodeBadge {
                text: "Orphan".into(),
                tone: "amber".into(),
            });
        }
        nodes.push(TopologyNode {
            id: skill.id.clone(),
            label: skill.name.clone(),
            subtitle: truncate(&skill.description, 46),
            lane: TopologyLane::SkillBundles,
            entity_kind: "skill".into(),
            rel_path: Some(skill.skill_md_path.clone()),
            tokens: Some(skill.frontmatter_tokens + skill.body_tokens),
            badges,
            diagnostic_severity: severity_by_node.get(skill.id.as_str()).copied(),
        });
    }

    // Lane 5: Guardrails (Hooks) & MCP Servers
    for hook in &graph.hooks {
        let label = format!("{} [{}]", hook.stage.as_str(), hook.matcher);
        let mut badges = vec![NodeBadge {
            text: hook.stage.as_str().into(),
            tone: "rose".into(),
        }];
        if hook.script_path.is_some() {
            badges.push(NodeBadge {
                text: "Script".into(),
                tone: "emerald".into(),
            });
        }
        nodes.push(TopologyNode {
            id: hook.id.clone(),
            label,
            subtitle: truncate(&hook.command, 44),
            lane: TopologyLane::GuardrailsAndMcp,
            entity_kind: "hook".into(),
            rel_path: hook.script_path.clone().or_else(|| Some(hook.source_path.clone())),
            tokens: None,
            badges,
            diagnostic_severity: severity_by_node.get(hook.id.as_str()).copied(),
        });

        // Stop / PreToolUse / PostToolUse フックをワークフローやルートコンテキストへ論理結線（浮遊を防ぐ！）
        if hook.stage == HookStage::Stop {
            for wf in &graph.workflows {
                edges.push(TopologyEdge {
                    id: format!("edge-hook-wf-{}-{}", hook.id, wf.id),
                    source: wf.id.clone(),
                    target: hook.id.clone(),
                    kind: TopologyEdgeKind::EnforcesHook,
                    label: "Stop gate".into(),
                    broken: !hook.issues.is_empty(),
                });
            }
        } else if let Some(root_ctx) = graph.contexts.iter().find(|c| c.scope == ContextScope::GlobalRoot) {
            edges.push(TopologyEdge {
                id: format!("edge-ctx-hook-{}-{}", root_ctx.id, hook.id),
                source: root_ctx.id.clone(),
                target: hook.id.clone(),
                kind: TopologyEdgeKind::EnforcesHook,
                label: hook.stage.as_str().into(),
                broken: !hook.issues.is_empty(),
            });
        }
    }

    for mcp in &graph.mcps {
        nodes.push(TopologyNode {
            id: mcp.id.clone(),
            label: format!("MCP: {}", mcp.name),
            subtitle: format!("{} · {}", mcp.transport, truncate(&mcp.command_or_url, 32)),
            lane: TopologyLane::GuardrailsAndMcp,
            entity_kind: "mcp".into(),
            rel_path: Some(mcp.source_path.clone()),
            tokens: Some(mcp.estimated_token_overhead),
            badges: vec![
                NodeBadge {
                    text: mcp.transport.clone(),
                    tone: "cyan".into(),
                },
                NodeBadge {
                    text: format!("~{} tok", mcp.estimated_token_overhead),
                    tone: "neutral".into(),
                },
            ],
            diagnostic_severity: None,
        });
    }

    // 重複エッジを排除
    let mut seen_edges = HashSet::new();
    edges.retain(|e| seen_edges.insert((e.source.clone(), e.target.clone(), e.kind as u8)));

    (nodes, edges)
}

fn extract_shell_commands(md: &str) -> Vec<String> {
    let mut cmds = Vec::new();
    let mut in_code = false;
    for line in md.lines() {
        let t = line.trim();
        if t.starts_with("```") {
            in_code = !in_code;
            continue;
        }
        if in_code && !t.is_empty() && !t.starts_with('#') {
            let cmd = t.split('#').next().unwrap_or(t).trim();
            if !cmd.is_empty() && !cmds.contains(&cmd.to_string()) {
                cmds.push(cmd.to_string());
            }
        }
    }
    cmds
}

fn extract_section(body: &str, heading_keyword: &str) -> Option<String> {
    let mut capture = false;
    let mut buf = String::new();
    for line in body.lines() {
        if line.starts_with("## ") {
            if capture {
                break;
            }
            if line.to_ascii_lowercase().contains(&heading_keyword.to_ascii_lowercase()) {
                capture = true;
                continue;
            }
        } else if capture {
            buf.push_str(line);
            buf.push('\n');
        }
    }
    let trimmed = buf.trim().to_string();
    if trimmed.is_empty() { None } else { Some(trimmed) }
}

fn text_mentions_name(text: &str, name: &str) -> bool {
    if name.len() < 2 {
        return false;
    }
    text.contains(&format!("`{name}`"))
        || text.contains(&format!("skill: {name}"))
        || text.contains(&format!("skills/{name}"))
        || text.contains(&format!("/{name}"))
}

fn detect_git_branch(repo_root: &Path) -> Option<String> {
    let out = Command::new("git")
        .args(["rev-parse", "--abbrev-ref", "HEAD"])
        .current_dir(repo_root)
        .output()
        .ok()?;
    if out.status.success() {
        let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if !s.is_empty() {
            return Some(s);
        }
    }
    None
}

fn is_file_executable(path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::metadata(path)
            .map(|m| m.permissions().mode() & 0o111 != 0)
            .unwrap_or(false)
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        true
    }
}

fn detect_language(path: &str) -> String {
    if path.ends_with(".sh") || path.ends_with(".bash") || path.ends_with(".zsh") {
        "shell".into()
    } else if path.ends_with(".py") {
        "python".into()
    } else if path.ends_with(".json") {
        "json".into()
    } else if path.ends_with(".yaml") || path.ends_with(".yml") {
        "yaml".into()
    } else if path.ends_with(".ts") || path.ends_with(".tsx") {
        "typescript".into()
    } else {
        "markdown".into()
    }
}

fn truncate(s: &str, max_chars: usize) -> String {
    let chars: Vec<char> = s.chars().collect();
    if chars.len() <= max_chars {
        s.to_string()
    } else {
        format!("{}…", chars[..max_chars].iter().collect::<String>())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::simulator::simulate_context_stack;

    #[test]
    fn scans_pocket_ledger_and_detects_real_harness_issues() {
        let sample = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/pocket-ledger");
        if !sample.exists() {
            return;
        }
        let graph = scan_repository(&sample).unwrap();
        assert!(!graph.contexts.is_empty());
        assert!(!graph.skills.is_empty());
        assert!(!graph.workflows.is_empty());
        assert!(!graph.topology_nodes.is_empty());
        assert!(!graph.diagnostics.is_empty());

        let sim = simulate_context_stack(
            &graph,
            "packages/api/src/index.ts",
            "write tests for db-migration",
        );
        assert!(sim.total_tokens > 0);
        assert!(sim.layers.iter().any(|l| l.rel_path == "packages/api/AGENTS.md"));
    }

    #[test]
    fn reports_orphan_only_for_unreferenced_skills_without_auto_invocation() {
        let tmp = tempfile::TempDir::new().unwrap();
        let root = tmp.path();
        for (name, extra) in [
            ("auto-default", ""),
            ("auto-explicit", "disable-model-invocation: false\n"),
            ("manual-unreferenced", "disable-model-invocation: true\n"),
            ("manual-referenced", "disable-model-invocation: true\n"),
        ] {
            let dir = root.join(".claude/skills").join(name);
            fs::create_dir_all(&dir).unwrap();
            fs::write(
                dir.join("SKILL.md"),
                format!("---\nname: {name}\ndescription: Use when verifying orphan detection.\n{extra}---\n\nBody.\n"),
            )
            .unwrap();
        }
        fs::write(root.join("AGENTS.md"), "# Guide\n\nRun `manual-referenced` before release.\n").unwrap();

        let graph = scan_repository(root).unwrap();
        assert_eq!(graph.skills.len(), 4);

        let orphan_diags: Vec<_> = graph
            .diagnostics
            .iter()
            .filter(|d| d.code == "ORPHAN_SKILL")
            .filter_map(|d| d.target_node_id.as_deref())
            .collect();
        assert_eq!(orphan_diags, ["skill:manual-unreferenced"]);

        // トポロジーのバッジも診断と同じ判定になること
        let orphan_badges: Vec<_> = graph
            .topology_nodes
            .iter()
            .filter(|n| n.badges.iter().any(|b| b.text == "Orphan"))
            .map(|n| n.id.as_str())
            .collect();
        assert_eq!(orphan_badges, ["skill:manual-unreferenced"]);
    }

    #[test]
    fn reports_weak_trigger_only_for_auto_invocable_skills() {
        let tmp = tempfile::TempDir::new().unwrap();
        let root = tmp.path();
        for (name, extra) in [
            ("auto-weak", ""),
            ("manual-weak", "disable-model-invocation: true\n"),
        ] {
            let dir = root.join(".claude/skills").join(name);
            fs::create_dir_all(&dir).unwrap();
            fs::write(
                dir.join("SKILL.md"),
                format!("---\nname: {name}\ndescription: Deploys.\n{extra}---\n\nBody.\n"),
            )
            .unwrap();
        }

        let graph = scan_repository(root).unwrap();
        assert_eq!(graph.skills.len(), 2);
        let weak: Vec<_> = graph
            .diagnostics
            .iter()
            .filter(|d| d.code == "WEAK_SKILL_TRIGGER")
            .filter_map(|d| d.target_node_id.as_deref())
            .collect();
        assert_eq!(weak, ["skill:auto-weak"]);
    }

    #[test]
    fn discovers_github_instructions_prompts_agents_and_markdown_refs() {
        let tmp = tempfile::TempDir::new().unwrap();
        let root = tmp.path();

        fs::create_dir_all(root.join(".github/instructions")).unwrap();
        fs::create_dir_all(root.join(".github/prompts")).unwrap();
        fs::create_dir_all(root.join(".github/agents")).unwrap();
        fs::create_dir_all(root.join(".github/chatmodes")).unwrap();
        fs::create_dir_all(root.join(".claude/commands")).unwrap();
        fs::create_dir_all(root.join(".windsurf/rules")).unwrap();
        fs::create_dir_all(root.join("docs")).unwrap();

        fs::write(
            root.join("CLAUDE.md"),
            "# Frontend Guide\n\nSee [i18n Rules](.github/instructions/i18n-rules.instructions.md) and [Architecture](./docs/architecture.md#overview).\n\n```md\n[Ignored In Codeblock](docs/ignored.md)\n```\n",
        )
        .unwrap();
        fs::write(
            root.join(".github/instructions/i18n-rules.instructions.md"),
            "---\napplyTo: \"src/features/i18n/**/*.{ts,tsx}\"\ndescription: \"Frontend i18n rules\"\n---\n\n# i18n Rules\n\n- Use translation keys instead of hardcoded strings.\n",
        )
        .unwrap();
        fs::write(
            root.join(".github/prompts/review.prompt.md"),
            "---\ndescription: \"Review frontend PR\"\n---\n\nCheck i18n and accessibility.\n",
        )
        .unwrap();
        fs::write(
            root.join(".claude/commands/review.md"),
            "---\ndescription: \"Claude review command\"\n---\n\nReview changes.\n",
        )
        .unwrap();
        fs::write(
            root.join(".github/agents/frontend-reviewer.agent.md"),
            "---\nname: frontend-reviewer\ndescription: \"Reviews React components\"\ntools: [read, search]\n---\n\nCheck `.github/instructions/i18n-rules.instructions.md`.\n",
        )
        .unwrap();
        fs::write(
            root.join(".github/chatmodes/architect.chatmode.md"),
            "---\ndescription: \"Architecture advisor\"\ntools: [codebase]\n---\n\nDesign systems cleanly.\n",
        )
        .unwrap();
        fs::write(
            root.join(".windsurf/rules/style.md"),
            "---\nglobs: \"src/**/*.css\"\n---\n\nUse Tailwind utilities.\n",
        )
        .unwrap();
        fs::write(root.join("docs/architecture.md"), "# Architecture\n\nLayered frontend.\n")
            .unwrap();
        fs::write(root.join("docs/ignored.md"), "# Ignored\n").unwrap();

        let graph = scan_repository(root).unwrap();

        // .github/instructions/*.instructions.md が GlobRule として検出され、applyTo が展開される
        let instr = graph
            .contexts
            .iter()
            .find(|c| c.rel_path == ".github/instructions/i18n-rules.instructions.md")
            .expect("GitHub instructions file should be discovered");
        assert_eq!(instr.scope, ContextScope::GlobRule);
        assert_eq!(instr.path_patterns, vec!["src/features/i18n/**/*.{ts,tsx}"]);
        assert_eq!(instr.summary, "Frontend i18n rules");

        // Windsurf ルールも検出される
        assert!(graph
            .contexts
            .iter()
            .any(|c| c.rel_path == ".windsurf/rules/style.md" && c.scope == ContextScope::GlobRule));

        // CLAUDE.md から Markdown リンク参照された docs/architecture.md は ReferencedDoc になり、コードブロック内リンクは除外
        assert!(graph
            .contexts
            .iter()
            .any(|c| c.rel_path == "docs/architecture.md" && c.scope == ContextScope::ReferencedDoc));
        assert!(!graph.contexts.iter().any(|c| c.rel_path == "docs/ignored.md"));

        // .github/prompts/*.prompt.md と .claude/commands/*.md の両方が検出され、ID が衝突しない
        assert_eq!(graph.commands.len(), 2);
        let cmd_ids: HashSet<&str> = graph.commands.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(cmd_ids.len(), 2);
        assert!(graph
            .commands
            .iter()
            .any(|c| c.rel_path == ".github/prompts/review.prompt.md" && c.name == "review"));

        // .github/agents/*.agent.md と .github/chatmodes/*.chatmode.md が検出される
        assert!(graph
            .agents
            .iter()
            .any(|a| a.rel_path == ".github/agents/frontend-reviewer.agent.md"
                && !a.permission_matrix.unrestricted
                && a.permission_matrix.read
                && a.permission_matrix.grep));
        assert!(graph
            .agents
            .iter()
            .any(|a| a.rel_path == ".github/chatmodes/architect.chatmode.md" && a.name == "architect"));

        // Topology にノードと ContextRef エッジが構築される
        let instr_node = graph
            .topology_nodes
            .iter()
            .find(|n| n.id == "ctx:.github/instructions/i18n-rules.instructions.md")
            .expect("instructions topology node should exist");
        assert!(instr_node.badges.iter().any(|b| b.text == "Instruction"));
        assert!(graph.topology_edges.iter().any(|e| {
            e.source == "ctx:CLAUDE.md"
                && e.target == "ctx:.github/instructions/i18n-rules.instructions.md"
                && e.kind == TopologyEdgeKind::ContextRef
        }));
        assert!(graph.topology_edges.iter().any(|e| {
            e.source == "ctx:CLAUDE.md"
                && e.target == "ctx:docs/architecture.md"
                && e.kind == TopologyEdgeKind::ContextRef
        }));

        // Context Simulator で applyTo にマッチしたときだけ読み込まれる
        let sim_match = simulate_context_stack(
            &graph,
            "src/features/i18n/components/Title.tsx",
            "update heading",
        );
        assert!(sim_match
            .layers
            .iter()
            .any(|l| l.rel_path == ".github/instructions/i18n-rules.instructions.md"));

        let sim_other = simulate_context_stack(&graph, "src/settings/Page.tsx", "update heading");
        assert!(!sim_other
            .layers
            .iter()
            .any(|l| l.rel_path == ".github/instructions/i18n-rules.instructions.md"));
    }
}
