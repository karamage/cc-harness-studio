//! claude の引数。ここがセキュリティの境界なので、書き込みのツールを決して足さない。
//! ファイルを書くのは常にアプリ（`hc_core::apply`）で、Claude は提案を JSON で返すだけ。
use hc_core::model::ModelChoice;
use std::path::Path;

/// 作業ディレクトリの外を遮断し、手元にしか無い秘密情報を読ませない。
/// 読まれたファイルは外部の API に送られるため。
/// `**/x` は作業ディレクトリ（空の一時ディレクトリ）からの相対になり `--add-dir` に効かないので、
/// 必ず絶対パスの形 `//**/x` で書く。
pub const LOCKDOWN_SETTINGS: &str = r#"{"permissions":{"blockReadsOutsideWorkingDirectories":true,"blockWritesOutsideWorkingDirectories":true,"deny":["Read(//**/.env)","Read(//**/.env.*)","Read(//**/*.pem)","Read(//**/*.key)","Read(//**/*.p12)","Read(//**/id_rsa*)","Read(//**/id_ed25519*)","Read(//**/.aws/**)","Read(//**/.ssh/**)","Read(//**/.npmrc)","Read(//**/.netrc)","Read(//**/credentials*)","Read(//**/secrets*)","Read(//**/CLAUDE.local.md)"]}}"#;

/// `repo` が None なら、ファイルを読まずに答えるだけの実行にする。
pub fn claude_args(prompt: &str, schema: &str, repo: Option<&Path>, model: ModelChoice) -> Vec<String> {
    let tools = if repo.is_some() { "Read,Grep,Glob" } else { "" };
    let mut args: Vec<String> = [
        "-p",
        prompt,
        "--restricted",
        "--strict-mcp-config",
        "--tools",
        tools,
        "--permission-mode",
        "dontAsk",
        "--settings",
        LOCKDOWN_SETTINGS,
        "--no-session-persistence",
        "--json-schema",
        schema,
        "--output-format",
        "stream-json",
        "--verbose",
    ]
    .map(String::from)
    .to_vec();
    if let Some(repo) = repo {
        args.extend(["--allowedTools".into(), tools.into()]);
        args.extend(["--add-dir".into(), repo.display().to_string()]);
    }
    if let Some(alias) = model.cli_alias() {
        args.extend(["--model".into(), alias.into()]);
    }
    args
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn args_are_read_only() {
        let a = claude_args("p", "{}", Some(Path::new("/r")), ModelChoice::Default);
        let joined = a.join(" ");
        assert!(joined.contains("--restricted --strict-mcp-config"));
        assert!(joined.contains("--tools Read,Grep,Glob"));
        assert!(joined.contains("--allowedTools Read,Grep,Glob"));
        assert!(joined.contains("--permission-mode dontAsk"));
        assert!(joined.contains("--no-session-persistence"));
        assert!(joined.contains("--add-dir /r"));
        let without_settings: Vec<_> = a.iter().filter(|x| *x != LOCKDOWN_SETTINGS).collect();
        for banned in ["Write", "Edit", "Bash", "WebFetch"] {
            assert!(!without_settings.iter().any(|x| x.contains(banned)), "{banned}");
        }
        assert!(!a.contains(&"--model".to_string()));
        let a = claude_args("p", "{}", None, ModelChoice::Sonnet);
        assert!(!a.contains(&"--add-dir".to_string()));
        let tools_at = a.iter().position(|x| x == "--tools").unwrap();
        assert_eq!(a[tools_at + 1], "");
        assert_eq!(a[a.len() - 2..], ["--model".to_string(), "sonnet".to_string()]);
    }
}
