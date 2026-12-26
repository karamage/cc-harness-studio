//! 生成するシェルスクリプトへ文字列を安全に埋め込むための補助関数。

/// 文字列をシングルクォートで囲み、シェルに展開・実行されない 1 語にする。
pub(crate) fn sh_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}

/// ファイル指定（`src/**/*.ts` など）を `grep -E` 用の正規表現に変換する。
///
/// `*` と `?` は `/` をまたがず、`**` はまたぐ。パスは絶対パスで渡されることがあるので、
/// 途中のディレクトリ境界からの一致も認める。ディレクトリに一致した場合はその配下も含む。
pub(crate) fn path_glob_to_ere(glob: &str) -> String {
    let body = glob.trim_start_matches("./").trim_matches('/');
    let mut out = String::from("(^|/)");
    let mut chars = body.chars().peekable();
    let mut brace_depth = 0usize;
    while let Some(ch) = chars.next() {
        match ch {
            '*' if chars.peek() == Some(&'*') => {
                while chars.peek() == Some(&'*') {
                    chars.next();
                }
                // `**/` は 0 階層にも一致する
                if chars.peek() == Some(&'/') {
                    chars.next();
                    out.push_str("(.*/)?");
                } else {
                    out.push_str(".*");
                }
            }
            '*' => out.push_str("[^/]*"),
            '?' => out.push_str("[^/]"),
            '{' if body.contains('}') => {
                brace_depth += 1;
                out.push('(');
            }
            '}' if brace_depth > 0 => {
                brace_depth -= 1;
                out.push(')');
            }
            ',' if brace_depth > 0 => out.push('|'),
            // `]` と `}` は、開き括弧をエスケープしてあればそのままで文字として扱われる
            '.' | '+' | '(' | ')' | '[' | '{' | '^' | '$' | '|' | '\\' => {
                out.push('\\');
                out.push(ch);
            }
            _ => out.push(ch),
        }
    }
    // 閉じていない `{` があっても、正規表現として壊れないようにする
    out.push_str(&")".repeat(brace_depth));
    out.push_str("(/.*)?$");
    out
}
