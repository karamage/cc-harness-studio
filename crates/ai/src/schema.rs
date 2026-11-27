//! 出力の JSON Schema と検証。AI の出力はそのまま信じず、ここで型と範囲を確かめる。
use hc_core::apply::allowed;
use hc_core::model::{Analysis, Axis, Finding, Proposal, ProposalStatus, Scores, Severity};
use hc_core::workflow::{Direction, Edge, EdgeStyle, Node, NodeKind, Workflow};
use serde_json::Value;
use std::collections::HashSet;

#[derive(Debug, PartialEq)]
pub struct InvalidOutput(pub String);

pub const AUDIT_SCHEMA: &str = r#"{
  "type": "object",
  "additionalProperties": false,
  "required": ["summary", "stack", "recurring_tasks", "scores", "strengths", "findings", "proposals"],
  "properties": {
    "summary": {"type": "string"},
    "stack": {"type": "array", "items": {"type": "string"}},
    "recurring_tasks": {"type": "array", "items": {"type": "string"}},
    "scores": {
      "type": "object",
      "additionalProperties": false,
      "required": ["context", "skills", "workflows", "feedback", "safety"],
      "properties": {
        "context": {"type": "integer"},
        "skills": {"type": "integer"},
        "workflows": {"type": "integer"},
        "feedback": {"type": "integer"},
        "safety": {"type": "integer"}
      }
    },
    "strengths": {"type": "array", "items": {"type": "string"}},
    "findings": {
      "type": "array",
      "items": {
        "type": "object",
        "additionalProperties": false,
        "required": ["severity", "axis", "title", "detail", "path"],
        "properties": {
          "severity": {"enum": ["info", "warn", "error"]},
          "axis": {"enum": ["context", "skills", "workflows", "feedback", "safety"]},
          "title": {"type": "string"},
          "detail": {"type": "string"},
          "path": {"type": "string"}
        }
      }
    },
    "proposals": {
      "type": "array",
      "items": {
        "type": "object",
        "additionalProperties": false,
        "required": ["title", "rationale", "axis", "path", "content", "impact"],
        "properties": {
          "title": {"type": "string"},
          "rationale": {"type": "string"},
          "axis": {"enum": ["context", "skills", "workflows", "feedback", "safety"]},
          "path": {"type": "string"},
          "content": {"type": "string"},
          "impact": {"type": "integer"}
        }
      }
    }
  }
}"#;

pub const WORKFLOW_SCHEMA: &str = r#"{
  "type": "object",
  "additionalProperties": false,
  "required": ["name", "description", "file_slug", "direction", "nodes", "edges"],
  "properties": {
    "name": {"type": "string"},
    "description": {"type": "string"},
    "file_slug": {"type": "string"},
    "direction": {"enum": ["TD", "LR"]},
    "nodes": {
      "type": "array",
      "items": {
        "type": "object",
        "additionalProperties": false,
        "required": ["id", "kind", "label", "body"],
        "properties": {
          "id": {"type": "string"},
          "kind": {"enum": ["terminal", "step", "decision", "skill", "agent", "context", "loop", "human"]},
          "label": {"type": "string"},
          "body": {"type": "string"}
        }
      }
    },
    "edges": {
      "type": "array",
      "items": {
        "type": "object",
        "additionalProperties": false,
        "required": ["from", "to", "label"],
        "properties": {
          "from": {"type": "string"},
          "to": {"type": "string"},
          "label": {"type": "string"}
        }
      }
    }
  }
}"#;

pub const IMPROVE_SCHEMA: &str = r#"{
  "type": "object",
  "additionalProperties": false,
  "required": ["summary", "content"],
  "properties": {
    "summary": {"type": "string"},
    "content": {"type": "string"}
  }
}"#;

const MAX_CONTENT: usize = 40_000;

fn s(v: &Value, key: &str) -> String {
    v[key].as_str().unwrap_or("").trim().to_string()
}

fn strings(v: &Value, key: &str, max: usize) -> Vec<String> {
    v[key]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|x| x.as_str().map(|s| s.trim().to_string()))
        .filter(|s| !s.is_empty())
        .take(max)
        .collect()
}

fn axis(v: &Value) -> Option<Axis> {
    Axis::from_slug(v.as_str()?)
}

/// 監査の出力を確かめる。書けないパスへの提案は Blocked にして残す（理由が分かるように）。
pub fn validate_audit(raw: &Value) -> Result<Analysis, InvalidOutput> {
    let summary = s(raw, "summary");
    if summary.is_empty() {
        return Err(InvalidOutput("summary が空です".into()));
    }
    let sc = &raw["scores"];
    let mut scores = Scores::default();
    for a in Axis::ALL {
        let v = sc[a.slug()].as_u64().ok_or_else(|| InvalidOutput(format!("scores.{} がありません", a.slug())))?;
        scores.set(a, v.min(100) as u32);
    }
    let findings: Vec<Finding> = raw["findings"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|f| {
            let severity = match f["severity"].as_str()? {
                "error" => Severity::Error,
                "warn" => Severity::Warn,
                _ => Severity::Info,
            };
            let title = s(f, "title");
            if title.is_empty() {
                return None;
            }
            let path = s(f, "path");
            Some(Finding {
                severity,
                axis: axis(&f["axis"]).unwrap_or(Axis::Context),
                title,
                detail: s(f, "detail"),
                path: (!path.is_empty()).then_some(path),
                line: None,
                rule: None,
            })
        })
        .take(12)
        .collect();
    let mut seen_paths: HashSet<String> = HashSet::new();
    let proposals: Vec<Proposal> = raw["proposals"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
        .filter_map(|(i, p)| {
            let path = s(p, "path").trim_start_matches("./").to_string();
            let content = p["content"].as_str().unwrap_or("").to_string();
            if path.is_empty() || content.trim().is_empty() || content.len() > MAX_CONTENT {
                return None;
            }
            // 同じファイルへの提案が 2 つあると、後の適用が前を上書きする。最初だけ残す
            if !seen_paths.insert(path.clone()) {
                return None;
            }
            let status = if allowed(&path).is_ok() { ProposalStatus::Pending } else { ProposalStatus::Blocked };
            let content = if content.ends_with('\n') { content } else { content + "\n" };
            Some(Proposal {
                id: format!("p{}", i + 1),
                title: s(p, "title"),
                rationale: s(p, "rationale"),
                axis: axis(&p["axis"]).unwrap_or(Axis::Context),
                path,
                content,
                impact: p["impact"].as_u64().unwrap_or(0).min(40) as u32,
                status,
            })
        })
        .take(6)
        .collect();
    Ok(Analysis {
        summary,
        stack: strings(raw, "stack", 12),
        recurring_tasks: strings(raw, "recurring_tasks", 10),
        scores,
        strengths: strings(raw, "strengths", 6),
        findings,
        proposals,
        ..Default::default()
    })
}

pub struct GeneratedWorkflow {
    pub workflow: Workflow,
    pub slug: String,
}

pub fn validate_workflow(raw: &Value) -> Result<GeneratedWorkflow, InvalidOutput> {
    let mut wf = Workflow {
        name: s(raw, "name"),
        description: s(raw, "description"),
        direction: if raw["direction"].as_str() == Some("LR") { Direction::LR } else { Direction::TD },
        ..Default::default()
    };
    if wf.name.is_empty() {
        return Err(InvalidOutput("name が空です".into()));
    }
    let mut ids: HashSet<String> = HashSet::new();
    for n in raw["nodes"].as_array().into_iter().flatten() {
        let id = s(n, "id");
        if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') || !ids.insert(id.clone()) {
            return Err(InvalidOutput(format!("ノードの id が不正か重複しています: {id}")));
        }
        let kind = n["kind"].as_str().and_then(NodeKind::from_slug).unwrap_or(NodeKind::Step);
        let label = s(n, "label");
        wf.nodes.push(Node { id, kind, label, body: s(n, "body"), pos: None });
    }
    if wf.nodes.len() < 2 {
        return Err(InvalidOutput("ノードが 2 つ以上必要です".into()));
    }
    for e in raw["edges"].as_array().into_iter().flatten() {
        let (from, to) = (s(e, "from"), s(e, "to"));
        if !ids.contains(&from) || !ids.contains(&to) {
            return Err(InvalidOutput(format!("辺が存在しないノードを指しています: {from} -> {to}")));
        }
        wf.edges.push(Edge { from, to, label: s(e, "label"), style: EdgeStyle::Solid });
    }
    let slug: String = s(raw, "file_slug")
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
        .collect::<String>()
        .to_lowercase();
    let slug = if slug.is_empty() { "workflow".to_string() } else { slug };
    Ok(GeneratedWorkflow { workflow: wf, slug })
}

pub fn validate_improve(raw: &Value) -> Result<(String, String), InvalidOutput> {
    let content = raw["content"].as_str().unwrap_or("").to_string();
    if content.trim().is_empty() {
        return Err(InvalidOutput("content が空です".into()));
    }
    if content.len() > MAX_CONTENT {
        return Err(InvalidOutput("content が長すぎます".into()));
    }
    let content = if content.ends_with('\n') { content } else { content + "\n" };
    Ok((s(raw, "summary"), content))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn audit_json() -> Value {
        json!({
            "summary": "s",
            "stack": ["Rust", ""],
            "recurring_tasks": ["release"],
            "scores": {"context": 70, "skills": 140, "workflows": 20, "feedback": 50, "safety": 60},
            "strengths": [],
            "findings": [{"severity": "error", "axis": "skills", "title": "t", "detail": "d", "path": ""}],
            "proposals": [
                {"title": "a", "rationale": "r", "axis": "context", "path": "./AGENTS.md", "content": "x", "impact": 10},
                {"title": "b", "rationale": "r", "axis": "context", "path": "src/main.rs", "content": "y", "impact": 99},
                {"title": "c", "rationale": "r", "axis": "context", "path": "AGENTS.md", "content": "dup", "impact": 1},
                {"title": "d", "rationale": "r", "axis": "context", "path": ".harness/workflows/w.md", "content": "", "impact": 1}
            ]
        })
    }

    #[test]
    fn audit_is_clamped_and_unsafe_paths_are_blocked() {
        let a = validate_audit(&audit_json()).unwrap();
        assert_eq!(a.scores.skills, 100);
        assert_eq!(a.stack, vec!["Rust"]);
        assert_eq!(a.findings[0].path, None);
        assert_eq!(a.proposals.len(), 2);
        assert_eq!(a.proposals[0].path, "AGENTS.md");
        assert_eq!(a.proposals[0].content, "x\n");
        assert_eq!(a.proposals[0].status, ProposalStatus::Pending);
        assert_eq!(a.proposals[1].status, ProposalStatus::Blocked);
        assert_eq!(a.proposals[1].impact, 40);
        let mut bad = audit_json();
        bad["scores"]["safety"] = Value::Null;
        assert!(validate_audit(&bad).is_err());
    }

    #[test]
    fn workflow_requires_valid_graph() {
        let ok = json!({"name": "n", "description": "d", "file_slug": "My-Flow!", "direction": "LR",
            "nodes": [{"id": "a", "kind": "terminal", "label": "A", "body": ""}, {"id": "b", "kind": "weird", "label": "B", "body": "do"}],
            "edges": [{"from": "a", "to": "b", "label": ""}]});
        let g = validate_workflow(&ok).unwrap();
        assert_eq!(g.slug, "my-flow");
        assert_eq!(g.workflow.direction, Direction::LR);
        assert_eq!(g.workflow.nodes[1].kind, NodeKind::Step);
        let mut bad = ok.clone();
        bad["edges"][0]["to"] = json!("zzz");
        assert!(validate_workflow(&bad).is_err());
        let mut dup = ok;
        dup["nodes"][1]["id"] = json!("a");
        assert!(validate_workflow(&dup).is_err());
    }
}
