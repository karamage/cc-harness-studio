//! 設定と解析結果の保存。`~/.config/cc-harness-code/`（`CC_HARNESS_HOME` で変えられる）。
use crate::model::{Analysis, Journal, Settings};
use serde::Serialize;
use serde::de::DeserializeOwned;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

pub struct Store {
    root: PathBuf,
}

impl Store {
    pub fn new(root: PathBuf) -> Store {
        Store { root }
    }

    pub fn default_root() -> PathBuf {
        if let Ok(p) = std::env::var("CC_HARNESS_HOME") {
            return PathBuf::from(p);
        }
        let home = std::env::var("HOME").map_or_else(|_| PathBuf::from("."), PathBuf::from);
        home.join(".config").join("cc-harness-code")
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// リポジトリごとの保存先。パスの hash で分ける。
    pub fn repo_dir(&self, repo: &Path) -> PathBuf {
        let digest = Sha256::digest(repo.to_string_lossy().as_bytes());
        let hex: String = digest.iter().take(8).map(|b| format!("{b:02x}")).collect();
        let name = repo.file_name().map_or("repo".into(), |n| n.to_string_lossy().into_owned());
        let safe: String = name.chars().map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).collect();
        self.root.join("repos").join(format!("{safe}-{hex}"))
    }

    fn read<T: DeserializeOwned>(&self, path: &Path) -> Option<T> {
        let text = std::fs::read_to_string(path).ok()?;
        serde_json::from_str(&text).ok()
    }

    fn write<T: Serialize>(&self, path: &Path, value: &T) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let text = serde_json::to_string_pretty(value).map_err(std::io::Error::other)?;
        // 途中で落ちても壊れないよう、一時ファイルに書いてから置き換える
        let tmp = path.with_extension("tmp");
        std::fs::write(&tmp, text)?;
        std::fs::rename(tmp, path)
    }

    pub fn load_settings(&self) -> Settings {
        self.read(&self.root.join("settings.json")).unwrap_or_else(|| Settings {
            evolve_target: 85,
            evolve_rounds: 3,
            ..Default::default()
        })
    }

    pub fn save_settings(&self, s: &Settings) -> std::io::Result<()> {
        self.write(&self.root.join("settings.json"), s)
    }

    pub fn load_analysis(&self, repo: &Path) -> Option<Analysis> {
        self.read(&self.repo_dir(repo).join("analysis.json"))
    }

    pub fn save_analysis(&self, repo: &Path, a: &Analysis) -> std::io::Result<()> {
        self.write(&self.repo_dir(repo).join("analysis.json"), a)
    }

    pub fn load_journal(&self, repo: &Path) -> Journal {
        self.read(&self.repo_dir(repo).join("journal.json")).unwrap_or_default()
    }

    pub fn save_journal(&self, repo: &Path, j: &Journal) -> std::io::Result<()> {
        self.write(&self.repo_dir(repo).join("journal.json"), j)
    }

    pub fn backups_dir(&self, repo: &Path) -> PathBuf {
        self.repo_dir(repo).join("backups")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Round, Scores};

    #[test]
    fn saves_and_loads_per_repo() {
        let dir = tempfile::tempdir().unwrap();
        let s = Store::new(dir.path().to_path_buf());
        assert_eq!(s.load_settings().evolve_target, 85);
        let repo = Path::new("/x/my repo");
        assert!(s.load_analysis(repo).is_none());
        let a = Analysis { summary: "hi".into(), ..Default::default() };
        s.save_analysis(repo, &a).unwrap();
        assert_eq!(s.load_analysis(repo).unwrap().summary, "hi");
        assert!(s.load_analysis(Path::new("/x/other")).is_none());
        let mut j = Journal::default();
        j.rounds.push(Round { index: 1, started_at: 0, scores: Scores { context: 50, ..Default::default() }, summary: String::new(), proposals: vec![], backup: None });
        s.save_journal(repo, &j).unwrap();
        assert_eq!(s.load_journal(repo).rounds.len(), 1);
        assert!(s.repo_dir(repo).to_string_lossy().contains("my_repo-"));
    }
}
