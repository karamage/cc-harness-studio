//! コマンドライン引数。撮影と動作確認のための入口も兼ねる。
use std::path::PathBuf;

#[derive(Debug, Default, Clone)]
pub struct Args {
    pub open: Option<PathBuf>,
    pub data_dir: Option<PathBuf>,
    /// 撮影用に開く画面（atlas / insights / evolve / editor / split / preview / flow / palette / new-workflow）
    pub demo: Option<String>,
    /// demo で開くファイル（リポジトリからの相対パス）
    pub file: Option<String>,
    /// 画面を出さずに監査して保存する
    pub audit: Option<PathBuf>,
    /// 画面を出さずにワークフローを生成して標準出力へ出す
    pub generate: Option<(PathBuf, String)>,
    pub model: Option<String>,
}

pub fn parse_args(mut it: impl Iterator<Item = String>) -> Args {
    let mut a = Args::default();
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--open" => a.open = it.next().map(PathBuf::from),
            "--data-dir" => a.data_dir = it.next().map(PathBuf::from),
            "--demo" => a.demo = it.next(),
            "--file" => a.file = it.next(),
            "--audit" => a.audit = it.next().map(PathBuf::from),
            "--generate" => {
                if let (Some(repo), Some(goal)) = (it.next(), it.next()) {
                    a.generate = Some((PathBuf::from(repo), goal));
                }
            }
            "--model" => a.model = it.next(),
            other if a.open.is_none() && !other.starts_with('-') => a.open = Some(PathBuf::from(other)),
            _ => {}
        }
    }
    a
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_known_flags_and_positional_repo() {
        let a = parse_args(["--demo", "flow", "--file", "x.md", "/repo"].map(String::from).into_iter());
        assert_eq!(a.demo.as_deref(), Some("flow"));
        assert_eq!(a.file.as_deref(), Some("x.md"));
        assert_eq!(a.open, Some(PathBuf::from("/repo")));
        let a = parse_args(["--generate", "/r", "goal"].map(String::from).into_iter());
        assert_eq!(a.generate, Some((PathBuf::from("/r"), "goal".into())));
    }
}
