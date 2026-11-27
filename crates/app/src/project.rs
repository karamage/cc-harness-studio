//! 開いているリポジトリの静的な情報。走査、検査、目安の点数をまとめて持つ。
use hc_core::lint::{baseline, lint};
use hc_core::model::{Finding, Item, Kind, Scores};
use hc_core::scan::{Scan, scan};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

pub struct Project {
    pub root: PathBuf,
    pub name: String,
    pub scan: Scan,
    pub findings: Vec<Finding>,
    pub baseline: Scores,
    pub branch: Option<String>,
}

impl Project {
    pub fn load(root: &Path) -> Project {
        let scan = scan(root);
        let findings = lint(&scan);
        let baseline = baseline(&scan, &findings);
        Project {
            root: root.to_path_buf(),
            name: root.file_name().map_or_else(|| root.display().to_string(), |n| n.to_string_lossy().into_owned()),
            scan,
            findings,
            baseline,
            branch: hc_core::git_branch(root),
        }
    }

    pub fn items(&self) -> &[Item] {
        &self.scan.inventory.items
    }

    /// ワークフローのノードから呼べる名前。
    pub fn known_refs(&self) -> HashSet<String> {
        self.items()
            .iter()
            .filter(|i| matches!(i.kind, Kind::Skill | Kind::Agent | Kind::Command))
            .flat_map(|i| {
                let mut v = vec![i.name.clone()];
                if let Some(dir) = i.path.rsplit('/').nth(1) {
                    v.push(dir.to_string());
                }
                v
            })
            .collect()
    }

    pub fn item_for_ref(&self, name: &str) -> Option<&Item> {
        self.items().iter().find(|i| matches!(i.kind, Kind::Skill | Kind::Agent | Kind::Command) && (i.name == name || i.path.contains(&format!("/{name}/"))))
    }

    pub fn findings_for(&self, path: &str) -> Vec<&Finding> {
        self.findings.iter().filter(|f| f.path.as_deref() == Some(path)).collect()
    }

    pub fn errors_for(&self, path: &str) -> usize {
        self.findings.iter().filter(|f| f.path.as_deref() == Some(path) && f.severity == hc_core::model::Severity::Error).count()
    }

    pub fn read(&self, rel: &str) -> String {
        std::fs::read_to_string(self.root.join(rel)).unwrap_or_default()
    }

    /// 新しいワークフローのパス。既にあれば番号を付ける。
    pub fn fresh_workflow_path(&self, slug: &str) -> String {
        let base = format!(".harness/workflows/{slug}");
        let mut p = format!("{base}.md");
        let mut n = 2;
        while self.root.join(&p).exists() {
            p = format!("{base}-{n}.md");
            n += 1;
        }
        p
    }
}
