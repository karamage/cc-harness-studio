//! 自律ワークフロー・ループグラフ（`.harness/workflows/*.md`）の
//! ロスレス双方向パーサ／シリアライザおよび組み込みループテンプレート。

use crate::frontmatter::{parse_frontmatter, render_frontmatter};
use crate::ir::{
    ContextIsolationMode, LoopEdge, LoopFrame, LoopGraph, LoopNode, LoopNodeKind,
};
use regex::Regex;
use std::collections::{BTreeMap, HashMap};
use std::sync::OnceLock;

fn node_def_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"^\s*([A-Za-z0-9_-]+)\s*(\(\[|\[\(|\[\[|\(\(|\{|\[|>)(.+?)(\]\)|\)\]|\]\]|\)\)|\}|\])$")
            .unwrap()
    })
}

fn edge_chain_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"-->").unwrap())
}

/// `.harness/workflows/<name>.md` の Markdown テキストから `LoopGraph` を解析する。
pub fn parse_workflow_md(rel_path: &str, raw: &str) -> LoopGraph {
    let parsed = parse_frontmatter(raw);
    let fallback_name = std::path::Path::new(rel_path)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("workflow")
        .to_string();

    let name = parsed.get_str("name").unwrap_or(fallback_name);
    let description = parsed.get_str("description").unwrap_or_default();

    // フロントマターの `loop_frames` メタデータ（構造化ループ設定）を復元
    let mut loop_frames: Vec<LoopFrame> = parsed
        .fields
        .get("loop_frames")
        .and_then(|v| serde_yaml::from_value(v.clone()).ok())
        .unwrap_or_default();

    let body = parsed.body.replace("\r\n", "\n");
    let (intro, mermaid_block, step_bodies) = split_workflow_sections(&body);

    let (mut nodes, mut edges, subgraph_frames) = parse_mermaid_graph(&mermaid_block);

    // フロントマターに loop_frames がなければ subgraph から生成された枠を採用
    if loop_frames.is_empty() && !subgraph_frames.is_empty() {
        loop_frames = subgraph_frames;
    }

    // `## id · Label` セクションの本文とコマンドを各ノードへ紐付け
    for node in &mut nodes {
        if let Some(step_body) = step_bodies.get(&node.id) {
            node.body = step_body.clone();
            if node.kind == LoopNodeKind::ScriptGate && node.command.is_none() {
                node.command = extract_first_command(step_body).or_else(|| infer_command_from_label(&node.label));
            }
        } else if node.kind == LoopNodeKind::ScriptGate && node.command.is_none() {
            node.command = infer_command_from_label(&node.label);
        }
        // フレーム所属を解決
        for frame in &loop_frames {
            if frame.node_ids.iter().any(|nid| nid == &node.id) {
                node.frame_id = Some(frame.id.clone());
            }
        }
    }

    // フィードバックループ辺の自動判定（後方エッジを検出）
    let order_map: HashMap<&str, usize> = nodes
        .iter()
        .enumerate()
        .map(|(idx, n)| (n.id.as_str(), idx))
        .collect();
    for edge in &mut edges {
        if let (Some(&from_i), Some(&to_i)) = (
            order_map.get(edge.from.as_str()),
            order_map.get(edge.to.as_str()),
        ) {
            if to_i <= from_i {
                edge.is_feedback = true;
            }
        }
    }

    // フィードバックループが存在するのに LoopFrame が未定義なら自動で 1 枠推論する
    if loop_frames.is_empty() {
        let feedback_edges: Vec<&LoopEdge> = edges.iter().filter(|e| e.is_feedback).collect();
        if let Some(first_fb) = feedback_edges.first() {
            if let (Some(&start_i), Some(&end_i)) = (
                order_map.get(first_fb.to.as_str()),
                order_map.get(first_fb.from.as_str()),
            ) {
                let lo = start_i.min(end_i);
                let hi = start_i.max(end_i);
                let frame_nodes: Vec<String> = nodes[lo..=hi].iter().map(|n| n.id.clone()).collect();
                let frame_id = "loop_main".to_string();
                for n in &mut nodes[lo..=hi] {
                    n.frame_id = Some(frame_id.clone());
                }
                loop_frames.push(LoopFrame {
                    id: frame_id,
                    label: "自律検証ループ".to_string(),
                    node_ids: frame_nodes,
                    max_iterations: 5,
                    exit_condition: "テスト終了コード0 かつ レビューCritical指摘0件".to_string(),
                    context_isolation: ContextIsolationMode::ProgressLedger,
                    progress_file: format!(".harness/progress/{name}.md"),
                    escalation_target: "HumanGateで停止して人間へ報告".to_string(),
                });
            }
        }
    }

    LoopGraph {
        id: format!("wf:{name}"),
        name: name.clone(),
        rel_path: rel_path.to_string(),
        description,
        intro,
        nodes,
        edges,
        loop_frames,
        compiled_command_path: None,
        compiled_gate_script_path: None,
        raw_content: raw.to_string(),
    }
}

fn split_workflow_sections(body: &str) -> (String, String, HashMap<String, String>) {
    let mut intro = String::new();
    let mut mermaid = String::new();
    let mut step_bodies = HashMap::new();

    let mut in_mermaid = false;
    let mut seen_mermaid = false;
    let mut current_step_id: Option<String> = None;
    let mut current_step_buf = String::new();

    for line in body.lines() {
        let trimmed = line.trim();
        if !in_mermaid && trimmed.starts_with("```mermaid") {
            in_mermaid = true;
            seen_mermaid = true;
            continue;
        }
        if in_mermaid {
            if trimmed == "```" {
                in_mermaid = false;
            } else {
                mermaid.push_str(line);
                mermaid.push('\n');
            }
            continue;
        }

        if let Some(rest) = trimmed.strip_prefix("## ") {
            if let Some(prev_id) = current_step_id.take() {
                step_bodies.insert(prev_id, current_step_buf.trim().to_string());
                current_step_buf.clear();
            }
            // `## id · Label` または `## id - Label` または `## id`
            let id = rest
                .split('·')
                .next()
                .and_then(|s| s.split(" - ").next())
                .unwrap_or(rest)
                .trim()
                .to_string();
            current_step_id = Some(id);
            continue;
        }

        if current_step_id.is_some() {
            current_step_buf.push_str(line);
            current_step_buf.push('\n');
        } else if !seen_mermaid {
            intro.push_str(line);
            intro.push('\n');
        }
    }

    if let Some(prev_id) = current_step_id.take() {
        step_bodies.insert(prev_id, current_step_buf.trim().to_string());
    }

    (intro.trim().to_string(), mermaid, step_bodies)
}

fn parse_mermaid_graph(mermaid: &str) -> (Vec<LoopNode>, Vec<LoopEdge>, Vec<LoopFrame>) {
    let mut nodes: Vec<LoopNode> = Vec::new();
    let mut node_index: HashMap<String, usize> = HashMap::new();
    let mut edges: Vec<LoopEdge> = Vec::new();
    let mut frames: Vec<LoopFrame> = Vec::new();
    let mut active_frame: Option<usize> = None;

    for raw_line in mermaid.lines() {
        let line = raw_line.trim();
        if line.is_empty()
            || line.starts_with("flowchart")
            || line.starts_with("graph ")
            || line.starts_with("%%")
            || line.starts_with("classDef")
            || line.starts_with("class ")
            || line.starts_with("style ")
        {
            continue;
        }

        if let Some(rest) = line.strip_prefix("subgraph ") {
            let (fid, flabel) = if let Some((id_part, label_part)) = rest.split_once('[') {
                (
                    id_part.trim().to_string(),
                    label_part.trim().trim_end_matches(']').trim_matches('"').to_string(),
                )
            } else {
                let clean = rest.trim().trim_matches('"').to_string();
                (slugify(&clean), clean)
            };
            frames.push(LoopFrame {
                id: fid,
                label: flabel,
                node_ids: Vec::new(),
                max_iterations: 5,
                exit_condition: "すべての検証ゲートを通過".to_string(),
                context_isolation: ContextIsolationMode::ProgressLedger,
                progress_file: ".harness/progress.md".to_string(),
                escalation_target: "HumanGateで人間承認を要求".to_string(),
            });
            active_frame = Some(frames.len() - 1);
            continue;
        }
        if line == "end" {
            active_frame = None;
            continue;
        }

        if edge_chain_re().is_match(line) {
            parse_edge_line(line, &mut nodes, &mut node_index, &mut edges);
        } else if let Some(caps) = node_def_re().captures(line) {
            let id = caps[1].to_string();
            let open = &caps[2];
            let label = caps[3].trim().trim_matches('"').to_string();
            let (kind, target_ref) = classify_mermaid_node(open, &label, nodes.is_empty());
            if !node_index.contains_key(&id) {
                let idx = nodes.len();
                node_index.insert(id.clone(), idx);
                nodes.push(LoopNode {
                    id: id.clone(),
                    label,
                    kind,
                    body: String::new(),
                    target_ref,
                    command: None,
                    frame_id: None,
                    position: None,
                });
            }
            if let Some(fi) = active_frame {
                if !frames[fi].node_ids.contains(&id) {
                    frames[fi].node_ids.push(id);
                }
            }
        }
    }

    // 最後のノードが Trigger 扱いになっていれば End に補正
    if nodes.len() >= 2 {
        if let Some(last) = nodes.last_mut() {
            if last.kind == LoopNodeKind::Trigger
                || last.id == "done"
                || last.id == "end"
                || last.label.to_ascii_lowercase().contains("stop")
                || last.label.contains("完了")
            {
                last.kind = LoopNodeKind::End;
            }
        }
    }

    (nodes, edges, frames)
}

fn parse_edge_line(
    line: &str,
    nodes: &mut Vec<LoopNode>,
    node_index: &mut HashMap<String, usize>,
    edges: &mut Vec<LoopEdge>,
) {
    let parts: Vec<&str> = line.split("-->").collect();
    if parts.len() < 2 {
        return;
    }

    let mut prev_id = extract_node_id_from_token(parts[0].trim(), nodes, node_index);
    for seg in &parts[1..] {
        let seg_trim = seg.trim();
        let (label, target_tok) = if let Some(after_pipe) = seg_trim.strip_prefix('|') {
            if let Some((lbl, rest)) = after_pipe.split_once('|') {
                (Some(lbl.trim().to_string()), rest.trim())
            } else {
                (None, seg_trim)
            }
        } else {
            (None, seg_trim)
        };

        let next_id = extract_node_id_from_token(target_tok, nodes, node_index);
        if !prev_id.is_empty() && !next_id.is_empty() {
            let edge_id = format!("e-{}-{}-{}", prev_id, next_id, edges.len());
            edges.push(LoopEdge {
                id: edge_id,
                from: prev_id.clone(),
                to: next_id.clone(),
                label,
                is_feedback: false,
            });
        }
        prev_id = next_id;
    }
}

fn extract_node_id_from_token(
    token: &str,
    nodes: &mut Vec<LoopNode>,
    node_index: &mut HashMap<String, usize>,
) -> String {
    if let Some(caps) = node_def_re().captures(token) {
        let id = caps[1].to_string();
        let open = &caps[2];
        let label = caps[3].trim().trim_matches('"').to_string();
        if !node_index.contains_key(&id) {
            let (kind, target_ref) = classify_mermaid_node(open, &label, nodes.is_empty());
            let idx = nodes.len();
            node_index.insert(id.clone(), idx);
            nodes.push(LoopNode {
                id: id.clone(),
                label,
                kind,
                body: String::new(),
                target_ref,
                command: None,
                frame_id: None,
                position: None,
            });
        }
        return id;
    }
    let clean_id: String = token
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .collect();
    if !clean_id.is_empty() && !node_index.contains_key(&clean_id) {
        let idx = nodes.len();
        node_index.insert(clean_id.clone(), idx);
        nodes.push(LoopNode {
            id: clean_id.clone(),
            label: clean_id.clone(),
            kind: LoopNodeKind::ActionStep,
            body: String::new(),
            target_ref: None,
            command: None,
            frame_id: None,
            position: None,
        });
    }
    clean_id
}

fn classify_mermaid_node(open: &str, label: &str, is_first: bool) -> (LoopNodeKind, Option<String>) {
    let lower = label.to_ascii_lowercase();
    match open {
        "([" => {
            if is_first {
                (LoopNodeKind::Trigger, None)
            } else {
                (LoopNodeKind::End, None)
            }
        }
        "[(" => (LoopNodeKind::ContextPrime, Some(label.to_string())),
        "[[" => {
            let skill = label
                .strip_prefix("skill:")
                .or_else(|| label.strip_prefix("Skill:"))
                .map(|s| s.trim().to_string())
                .unwrap_or_else(|| label.trim().to_string());
            (LoopNodeKind::SkillInvoke, Some(skill))
        }
        "((" => {
            let agent = label
                .strip_prefix("agent:")
                .or_else(|| label.strip_prefix("Agent:"))
                .map(|s| s.trim().to_string())
                .unwrap_or_else(|| label.trim().to_string());
            if lower.contains("review") || lower.contains("critic") || lower.contains("audit") {
                (LoopNodeKind::CriticGate, Some(agent))
            } else {
                (LoopNodeKind::AgentDelegate, Some(agent))
            }
        }
        "{" => (LoopNodeKind::ScriptGate, None),
        ">" => (LoopNodeKind::HumanGate, None),
        _ => (LoopNodeKind::ActionStep, None),
    }
}

fn extract_first_command(body: &str) -> Option<String> {
    // インラインコード `` `pnpm test` `` またはフェンスコードブロックからコマンドを抽出
    static INLINE_RE: OnceLock<Regex> = OnceLock::new();
    let re = INLINE_RE.get_or_init(|| Regex::new(r"`([^`\n]{3,120})`").unwrap());
    for cap in re.captures_iter(body) {
        let cmd = cap[1].trim();
        if looks_like_command(cmd) {
            return Some(cmd.to_string());
        }
    }
    None
}

fn infer_command_from_label(label: &str) -> Option<String> {
    let clean = label.trim_end_matches('?').trim();
    if looks_like_command(clean) {
        // "pnpm test green" -> "pnpm test"
        let stripped = clean
            .trim_end_matches(" green")
            .trim_end_matches(" pass")
            .trim_end_matches(" ok")
            .trim();
        return Some(stripped.to_string());
    }
    None
}

fn looks_like_command(s: &str) -> bool {
    let prefixes = [
        "pnpm ", "npm ", "yarn ", "bun ", "cargo ", "pytest", "python", "go test", "make ", "./",
        "sh ", "bash ", "vitest", "eslint", "tsc",
    ];
    prefixes.iter().any(|p| s.starts_with(p))
}

/// `LoopGraph` をロスレスに `.harness/workflows/<name>.md` 形式へシリアライズする。
pub fn serialize_workflow_md(graph: &LoopGraph) -> String {
    let mut fields = BTreeMap::new();
    fields.insert(
        "name".to_string(),
        serde_yaml::Value::String(graph.name.clone()),
    );
    fields.insert(
        "description".to_string(),
        serde_yaml::Value::String(graph.description.clone()),
    );
    if !graph.loop_frames.is_empty() {
        if let Ok(val) = serde_yaml::to_value(&graph.loop_frames) {
            fields.insert("loop_frames".to_string(), val);
        }
    }

    let mut body = String::new();
    if !graph.intro.trim().is_empty() {
        body.push_str(graph.intro.trim());
        body.push_str("\n\n");
    } else {
        body.push_str(&format!("# {}\n\n{}\n\n", graph.name, graph.description));
    }

    body.push_str("```mermaid\nflowchart TD\n");

    // LoopFrame に属さないノードと属するノードを整理して出力
    let mut framed_nodes: HashMap<&str, &LoopFrame> = HashMap::new();
    for frame in &graph.loop_frames {
        for nid in &frame.node_ids {
            framed_nodes.insert(nid.as_str(), frame);
        }
    }

    for node in &graph.nodes {
        if !framed_nodes.contains_key(node.id.as_str()) {
            body.push_str(&format!("  {}\n", format_mermaid_node(node)));
        }
    }

    for frame in &graph.loop_frames {
        let frame_members: Vec<&LoopNode> = graph
            .nodes
            .iter()
            .filter(|n| frame.node_ids.iter().any(|id| id == &n.id))
            .collect();
        if !frame_members.is_empty() {
            body.push_str(&format!(
                "  subgraph {}[\"{} (max {}回)\"]\n",
                frame.id, frame.label, frame.max_iterations
            ));
            for node in frame_members {
                body.push_str(&format!("    {}\n", format_mermaid_node(node)));
            }
            body.push_str("  end\n");
        }
    }

    for edge in &graph.edges {
        if let Some(lbl) = &edge.label {
            if !lbl.trim().is_empty() {
                body.push_str(&format!("  {} -->|{}| {}\n", edge.from, lbl.trim(), edge.to));
                continue;
            }
        }
        body.push_str(&format!("  {} --> {}\n", edge.from, edge.to));
    }
    body.push_str("```\n");

    for node in &graph.nodes {
        if !node.body.trim().is_empty() || node.command.is_some() {
            body.push_str(&format!("\n## {} · {}\n\n", node.id, node.label));
            if !node.body.trim().is_empty() {
                body.push_str(node.body.trim());
                body.push('\n');
            } else if let Some(cmd) = &node.command {
                body.push_str(&format!("Run `{cmd}`.\n"));
            }
        }
    }

    render_frontmatter(&fields, &body)
}

fn format_mermaid_node(node: &LoopNode) -> String {
    let safe_label = node.label.replace('"', "'");
    match node.kind {
        LoopNodeKind::Trigger | LoopNodeKind::End => format!("{}([{safe_label}])", node.id),
        LoopNodeKind::ContextPrime => format!("{}[({safe_label})]", node.id),
        LoopNodeKind::SkillInvoke => {
            let lbl = if safe_label.starts_with("skill:") {
                safe_label
            } else if let Some(t) = &node.target_ref {
                format!("skill: {t}")
            } else {
                format!("skill: {safe_label}")
            };
            format!("{}[[{lbl}]]", node.id)
        }
        LoopNodeKind::AgentDelegate | LoopNodeKind::CriticGate => {
            let lbl = node.target_ref.as_deref().unwrap_or(&safe_label);
            format!("{}(({lbl}))", node.id)
        }
        LoopNodeKind::ScriptGate => format!("{}{{{safe_label}}}", node.id),
        LoopNodeKind::HumanGate => format!("{}>{safe_label}]", node.id),
        LoopNodeKind::ActionStep => format!("{}[{safe_label}]", node.id),
    }
}

fn slugify(s: &str) -> String {
    let mut out = String::new();
    for ch in s.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
        } else if !out.ends_with('_') {
            out.push('_');
        }
    }
    let trimmed = out.trim_matches('_').to_string();
    if trimmed.is_empty() {
        "loop_frame".to_string()
    } else {
        trimmed
    }
}

/// 組み込み自律ループテンプレート一覧を返す（PLAN.md §5.2 の4種）。
pub fn builtin_templates() -> Vec<LoopGraph> {
    vec![
        template_feature_tdd(),
        template_ci_auto_repair(),
        template_safe_db_migration(),
        template_multi_agent_spec_to_pr(),
    ]
}

fn template_feature_tdd() -> LoopGraph {
    let mut g = LoopGraph {
        id: "wf:feature-tdd-loop".into(),
        name: "feature-tdd-loop".into(),
        rel_path: ".harness/workflows/feature-tdd-loop.md".into(),
        description: "計画 → 小ステップ実装 → テスト検証 → 読み取り専用レビュー → PR準備 の標準TDD自律ループ".into(),
        intro: "# Feature TDD Loop\n\n要件を小ステップに分割し、決定論的テストゲートと読み取り専用レビュアーを通過するまで自律反復する標準ループ。".into(),
        nodes: vec![
            LoopNode { id: "start".into(), label: "タスク受領".into(), kind: LoopNodeKind::Trigger, body: "タスク要件と完了条件を受け取る。".into(), target_ref: None, command: None, frame_id: None, position: None },
            LoopNode { id: "ctx".into(), label: "AGENTS.md と設計書を読込".into(), kind: LoopNodeKind::ContextPrime, body: "ルート AGENTS.md と対象パッケージの AGENTS.md・設計書を読み込む。".into(), target_ref: Some("AGENTS.md".into()), command: None, frame_id: None, position: None },
            LoopNode { id: "plan".into(), label: "小ステップ計画を作成".into(), kind: LoopNodeKind::ActionStep, body: "1コミット単位のチェックリストを `.harness/progress/feature-tdd.md` に書き出す。".into(), target_ref: None, command: None, frame_id: None, position: None },
            LoopNode { id: "impl".into(), label: "1ステップ実装".into(), kind: LoopNodeKind::ActionStep, body: "現在ステップのみ実装し、進捗台帳を更新する。".into(), target_ref: None, command: None, frame_id: Some("tdd_cycle".into()), position: None },
            LoopNode { id: "tests".into(), label: "skill: write-tests".into(), kind: LoopNodeKind::SkillInvoke, body: "境界条件と回帰ケースを網羅するテストを追加する。".into(), target_ref: Some("write-tests".into()), command: None, frame_id: Some("tdd_cycle".into()), position: None },
            LoopNode { id: "gate".into(), label: "pnpm lint && pnpm test".into(), kind: LoopNodeKind::ScriptGate, body: "Run `pnpm lint && pnpm test`. 失敗時はエラー出力を分析して実装へ差し戻す。".into(), target_ref: None, command: Some("pnpm lint && pnpm test".into()), frame_id: Some("tdd_cycle".into()), position: None },
            LoopNode { id: "critic".into(), label: "reviewer".into(), kind: LoopNodeKind::CriticGate, body: "読み取り専用レビュアーが差分・安全性・テスト網羅性を監査する。".into(), target_ref: Some("reviewer".into()), command: None, frame_id: Some("tdd_cycle".into()), position: None },
            LoopNode { id: "approve".into(), label: "人間によるPR承認".into(), kind: LoopNodeKind::HumanGate, body: "差分サマリとテスト結果を提示し、マージ可否を人間が確認する。".into(), target_ref: None, command: None, frame_id: None, position: None },
            LoopNode { id: "done".into(), label: "完了報告して停止".into(), kind: LoopNodeKind::End, body: "結果を報告して終了する。".into(), target_ref: None, command: None, frame_id: None, position: None },
        ],
        edges: vec![
            LoopEdge { id: "e1".into(), from: "start".into(), to: "ctx".into(), label: None, is_feedback: false },
            LoopEdge { id: "e2".into(), from: "ctx".into(), to: "plan".into(), label: None, is_feedback: false },
            LoopEdge { id: "e3".into(), from: "plan".into(), to: "impl".into(), label: None, is_feedback: false },
            LoopEdge { id: "e4".into(), from: "impl".into(), to: "tests".into(), label: None, is_feedback: false },
            LoopEdge { id: "e5".into(), from: "tests".into(), to: "gate".into(), label: None, is_feedback: false },
            LoopEdge { id: "e6".into(), from: "gate".into(), to: "impl".into(), label: Some("fail".into()), is_feedback: true },
            LoopEdge { id: "e7".into(), from: "gate".into(), to: "critic".into(), label: Some("pass".into()), is_feedback: false },
            LoopEdge { id: "e8".into(), from: "critic".into(), to: "impl".into(), label: Some("changes requested".into()), is_feedback: true },
            LoopEdge { id: "e9".into(), from: "critic".into(), to: "approve".into(), label: Some("approved".into()), is_feedback: false },
            LoopEdge { id: "e10".into(), from: "approve".into(), to: "done".into(), label: None, is_feedback: false },
        ],
        loop_frames: vec![LoopFrame {
            id: "tdd_cycle".into(),
            label: "TDD実装・検証ループ".into(),
            node_ids: vec!["impl".into(), "tests".into(), "gate".into(), "critic".into()],
            max_iterations: 5,
            exit_condition: "pnpm lint && pnpm test が終了コード0 かつ reviewer Critical指摘0件".into(),
            context_isolation: ContextIsolationMode::ProgressLedger,
            progress_file: ".harness/progress/feature-tdd.md".into(),
            escalation_target: "5回失敗時は HumanGate で停止し、詰まり原因を要約報告".into(),
        }],
        compiled_command_path: None,
        compiled_gate_script_path: None,
        raw_content: String::new(),
    };
    g.raw_content = serialize_workflow_md(&g);
    g
}

fn template_ci_auto_repair() -> LoopGraph {
    let mut g = LoopGraph {
        id: "wf:ci-auto-repair".into(),
        name: "ci-auto-repair".into(),
        rel_path: ".harness/workflows/ci-auto-repair.md".into(),
        description: "CI失敗ログ取得 → 再現テスト作成 → 修正 → 回帰検証の自動修復ループ".into(),
        intro: "# CI Failure Auto-Repair Loop\n\n失敗した CI ログを起点に最小再現テストを作成し、全テスト通過まで自動修復を試みる。".into(),
        nodes: vec![
            LoopNode { id: "start".into(), label: "CI失敗イベント受領".into(), kind: LoopNodeKind::Trigger, body: "失敗したジョブURL・ログを取得する。".into(), target_ref: None, command: None, frame_id: None, position: None },
            LoopNode { id: "repro".into(), label: "再現テスト作成".into(), kind: LoopNodeKind::ActionStep, body: "ローカルで失敗を再現する最小テストを追加する。".into(), target_ref: None, command: None, frame_id: Some("repair_loop".into()), position: None },
            LoopNode { id: "fix".into(), label: "原因修正".into(), kind: LoopNodeKind::ActionStep, body: "根本原因のみを最小変更で修正する。".into(), target_ref: None, command: None, frame_id: Some("repair_loop".into()), position: None },
            LoopNode { id: "verify".into(), label: "pnpm test && pnpm lint".into(), kind: LoopNodeKind::ScriptGate, body: "Run `pnpm test && pnpm lint`.".into(), target_ref: None, command: Some("pnpm test && pnpm lint".into()), frame_id: Some("repair_loop".into()), position: None },
            LoopNode { id: "review".into(), label: "reviewer".into(), kind: LoopNodeKind::CriticGate, body: "副作用・テスト緩和のごまかしがないか監査する。".into(), target_ref: Some("reviewer".into()), command: None, frame_id: None, position: None },
            LoopNode { id: "approve".into(), label: "人間へ修復PRを提示".into(), kind: LoopNodeKind::HumanGate, body: "原因分析と修正差分を提示する。".into(), target_ref: None, command: None, frame_id: None, position: None },
            LoopNode { id: "done".into(), label: "修復完了".into(), kind: LoopNodeKind::End, body: "完了。".into(), target_ref: None, command: None, frame_id: None, position: None },
        ],
        edges: vec![
            LoopEdge { id: "e1".into(), from: "start".into(), to: "repro".into(), label: None, is_feedback: false },
            LoopEdge { id: "e2".into(), from: "repro".into(), to: "fix".into(), label: None, is_feedback: false },
            LoopEdge { id: "e3".into(), from: "fix".into(), to: "verify".into(), label: None, is_feedback: false },
            LoopEdge { id: "e4".into(), from: "verify".into(), to: "fix".into(), label: Some("fail".into()), is_feedback: true },
            LoopEdge { id: "e5".into(), from: "verify".into(), to: "review".into(), label: Some("green".into()), is_feedback: false },
            LoopEdge { id: "e6".into(), from: "review".into(), to: "fix".into(), label: Some("reject".into()), is_feedback: true },
            LoopEdge { id: "e7".into(), from: "review".into(), to: "approve".into(), label: Some("ok".into()), is_feedback: false },
            LoopEdge { id: "e8".into(), from: "approve".into(), to: "done".into(), label: None, is_feedback: false },
        ],
        loop_frames: vec![LoopFrame {
            id: "repair_loop".into(),
            label: "自動修復サイクル".into(),
            node_ids: vec!["repro".into(), "fix".into(), "verify".into()],
            max_iterations: 4,
            exit_condition: "再現テストと既存テストが全件成功".into(),
            context_isolation: ContextIsolationMode::ProgressLedger,
            progress_file: ".harness/progress/ci-auto-repair.md".into(),
            escalation_target: "4回失敗で人間へエスカレーション".into(),
        }],
        compiled_command_path: None,
        compiled_gate_script_path: None,
        raw_content: String::new(),
    };
    g.raw_content = serialize_workflow_md(&g);
    g
}

fn template_safe_db_migration() -> LoopGraph {
    let mut g = LoopGraph {
        id: "wf:safe-db-migration".into(),
        name: "safe-db-migration".into(),
        rel_path: ".harness/workflows/safe-db-migration.md".into(),
        description: "スキーマ編集 → 生成スクリプト実行 → マイグレーション検証 → 手編集禁止チェック".into(),
        intro: "# Safe DB / Schema Migration Loop\n\n生成SQLへの手編集をフックで禁止しつつ、安全にスキーマ変更とマイグレーション検証を行うループ。".into(),
        nodes: vec![
            LoopNode { id: "start".into(), label: "スキーマ変更要求".into(), kind: LoopNodeKind::Trigger, body: "テーブル・カラム変更要件を受け取る。".into(), target_ref: None, command: None, frame_id: None, position: None },
            LoopNode { id: "ctx".into(), label: "packages/api/AGENTS.md 読込".into(), kind: LoopNodeKind::ContextPrime, body: "API・DB設計規約を確認する。".into(), target_ref: Some("packages/api/AGENTS.md".into()), command: None, frame_id: None, position: None },
            LoopNode { id: "schema".into(), label: "スキーマ定義を編集".into(), kind: LoopNodeKind::ActionStep, body: "ORM スキーマファイルのみを編集し、生成SQLは直接触らない。".into(), target_ref: None, command: None, frame_id: Some("mig_loop".into()), position: None },
            LoopNode { id: "gen".into(), label: "skill: db-migration".into(), kind: LoopNodeKind::SkillInvoke, body: "db-migration スキルの同梱スクリプトでマイグレーションを生成・検査する。".into(), target_ref: Some("db-migration".into()), command: None, frame_id: Some("mig_loop".into()), position: None },
            LoopNode { id: "verify".into(), label: "pnpm db:migrate && pnpm test".into(), kind: LoopNodeKind::ScriptGate, body: "Run `pnpm db:migrate && pnpm test`.".into(), target_ref: None, command: Some("pnpm db:migrate && pnpm test".into()), frame_id: Some("mig_loop".into()), position: None },
            LoopNode { id: "approve".into(), label: "破壊的変更の有無を人間確認".into(), kind: LoopNodeKind::HumanGate, body: "DROP/ALTER の影響とロールバック手順を提示して承認を得る。".into(), target_ref: None, command: None, frame_id: None, position: None },
            LoopNode { id: "done".into(), label: "マイグレーション完了".into(), kind: LoopNodeKind::End, body: "完了。".into(), target_ref: None, command: None, frame_id: None, position: None },
        ],
        edges: vec![
            LoopEdge { id: "e1".into(), from: "start".into(), to: "ctx".into(), label: None, is_feedback: false },
            LoopEdge { id: "e2".into(), from: "ctx".into(), to: "schema".into(), label: None, is_feedback: false },
            LoopEdge { id: "e3".into(), from: "schema".into(), to: "gen".into(), label: None, is_feedback: false },
            LoopEdge { id: "e4".into(), from: "gen".into(), to: "verify".into(), label: None, is_feedback: false },
            LoopEdge { id: "e5".into(), from: "verify".into(), to: "schema".into(), label: Some("migration error".into()), is_feedback: true },
            LoopEdge { id: "e6".into(), from: "verify".into(), to: "approve".into(), label: Some("verified".into()), is_feedback: false },
            LoopEdge { id: "e7".into(), from: "approve".into(), to: "done".into(), label: None, is_feedback: false },
        ],
        loop_frames: vec![LoopFrame {
            id: "mig_loop".into(),
            label: "スキーマ生成・検証ループ".into(),
            node_ids: vec!["schema".into(), "gen".into(), "verify".into()],
            max_iterations: 3,
            exit_condition: "マイグレーション適用成功 かつ 手編集SQLゼロ".into(),
            context_isolation: ContextIsolationMode::ProgressLedger,
            progress_file: ".harness/progress/db-migration.md".into(),
            escalation_target: "3回失敗で停止しDB担当へ確認".into(),
        }],
        compiled_command_path: None,
        compiled_gate_script_path: None,
        raw_content: String::new(),
    };
    g.raw_content = serialize_workflow_md(&g);
    g
}

fn template_multi_agent_spec_to_pr() -> LoopGraph {
    let mut g = LoopGraph {
        id: "wf:multi-agent-spec-to-pr".into(),
        name: "multi-agent-spec-to-pr".into(),
        rel_path: ".harness/workflows/multi-agent-spec-to-pr.md".into(),
        description: "Architect → Worker × Verifier Loop → Security/Code Critic → Human Approval のマルチエージェント自動開発パイプライン".into(),
        intro: "# Multi-Agent Spec-to-PR Pipeline\n\n役割分離されたサブエージェント（Architect / Worker / Test Runner / Reviewer）をコンテキスト隔離しながら連鎖させる本格パイプライン。".into(),
        nodes: vec![
            LoopNode { id: "start".into(), label: "仕様書・Issue投入".into(), kind: LoopNodeKind::Trigger, body: "対象仕様または Issue 番号を受け取る。".into(), target_ref: None, command: None, frame_id: None, position: None },
            LoopNode { id: "ctx".into(), label: "アーキテクチャ設計書読込".into(), kind: LoopNodeKind::ContextPrime, body: "AGENTS.md と docs/architecture.md を読み込む。".into(), target_ref: Some("docs/architecture.md".into()), command: None, frame_id: None, position: None },
            LoopNode { id: "architect".into(), label: "変更設計・タスク分解".into(), kind: LoopNodeKind::ActionStep, body: "変更対象ファイル・境界契約・受入テスト基準を確定し台帳へ書き出す。".into(), target_ref: None, command: None, frame_id: None, position: None },
            LoopNode { id: "worker".into(), label: "サブタスク実装".into(), kind: LoopNodeKind::ActionStep, body: "設計契約に従い、フレッシュな文脈で実装を進める。".into(), target_ref: None, command: None, frame_id: Some("worker_verifier_loop".into()), position: None },
            LoopNode { id: "verifier".into(), label: "test-runner".into(), kind: LoopNodeKind::AgentDelegate, body: "test-runner サブエージェントがテスト・型検査を実行し失敗箇所のみ返す。".into(), target_ref: Some("test-runner".into()), command: None, frame_id: Some("worker_verifier_loop".into()), position: None },
            LoopNode { id: "gate".into(), label: "pnpm lint && pnpm test".into(), kind: LoopNodeKind::ScriptGate, body: "Run `pnpm lint && pnpm test`.".into(), target_ref: None, command: Some("pnpm lint && pnpm test".into()), frame_id: Some("worker_verifier_loop".into()), position: None },
            LoopNode { id: "critic".into(), label: "reviewer".into(), kind: LoopNodeKind::CriticGate, body: "セキュリティ・設計逸脱・テスト品質を読み取り専用で監査する。".into(), target_ref: Some("reviewer".into()), command: None, frame_id: None, position: None },
            LoopNode { id: "approve".into(), label: "人間による最終PR承認".into(), kind: LoopNodeKind::HumanGate, body: "PR ドラフトと検証ログを提示し人間の承認を待つ。".into(), target_ref: None, command: None, frame_id: None, position: None },
            LoopNode { id: "done".into(), label: "PR作成・完了".into(), kind: LoopNodeKind::End, body: "完了。".into(), target_ref: None, command: None, frame_id: None, position: None },
        ],
        edges: vec![
            LoopEdge { id: "e1".into(), from: "start".into(), to: "ctx".into(), label: None, is_feedback: false },
            LoopEdge { id: "e2".into(), from: "ctx".into(), to: "architect".into(), label: None, is_feedback: false },
            LoopEdge { id: "e3".into(), from: "architect".into(), to: "worker".into(), label: None, is_feedback: false },
            LoopEdge { id: "e4".into(), from: "worker".into(), to: "verifier".into(), label: None, is_feedback: false },
            LoopEdge { id: "e5".into(), from: "verifier".into(), to: "gate".into(), label: None, is_feedback: false },
            LoopEdge { id: "e6".into(), from: "gate".into(), to: "worker".into(), label: Some("failed".into()), is_feedback: true },
            LoopEdge { id: "e7".into(), from: "gate".into(), to: "critic".into(), label: Some("passed".into()), is_feedback: false },
            LoopEdge { id: "e8".into(), from: "critic".into(), to: "worker".into(), label: Some("must fix".into()), is_feedback: true },
            LoopEdge { id: "e9".into(), from: "critic".into(), to: "approve".into(), label: Some("lgtm".into()), is_feedback: false },
            LoopEdge { id: "e10".into(), from: "approve".into(), to: "done".into(), label: None, is_feedback: false },
        ],
        loop_frames: vec![LoopFrame {
            id: "worker_verifier_loop".into(),
            label: "Worker × Verifier 隔離ループ".into(),
            node_ids: vec!["worker".into(), "verifier".into(), "gate".into()],
            max_iterations: 6,
            exit_condition: "全テスト・Lint通過 かつ Verifier OK".into(),
            context_isolation: ContextIsolationMode::FreshSubagent,
            progress_file: ".harness/progress/spec-to-pr.md".into(),
            escalation_target: "6回超過時は進捗台帳を残して HumanGate へエスカレーション".into(),
        }],
        compiled_command_path: None,
        compiled_gate_script_path: None,
        raw_content: String::new(),
    };
    g.raw_content = serialize_workflow_md(&g);
    g
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrips_workflow_without_losing_step_bodies_or_loop_frames() {
        let tpl = builtin_templates().into_iter().next().unwrap();
        let md = serialize_workflow_md(&tpl);
        let reparsed = parse_workflow_md(&tpl.rel_path, &md);
        assert_eq!(reparsed.name, tpl.name);
        assert_eq!(reparsed.nodes.len(), tpl.nodes.len());
        assert_eq!(reparsed.edges.len(), tpl.edges.len());
        assert_eq!(reparsed.loop_frames.len(), 1);
        assert_eq!(reparsed.loop_frames[0].max_iterations, 5);
        assert!(reparsed.edges.iter().any(|e| e.is_feedback));
        let gate = reparsed.nodes.iter().find(|n| n.id == "gate").unwrap();
        assert_eq!(gate.kind, LoopNodeKind::ScriptGate);
        assert_eq!(gate.command.as_deref(), Some("pnpm lint && pnpm test"));
    }
}
