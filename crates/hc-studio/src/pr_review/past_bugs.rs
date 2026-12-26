//! 過去の障害・バグを静的チェックで防ぐ観点。
//!
//! レビュー指摘は「マージ前に人が気づいた問題」しか含まない。ここではマージ前に気づけず、
//! 後から直すことになったバグ修正 PR・障害対応 PR・リバート PR を見つけ、
//! 直した原因の種類ごとに、同じ原因のコードを止める静的チェック案へ結び付ける。

use super::analyzer::{compute_priority_score, make_excerpt, priority_label};
use super::model::{
    Mechanizability, MechanismKind, PatternCategory, RawPullRequest, RecurringPattern,
    RepoCheckInventory, ReviewSignal, SignalSource,
};
use hc_core::i18n::tr;
use regex::Regex;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::LazyLock;

/// 障害・バグ由来パターンの ID 接頭辞。後ろに原因の種類のキーが続く。
pub const PAST_BUG_PATTERN_PREFIX: &str = "pat-bug-";
/// PR の記載から原因を読み取れなかったもののキー。
const UNCLASSIFIED_KEY: &str = "unclassified";

/// シグナル本文に付ける見出し。英語表示では `localize` が置き換える。
pub(super) const CHANGED_FILES_LABEL: &str = "変更ファイル: ";
pub(super) const CAUSE_LABEL: &str = "原因: ";
pub(super) const RELATED_ISSUE_LABEL: &str = "関連 Issue #";

const RUST: &str = "Rust";
const TS: &str = "TypeScript / JavaScript";
const PYTHON: &str = "Python";
const GO: &str = "Go";

/// 日本語と英語の固定文。
struct Text {
    ja: &'static str,
    en: &'static str,
}

impl Text {
    fn get(&self) -> &'static str {
        tr(self.ja, self.en)
    }
}

const fn text(ja: &'static str, en: &'static str) -> Text {
    Text { ja, en }
}

/// コマンドや設定だけで、言語によらない文字列。
const fn same(s: &'static str) -> Text {
    Text { ja: s, en: s }
}

/// 静的チェックで防ぐ観点で分けた、バグの原因の種類。
struct BugClass {
    key: &'static str,
    title: Text,
    category: PatternCategory,
    mechanizability: Mechanizability,
    mechanism: MechanismKind,
    terms: &'static [&'static str],
    /// 何を静的に検出でき、何が残るか。
    rationale: Text,
    /// 言語ごとのチェック案。リポジトリで検出した言語の分だけ使う。
    checks: &'static [(&'static str, Text)],
    /// 言語によらないチェック案。
    common_check: Text,
}

/// 同点の場合は先に書いたものを優先するため、具体的な原因から順に並べる。
const BUG_CLASSES: &[BugClass] = &[
    BugClass {
        key: "migration",
        title: text("マイグレーション・後方互換性の破壊", "Broken migration or backward compatibility"),
        category: PatternCategory::SchemaMigration,
        mechanizability: Mechanizability::FullAuto,
        mechanism: MechanismKind::CiCheck,
        terms: &[
            "マイグレーション", "migration", "not null", "alter table", "カラム追加", "カラム削除",
            "後方互換", "backward compat",
        ],
        rationale: text(
            "DEFAULT なしの NOT NULL 追加やロックを伴う変更は SQL を見るだけで見つかります。",
            "Adding NOT NULL without DEFAULT and changes that take locks can be found just by looking at the SQL.",
        ),
        checks: &[],
        common_check: text(
            "# PostgreSQL の場合: 危険な DDL を CI で検出する\nnpx squawk-cli db/migrations/*.sql",
            "# For PostgreSQL: detect dangerous DDL in CI\nnpx squawk-cli db/migrations/*.sql",
        ),
    },
    BugClass {
        key: "config",
        title: text("環境変数・設定の漏れ", "Missing environment variables or configuration"),
        category: PatternCategory::SchemaMigration,
        mechanizability: Mechanizability::SemiAuto,
        mechanism: MechanismKind::CiCheck,
        terms: &[
            "環境変数", "env var", "environment variable", ".env", "設定漏れ", "設定ミス",
            "missing config", "misconfig",
        ],
        rationale: text(
            "コードが使う環境変数と設定テンプレートのズレは機械で比べられます。本番の値が正しいかまでは分からないので別に確認してください。",
            "A machine can compare the environment variables used in code with the config template. It cannot tell whether production values are correct, so verify those separately.",
        ),
        checks: &[
            (TS, text(
                "# process.env.X のうち .env.example にない名前を検出する\ngit grep -hoE 'process\\.env\\.[A-Z0-9_]+' -- '*.ts' '*.tsx' '*.js' | sed 's/.*\\.//' | sort -u > /tmp/used-env\ngrep -oE '^[A-Z0-9_]+' .env.example | sort -u > /tmp/known-env\ntest -z \"$(comm -23 /tmp/used-env /tmp/known-env | tee /dev/stderr)\"",
                "# Detect process.env.X names that are missing from .env.example\ngit grep -hoE 'process\\.env\\.[A-Z0-9_]+' -- '*.ts' '*.tsx' '*.js' | sed 's/.*\\.//' | sort -u > /tmp/used-env\ngrep -oE '^[A-Z0-9_]+' .env.example | sort -u > /tmp/known-env\ntest -z \"$(comm -23 /tmp/used-env /tmp/known-env | tee /dev/stderr)\"",
            )),
            (RUST, text(
                "# env::var(\"X\") のうち .env.example にない名前を検出する\ngit grep -hoE 'env::var(_os)?\\(\"[A-Z0-9_]+\"' -- '*.rs' | sed -E 's/.*\"([A-Z0-9_]+)\"/\\1/' | sort -u > /tmp/used-env\ngrep -oE '^[A-Z0-9_]+' .env.example | sort -u > /tmp/known-env\ntest -z \"$(comm -23 /tmp/used-env /tmp/known-env | tee /dev/stderr)\"",
                "# Detect env::var(\"X\") names that are missing from .env.example\ngit grep -hoE 'env::var(_os)?\\(\"[A-Z0-9_]+\"' -- '*.rs' | sed -E 's/.*\"([A-Z0-9_]+)\"/\\1/' | sort -u > /tmp/used-env\ngrep -oE '^[A-Z0-9_]+' .env.example | sort -u > /tmp/known-env\ntest -z \"$(comm -23 /tmp/used-env /tmp/known-env | tee /dev/stderr)\"",
            )),
        ],
        common_check: text(
            "# コードが参照する環境変数名を抽出し、設定テンプレートにない名前があれば CI を失敗させる",
            "# Extract the environment variable names used in code, and fail CI if any is missing from the config template",
        ),
    },
    BugClass {
        key: "security",
        title: text("認可漏れ・入力検証漏れ", "Missing authorization or input validation"),
        category: PatternCategory::Security,
        mechanizability: Mechanizability::SemiAuto,
        mechanism: MechanismKind::CiCheck,
        terms: &[
            "認可", "権限チェック", "権限漏れ", "他テナント", "sql injection", "sqlインジェクション",
            "sql インジェクション", "xss", "csrf", "脆弱性", "vulnerability", "unauthorized",
            "permission check", "情報漏",
        ],
        rationale: text(
            "SQL の文字列連結や認可関数の呼び忘れは静的に見つかります。認可の条件が正しいかはテストで確かめるしかありません。",
            "SQL built by string concatenation and missing calls to authorization functions can be found statically. Only tests can confirm that the authorization conditions are correct.",
        ),
        checks: &[
            (PYTHON, text(
                "# 文字列連結で組み立てた SQL を禁止する\nruff check --extend-select S608 .",
                "# Forbid SQL built by string concatenation\nruff check --extend-select S608 .",
            )),
            (GO, text("# .golangci.yml で有効にする\ngosec", "# Enable in .golangci.yml\ngosec")),
        ],
        common_check: text(
            "# 既知の危険なパターンを検出する。認可関数の呼び忘れは、このリポジトリ用の Semgrep ルールを追加する\nsemgrep scan --config p/security-audit --error",
            "# Detect known dangerous patterns. For missing calls to authorization functions, add a Semgrep rule specific to this repository\nsemgrep scan --config p/security-audit --error",
        ),
    },
    BugClass {
        key: "datetime",
        title: text("日付・タイムゾーンの扱いの誤り", "Date or time zone mistakes"),
        category: PatternCategory::BusinessLogic,
        mechanizability: Mechanizability::SemiAuto,
        mechanism: MechanismKind::LinterRule,
        terms: &[
            "タイムゾーン", "timezone", "time zone", "utc", "jst", "日本時間", "日付", "日時",
            "月初", "月末", "うるう", "daylight saving",
        ],
        rationale: text(
            "タイムゾーンなしの日時生成は Linter で禁止できます。月末や締め日のルールは境界値テストで確かめてください。",
            "A linter can forbid creating dates without a time zone. Check month-end and cutoff date rules with boundary tests.",
        ),
        checks: &[
            (TS, text(
                "// ESLint: 日時の生成を共通関数に限定する（共通関数のファイルだけ除外する）\n\"no-restricted-syntax\": [\"error\", {\n  \"selector\": \"NewExpression[callee.name='Date'][arguments.length=0]\",\n  \"message\": \"タイムゾーンを扱う共通関数を使ってください\"\n}]",
                "// ESLint: create dates only through a shared function (exclude only that function's file)\n\"no-restricted-syntax\": [\"error\", {\n  \"selector\": \"NewExpression[callee.name='Date'][arguments.length=0]\",\n  \"message\": \"Use the shared function that handles time zones\"\n}]",
            )),
            (RUST, text(
                "# clippy.toml: 端末の時刻帯に依存する呼び出しを禁止する\ndisallowed-methods = [\n  { path = \"chrono::Local::now\", reason = \"Utc::now を使い、表示時に変換する\" },\n]",
                "# clippy.toml: forbid calls that depend on the machine's time zone\ndisallowed-methods = [\n  { path = \"chrono::Local::now\", reason = \"Use Utc::now and convert when displaying\" },\n]",
            )),
            (PYTHON, text(
                "# タイムゾーンなしの datetime を禁止する\nruff check --extend-select DTZ .",
                "# Forbid datetime values without a time zone\nruff check --extend-select DTZ .",
            )),
        ],
        common_check: text(
            "# タイムゾーンを指定しない日時生成を検出し、共通関数の利用に限定する",
            "# Detect dates created without a time zone and require the shared function",
        ),
    },
    BugClass {
        key: "race",
        title: text("競合・二重実行", "Race conditions or duplicate execution"),
        category: PatternCategory::ErrorHandling,
        mechanizability: Mechanizability::SemiAuto,
        mechanism: MechanismKind::LinterRule,
        terms: &[
            "競合", "レースコンディション", "race condition", "data race", "デッドロック", "deadlock",
            "二重送信", "二重登録", "二重起動", "二重実行", "重複実行", "べき等", "冪等", "idempoten",
            "同時実行", "排他",
        ],
        rationale: text(
            "静的に見つかるのはロックを持ったままの await など一部だけです。残りは一意制約と並行実行のテストで防ぎます。",
            "Static checks find only some cases, such as holding a lock across an await. Prevent the rest with unique constraints and concurrency tests.",
        ),
        checks: &[
            (RUST, same("cargo clippy --workspace --all-targets -- -D clippy::await_holding_lock")),
            (TS, same("// ESLint\n\"require-atomic-updates\": \"error\"")),
            (PYTHON, text(
                "# 参照を保持しない asyncio タスクを検出する\nruff check --extend-select RUF006 .",
                "# Detect asyncio tasks whose reference is not kept\nruff check --extend-select RUF006 .",
            )),
        ],
        common_check: text(
            "# 二重実行を防ぐ一意制約・べき等キーと、並行実行のテストを追加する",
            "# Add unique constraints or idempotency keys that prevent duplicate execution, plus concurrency tests",
        ),
    },
    BugClass {
        key: "stale-ui",
        title: text("画面状態の更新漏れ・再描画ループ", "Stale UI state or re-render loops"),
        category: PatternCategory::Performance,
        mechanizability: Mechanizability::FullAuto,
        mechanism: MechanismKind::LinterRule,
        terms: &[
            "useeffect", "usememo", "usecallback", "依存配列", "stale closure", "stale state",
            "再レンダリング", "再描画", "infinite render", "無限レンダリング",
        ],
        rationale: text(
            "React Hooks の依存配列の漏れは Linter で見つかります。",
            "A linter can find missing React Hooks dependencies.",
        ),
        checks: &[(TS, text(
            "// ESLint（eslint-plugin-react-hooks）\n\"react-hooks/rules-of-hooks\": \"error\",\n\"react-hooks/exhaustive-deps\": \"error\"",
            "// ESLint (eslint-plugin-react-hooks)\n\"react-hooks/rules-of-hooks\": \"error\",\n\"react-hooks/exhaustive-deps\": \"error\"",
        ))],
        common_check: text(
            "# 状態と依存の対応漏れを検出する Linter ルールを有効にする",
            "# Enable a linter rule that detects missing state dependencies",
        ),
    },
    BugClass {
        key: "encoding",
        title: text("文字コード・文字列境界の誤り", "Character encoding or string boundary mistakes"),
        category: PatternCategory::TypeSafety,
        mechanizability: Mechanizability::SemiAuto,
        mechanism: MechanismKind::LinterRule,
        terms: &[
            "文字化け", "エンコード", "エンコーディング", "encoding", "utf-8", "utf-16", "utf8",
            "マルチバイト", "multibyte", "char boundary", "文字境界", "サロゲート", "surrogate",
        ],
        rationale: text(
            "文字列をバイト単位で切る書き方や文字コードを省略した読み込みは Linter で見つかります。",
            "A linter can find code that slices strings by bytes or reads files without specifying the encoding.",
        ),
        checks: &[
            (RUST, same("cargo clippy --workspace --all-targets -- -D clippy::string_slice")),
            (PYTHON, text(
                "# encoding を省略した open() を検出する\nruff check --preview --extend-select PLW1514 .",
                "# Detect open() calls without encoding\nruff check --preview --extend-select PLW1514 .",
            )),
        ],
        common_check: text(
            "# 日本語・絵文字を含む入力の回帰テストを追加する",
            "# Add regression tests whose input includes non-ASCII text and emoji",
        ),
    },
    BugClass {
        key: "numeric",
        title: text("丸め・桁・計算の誤り", "Rounding, precision or calculation mistakes"),
        category: PatternCategory::BusinessLogic,
        mechanizability: Mechanizability::SemiAuto,
        mechanism: MechanismKind::LinterRule,
        terms: &[
            "丸め", "端数", "桁", "小数", "計算ロジック", "計算ミス", "計算誤り", "整数オーバーフロー",
            "integer overflow", "rounding", "nan", "ゼロ除算", "division by zero", "divide by zero",
            "浮動小数", "floating point",
        ],
        rationale: text(
            "小数での金額計算や桁落ちする型変換は Linter で見つかります。計算式が正しいかは期待値を固定したテストで確かめてください。",
            "A linter can find money calculated with floating point numbers and type conversions that lose digits. Check that formulas are correct with tests that fix the expected values.",
        ),
        checks: &[
            (RUST, text(
                "# 金額計算のクレートだけに適用する\ncargo clippy -p <金額計算のクレート> -- -D clippy::float_arithmetic -D clippy::cast_possible_truncation",
                "# Apply only to the crate that calculates money\ncargo clippy -p <money-crate> -- -D clippy::float_arithmetic -D clippy::cast_possible_truncation",
            )),
            (TS, text(
                "// ESLint: 金額計算のディレクトリだけに適用する\n\"no-restricted-syntax\": [\"error\", {\n  \"selector\": \"CallExpression[callee.name='parseFloat']\",\n  \"message\": \"金額は最小単位の整数か Decimal 型で計算してください\"\n}]",
                "// ESLint: apply only to the directory that calculates money\n\"no-restricted-syntax\": [\"error\", {\n  \"selector\": \"CallExpression[callee.name='parseFloat']\",\n  \"message\": \"Calculate money with integers in the smallest unit or a Decimal type\"\n}]",
            )),
        ],
        common_check: text(
            "# 金額計算での浮動小数の利用を検出し、期待値を固定した回帰テストを追加する",
            "# Detect floating point numbers in money calculations, and add regression tests with fixed expected values",
        ),
    },
    BugClass {
        key: "bounds",
        title: text("範囲外アクセス・境界条件の誤り", "Out-of-range access or boundary condition mistakes"),
        category: PatternCategory::TypeSafety,
        mechanizability: Mechanizability::SemiAuto,
        mechanism: MechanismKind::LinterRule,
        terms: &[
            "範囲外", "境界値", "境界条件", "off-by-one", "off by one", "out of bounds",
            "out of range", "index out", "空配列", "空の配列", "empty array", "empty list", "添字",
        ],
        rationale: text(
            "添字で取った値を確認せずに使う書き方は静的に見つかります。条件式が 1 つずれるミスは境界値テストで確かめてください。",
            "Using an indexed value without checking it can be found statically. Check off-by-one conditions with boundary tests.",
        ),
        checks: &[
            (TS, text(
                "// tsconfig.json の compilerOptions\n\"noUncheckedIndexedAccess\": true",
                "// compilerOptions in tsconfig.json\n\"noUncheckedIndexedAccess\": true",
            )),
            (RUST, same("cargo clippy --workspace -- -D clippy::indexing_slicing")),
        ],
        common_check: text("# 0 件・1 件・上限の境界値テストを追加する", "# Add boundary tests for 0 items, 1 item and the upper limit"),
    },
    BugClass {
        key: "exhaustive",
        title: text("分岐・状態の考慮漏れ", "Unhandled branches or states"),
        category: PatternCategory::TypeSafety,
        mechanizability: Mechanizability::FullAuto,
        mechanism: MechanismKind::LinterRule,
        terms: &[
            "分岐漏れ", "考慮漏れ", "考慮されて", "網羅", "未対応の", "unhandled case", "exhaustive",
            "想定外のステータス", "未知のステータス",
        ],
        rationale: text(
            "列挙型の分岐の書き漏れは網羅性チェックで見つかります。",
            "An exhaustiveness check finds missing branches for enum types.",
        ),
        checks: &[
            (TS, text(
                "// typescript-eslint（型情報を使う設定が必要）\n\"@typescript-eslint/switch-exhaustiveness-check\": \"error\"",
                "// typescript-eslint (requires type-aware configuration)\n\"@typescript-eslint/switch-exhaustiveness-check\": \"error\"",
            )),
            (RUST, text(
                "# `_ =>` で新しい列挙子を見落とす書き方を禁止する\ncargo clippy --workspace -- -D clippy::wildcard_enum_match_arm",
                "# Forbid `_ =>` arms that hide newly added variants\ncargo clippy --workspace -- -D clippy::wildcard_enum_match_arm",
            )),
            (PYTHON, text(
                "# match の最後に typing.assert_never を置き、型検査で漏れを検出する\nmypy --strict .",
                "# Put typing.assert_never at the end of match, and let the type checker find missing cases\nmypy --strict .",
            )),
            (GO, text("# .golangci.yml で有効にする\nexhaustive", "# Enable in .golangci.yml\nexhaustive")),
        ],
        common_check: text("# 状態を列挙型にし、網羅性チェックを有効にする", "# Model states as an enum and enable an exhaustiveness check"),
    },
    BugClass {
        key: "contract",
        title: text("データ形式・型の不一致", "Data format or type mismatches"),
        category: PatternCategory::TypeSafety,
        mechanizability: Mechanizability::SemiAuto,
        mechanism: MechanismKind::LinterRule,
        terms: &[
            "型不一致", "型の不一致", "型が合わ", "レスポンス形式", "スキーマ不一致", "schema mismatch",
            "type mismatch", "deserializ", "デシリアライズ", "パースエラー", "パースに失敗", "parse error",
            "json parse", "as any",
        ],
        rationale: text(
            "型検査をすり抜ける書き方は Linter で見つかります。外から届くデータは受け取る所でスキーマ検証してください。",
            "A linter can find code that bypasses type checking. Validate external data against a schema where it is received.",
        ),
        checks: &[
            (TS, text(
                "// typescript-eslint（型情報を使う設定が必要）\n\"@typescript-eslint/no-explicit-any\": \"error\",\n\"@typescript-eslint/no-unsafe-assignment\": \"error\",\n\"@typescript-eslint/no-unsafe-member-access\": \"error\"",
                "// typescript-eslint (requires type-aware configuration)\n\"@typescript-eslint/no-explicit-any\": \"error\",\n\"@typescript-eslint/no-unsafe-assignment\": \"error\",\n\"@typescript-eslint/no-unsafe-member-access\": \"error\"",
            )),
            (PYTHON, same("mypy --strict .")),
        ],
        common_check: text(
            "# API スキーマから型を生成し、生成結果と差があれば CI を失敗させる",
            "# Generate types from the API schema, and fail CI if they differ from the committed result",
        ),
    },
    BugClass {
        key: "performance",
        title: text("タイムアウト・リソース枯渇", "Timeouts or resource exhaustion"),
        category: PatternCategory::Performance,
        mechanizability: Mechanizability::SemiAuto,
        mechanism: MechanismKind::LinterRule,
        terms: &[
            "n+1", "タイムアウト", "timeout", "timed out", "メモリリーク", "memory leak",
            "out of memory", "oom", "メモリ不足", "高負荷", "slow query", "スロークエリ", "接続枯渇",
        ],
        rationale: text(
            "ループ内の await やタイムアウトなしの通信は Linter で見つかります。実際の負荷は測ってみないと分かりません。",
            "A linter can find awaits inside loops and network calls without a timeout. Actual load has to be measured.",
        ),
        checks: &[
            (TS, text(
                "// ESLint: ループ内の逐次 I/O を検出する\n\"no-await-in-loop\": \"error\"",
                "// ESLint: detect sequential I/O inside loops\n\"no-await-in-loop\": \"error\"",
            )),
            (PYTHON, text(
                "# timeout を指定しない requests 呼び出しを検出する\nruff check --extend-select S113 .",
                "# Detect requests calls without a timeout\nruff check --extend-select S113 .",
            )),
            (GO, text("# .golangci.yml で有効にする\nnoctx\nbodyclose", "# Enable in .golangci.yml\nnoctx\nbodyclose")),
        ],
        common_check: text(
            "# タイムアウトを指定しない通信とループ内のクエリを検出する",
            "# Detect network calls without a timeout and queries inside loops",
        ),
    },
    BugClass {
        key: "unhandled-error",
        title: text("エラーの握りつぶし・未処理の例外", "Swallowed errors or unhandled exceptions"),
        category: PatternCategory::ErrorHandling,
        mechanizability: Mechanizability::FullAuto,
        mechanism: MechanismKind::LinterRule,
        terms: &[
            "握りつぶ", "例外", "エラーハンドリング", "エラー処理", "error handling", "unhandled",
            "uncaught", "catch", "await漏れ", "await 漏れ", "missing await", "swallow",
        ],
        rationale: text(
            "空の catch や await 忘れや無視された戻り値は Linter で見つかります。",
            "A linter can find empty catch blocks, missing awaits and ignored return values.",
        ),
        checks: &[
            (TS, text(
                "// ESLint + typescript-eslint（型情報を使う設定が必要）\n\"no-empty\": [\"error\", { \"allowEmptyCatch\": false }],\n\"@typescript-eslint/no-floating-promises\": \"error\",\n\"@typescript-eslint/no-misused-promises\": \"error\"",
                "// ESLint + typescript-eslint (requires type-aware configuration)\n\"no-empty\": [\"error\", { \"allowEmptyCatch\": false }],\n\"@typescript-eslint/no-floating-promises\": \"error\",\n\"@typescript-eslint/no-misused-promises\": \"error\"",
            )),
            (RUST, same("cargo clippy --workspace -- -D clippy::let_underscore_must_use -D clippy::unused_result_ok")),
            (PYTHON, same("ruff check --extend-select E722,BLE001,S110 .")),
            (GO, text("# .golangci.yml で有効にする\nerrcheck\nnilerr", "# Enable in .golangci.yml\nerrcheck\nnilerr")),
        ],
        common_check: text(
            "# 空の例外処理と、無視された戻り値を検出する Linter ルールを有効にする",
            "# Enable linter rules that detect empty exception handlers and ignored return values",
        ),
    },
    BugClass {
        key: "null-deref",
        title: text("null / undefined・想定外の値による異常終了", "Crashes from null / undefined or unexpected values"),
        category: PatternCategory::TypeSafety,
        mechanizability: Mechanizability::FullAuto,
        mechanism: MechanismKind::LinterRule,
        terms: &[
            "null", "undefined", "nil", "nullpointer", "npe", "ぬるぽ", "cannot read propert",
            "unwrap", "panic", "パニック", "nonetype",
        ],
        rationale: text(
            "値がない場合を確認せずに使う書き方は型検査と Linter で見つかります。",
            "Type checking and a linter can find code that uses a value without checking whether it is missing.",
        ),
        checks: &[
            (TS, text(
                "// tsconfig.json の compilerOptions\n\"strict\": true,\n\"noUncheckedIndexedAccess\": true\n\n// typescript-eslint\n\"@typescript-eslint/no-non-null-assertion\": \"error\"",
                "// compilerOptions in tsconfig.json\n\"strict\": true,\n\"noUncheckedIndexedAccess\": true\n\n// typescript-eslint\n\"@typescript-eslint/no-non-null-assertion\": \"error\"",
            )),
            (RUST, text(
                "# --all-targets を付けず、テストコードの unwrap は対象から外す\ncargo clippy --workspace -- -D clippy::unwrap_used -D clippy::expect_used",
                "# Omit --all-targets so that unwrap in test code is not checked\ncargo clippy --workspace -- -D clippy::unwrap_used -D clippy::expect_used",
            )),
            (PYTHON, same("mypy --strict .")),
        ],
        common_check: text(
            "# 値がない場合の確認漏れを検出する型検査・Linter ルールを有効にする",
            "# Enable type checking and linter rules that detect unchecked missing values",
        ),
    },
];

/// 原因を読み取れなかったもの。静的チェックを推測で勧めず、人の原因調査に回す。
const UNCLASSIFIED: BugClass = BugClass {
    key: UNCLASSIFIED_KEY,
    title: text("原因を PR から読み取れない障害・バグ", "Incidents and bugs whose cause is not stated in the PR"),
    category: PatternCategory::BusinessLogic,
    mechanizability: Mechanizability::HumanOnly,
    mechanism: MechanismKind::RegressionTest,
    terms: &[],
    rationale: text(
        "PR の文章だけでは原因が分かりませんでした。どの静的チェックで防げるかもまだ判断できていません。修正の差分を見て原因を調べてください。AI モードで調査すると変更ファイルまで読んで分類します。",
        "The PR text alone did not reveal the cause, so it is not yet known which static check could prevent it. Look at the fix's diff to find the cause. Scanning in AI mode also reads the changed files when classifying.",
    ),
    checks: &[],
    common_check: text(
        "# 1. 修正差分を読み、原因を PR 本文の「原因」見出しに書く\n# 2. 同じ原因のコードを静的に検出できるか判断する\n# 3. 検出できない場合は、不具合を再現する回帰テストを追加する",
        "# 1. Read the fix's diff and write the cause under a \"Cause\" heading in the PR body\n# 2. Decide whether code with the same cause can be detected statically\n# 3. If not, add a regression test that reproduces the bug",
    ),
};

static CONVENTIONAL_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(?:\[[^\]]*\]\s*)?([a-z]+)(?:\(([^)]*)\))?!?\s*[:：]").unwrap()
});
static BUG_TITLE_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^(?:\[[^\]]*\]\s*)?(?:fix|fixes|fixed|bugfix)\b|バグ|不具合|デグレ|(?:問題|エラー|漏れ|不整合|クラッシュ)(?:を|の)(?:修正|直|解消|対応)",
    )
    .unwrap()
});
static INCIDENT_TITLE_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^(?:\[[^\]]*\]\s*)?hotfix\b|障害(?:対応|修正|を修正|の修正|を直|の再発|の恒久)|緊急(?:対応|修正)|ポストモーテム|\bpostmortem\b|\boutage\b",
    )
    .unwrap()
});
static HTML_COMMENT_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?s)<!--.*?-->").unwrap());
static CHECKLIST_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\s*[-*]\s*\[[ xX]\]").unwrap());
static CAUSE_HEADING_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)原因|なぜ起き|\bcause").unwrap());

/// PR が過去の障害・バグを直したものかを判定する。
pub fn detect(pr: &RawPullRequest) -> Option<SignalSource> {
    // マージせずに閉じた PR は修正として採用されていない
    if pr.state == "CLOSED" {
        return None;
    }
    let title = pr.title.trim().to_lowercase();
    let author = pr.author.to_ascii_lowercase();
    let (kind, scope) = CONVENTIONAL_RE
        .captures(&title)
        .map(|c| {
            (
                c.get(1).map(|m| m.as_str()).unwrap_or(""),
                c.get(2).map(|m| m.as_str()).unwrap_or(""),
            )
        })
        .unwrap_or(("", ""));
    if scope.starts_with("deps") || author.contains("dependabot") || author.contains("renovate") {
        return None;
    }

    let labels: Vec<String> = pr
        .labels
        .iter()
        .chain(pr.linked_issues.iter().flat_map(|i| &i.labels))
        .map(|l| l.to_lowercase())
        .collect();
    let labeled = |tokens: &[&str], ja: &[&str]| {
        labels.iter().any(|l| {
            l.split(|c: char| !c.is_alphanumeric()).any(|t| tokens.contains(&t))
                || ja.iter().any(|t| l.contains(t))
        })
    };
    if labeled(
        &["incident", "hotfix", "postmortem", "outage", "sev1", "sev2"],
        &["障害対応", "インシデント"],
    ) {
        return Some(SignalSource::IncidentFix);
    }

    // `feat: 障害通知を追加` のような機能追加や、製品の動作に関わらない修正はタイトルで判定しない
    let product_fix = matches!(kind, "" | "fix" | "bugfix" | "bug" | "hotfix" | "revert")
        && !matches!(scope, "docs" | "lint" | "ci" | "test" | "tests" | "typo" | "style")
        && !["typo", "タイポ", "誤字", "lint"].iter().any(|t| title.contains(t))
        && (pr.files.is_empty() || !pr.files.iter().all(|p| is_support_file(p)));
    if product_fix {
        let branch = pr.head_ref.to_ascii_lowercase();
        if kind == "hotfix" || branch.starts_with("hotfix") || INCIDENT_TITLE_RE.is_match(&title) {
            return Some(SignalSource::IncidentFix);
        }
        // リバートのリバートは再導入なので除く
        let reverts = kind == "revert"
            || (title.starts_with("revert \"") && !title.starts_with("revert \"revert"));
        if !kind.is_empty() && kind != "revert" || reverts || BUG_TITLE_RE.is_match(&title) {
            return Some(SignalSource::BugFix);
        }
    }
    labeled(&["bug", "bugfix", "regression", "defect"], &["バグ", "不具合", "デグレ"])
        .then_some(SignalSource::BugFix)
}

/// PR の本文から原因に関する記述を取り出す。原因の見出しがなければ本文全体を返す。
/// 戻り値の `bool` は、原因の見出しから取り出せたかを表す。
fn extract_cause(body: &str) -> (String, bool) {
    let body = HTML_COMMENT_RE.replace_all(body, "");
    let mut cause = String::new();
    let mut rest = String::new();
    let mut in_cause = false;
    let mut in_fence = false;
    for line in body.lines() {
        if line.trim_start().starts_with("```") {
            in_fence = !in_fence;
        }
        if !in_fence && line.starts_with('#') {
            in_cause = CAUSE_HEADING_RE.is_match(line.trim_start_matches('#').trim());
            continue;
        }
        if CHECKLIST_RE.is_match(line) || line.trim().is_empty() {
            continue;
        }
        let out = if in_cause { &mut cause } else { &mut rest };
        out.push_str(line.trim_end());
        out.push('\n');
    }
    if cause.trim().is_empty() {
        (rest.trim().to_string(), false)
    } else {
        (cause.trim().to_string(), true)
    }
}

/// `trace` の中の `race` のような部分一致を避ける。短い語は後ろの境界も確かめる。
fn contains_term(text: &str, term: &str) -> bool {
    let is_word = |c: char| c.is_ascii_alphanumeric();
    let check_start = term.starts_with(is_word);
    let check_end = term.len() <= 4 && term.ends_with(is_word);
    text.match_indices(term).any(|(i, _)| {
        !(check_start && text[..i].ends_with(is_word))
            && !(check_end && text[i + term.len()..].starts_with(is_word))
    })
}

/// 重み付きの本文から、最も当てはまる原因の種類とヒットした語を返す。
fn classify(weighted: &[(String, u32)]) -> (&'static BugClass, Vec<String>) {
    // 本文に 1 語出てくるだけでは原因と言えないため、2 点以上を条件にする
    let mut best: (&BugClass, u32, Vec<String>) = (&UNCLASSIFIED, 1, Vec::new());
    for class in BUG_CLASSES {
        let mut score = 0;
        let mut hits = Vec::new();
        for term in class.terms {
            let s: u32 = weighted
                .iter()
                .filter(|(text, _)| contains_term(text, term))
                .map(|(_, w)| w)
                .sum();
            if s > 0 {
                score += s;
                hits.push((*term).to_string());
            }
        }
        if score > best.1 {
            best = (class, score, hits);
        }
    }
    (best.0, best.2)
}

/// テスト・ドキュメント・CI など、製品の動作に関わらないファイルか。
fn is_support_file(path: &str) -> bool {
    let l = path.to_ascii_lowercase();
    l.contains("test") || l.contains(".spec.") || l.contains(".snap") || l.ends_with(".lock") || l.contains("-lock.")
        || l.ends_with(".md") || l.starts_with("docs/") || l.starts_with(".github/")
}

/// 変更ファイルのうち、原因があった可能性が高い本体のコードを 1 件選ぶ。
fn representative_file(files: &[String]) -> Option<String> {
    files.iter().find(|p| !is_support_file(p)).or(files.first()).cloned()
}

/// 障害対応・バグ修正 PR 1 件を、分析対象のシグナルにする。
pub fn extract_signal(pr: &RawPullRequest) -> Option<ReviewSignal> {
    let source = detect(pr)?;
    let (cause, from_heading) = extract_cause(&pr.body);

    let mut weighted = vec![
        (pr.title.to_lowercase(), 3),
        (cause.to_lowercase(), if from_heading { 3 } else { 1 }),
    ];
    let mut body = pr.title.trim().to_string();
    if !pr.files.is_empty() {
        let files: Vec<&str> = pr.files.iter().take(5).map(String::as_str).collect();
        body.push_str(&format!("\n{CHANGED_FILES_LABEL}{}", files.join(", ")));
    }
    if !cause.is_empty() {
        body.push_str(&format!("\n{}{cause}", if from_heading { CAUSE_LABEL } else { "" }));
    }
    for issue in &pr.linked_issues {
        let (issue_cause, _) = extract_cause(&issue.body);
        weighted.push((issue.title.to_lowercase(), 2));
        weighted.push((issue_cause.to_lowercase(), 1));
        body.push_str(&format!("\n{RELATED_ISSUE_LABEL}{} {}\n{issue_cause}", issue.number, issue.title));
    }

    let (class, keywords) = classify(&weighted);
    let excerpt = if cause.is_empty() {
        make_excerpt(&pr.title, 160)
    } else {
        make_excerpt(&format!("{} — {cause}", pr.title.trim()), 160)
    };
    Some(ReviewSignal {
        id: format!("pr{}-bug", pr.number),
        pr_number: pr.number,
        pr_title: pr.title.clone(),
        pr_url: pr.url.clone(),
        source,
        author: pr.author.clone(),
        is_bot: false,
        created_at: pr.created_at.clone(),
        file_path: representative_file(&pr.files),
        line: None,
        body,
        excerpt,
        resolved: Some(pr.merged_at.is_some()),
        category: class.category,
        keywords: std::iter::once(format!("bug-class:{}", class.key))
            .chain(keywords)
            .collect(),
    })
}

fn class_of(signal: &ReviewSignal) -> &'static BugClass {
    let key = signal
        .keywords
        .iter()
        .find_map(|k| k.strip_prefix("bug-class:"))
        .unwrap_or(UNCLASSIFIED_KEY);
    BUG_CLASSES.iter().find(|c| c.key == key).unwrap_or(&UNCLASSIFIED)
}

/// 実際に起きた障害・バグは、レビュー指摘より優先度を上げる。
pub fn priority_bonus(signals: &[ReviewSignal]) -> u32 {
    if signals.iter().any(|s| s.source == SignalSource::IncidentFix) {
        30
    } else if signals.iter().any(|s| s.source == SignalSource::BugFix) {
        12
    } else {
        0
    }
}

/// 障害・バグを原因の種類ごとにまとめ、静的チェック案を付ける。
/// 実際に起きた問題なので、レビュー指摘と違い 1 件でもパターンにする。
pub fn build_patterns(
    signals: &[ReviewSignal],
    inventory: &RepoCheckInventory,
) -> Vec<RecurringPattern> {
    let mut groups: BTreeMap<&'static str, (&'static BugClass, Vec<ReviewSignal>)> = BTreeMap::new();
    for s in signals.iter().filter(|s| s.source.is_past_bug()) {
        let class = class_of(s);
        groups.entry(class.key).or_insert_with(|| (class, Vec::new())).1.push(s.clone());
    }
    groups
        .into_values()
        .map(|(class, group)| build_pattern(class, group, inventory))
        .collect()
}

/// 保存済みのシグナルから、同じ原因のパターンを現在のロケールで作り直す。
pub(super) fn build_pattern_for(
    signals: &[ReviewSignal],
    inventory: &RepoCheckInventory,
) -> Option<RecurringPattern> {
    let class = class_of(signals.first()?);
    Some(build_pattern(class, signals.to_vec(), inventory))
}

fn build_pattern(
    class: &BugClass,
    mut group: Vec<ReviewSignal>,
    inventory: &RepoCheckInventory,
) -> RecurringPattern {
    group.sort_by(|a, b| b.created_at.cmp(&a.created_at));
    let prs: BTreeSet<u64> = group.iter().map(|s| s.pr_number).collect();
    let paths: BTreeSet<String> = group.iter().filter_map(|s| s.file_path.clone()).collect();
    let incidents = group.iter().filter(|s| s.source == SignalSource::IncidentFix).count();
    let classified = class.key != UNCLASSIFIED_KEY;

    let snippets: Vec<&str> = class
        .checks
        .iter()
        .filter(|(lang, _)| inventory.languages.iter().any(|l| l == lang))
        .map(|(_, snippet)| snippet.get())
        .collect();
    let snippet = if snippets.is_empty() {
        class.common_check.get().to_string()
    } else {
        snippets.join("\n\n")
    };
    let existing_gap = if !classified {
        tr(
            "原因が分からないので今のチェックとの差は見ていません。",
            "The cause is unknown, so it was not compared with the current checks.",
        ).to_string()
    } else if inventory.linters.is_empty() {
        tr(
            "Linter や型検査の設定が見つかりませんでした。この原因を止めるチェックがないかもしれません。",
            "No linter or type checker configuration was found. There may be no check that stops this cause.",
        ).to_string()
    } else {
        trf!(
            "Linter（{}）は入っています。下のルールが有効になっているかは設定ファイルで確認してください。",
            "A linter is installed ({}). Check its configuration to see whether the rule below is enabled.",
            inventory.linters.join(", ")
        )
    };
    let priority_score = (compute_priority_score(
        prs.len(),
        group.len(),
        0,
        class.mechanizability,
        class.category,
    ) + priority_bonus(&group))
    .min(100);

    RecurringPattern {
        id: format!("{PAST_BUG_PATTERN_PREFIX}{}", class.key),
        title: trf!("過去の障害・バグ: {}", "Past incident/bug: {}", class.title.get()),
        summary: trf!(
            "障害対応 {incidents} 件とバグ修正 {} 件の PR がこの原因でした。",
            "This was the cause in {incidents} incident fix PR(s) and {} bug fix PR(s).",
            group.len() - incidents
        ),
        category: class.category,
        mechanizability: class.mechanizability,
        recommended_mechanism: class.mechanism,
        rationale: class.rationale.get().to_string(),
        existing_gap,
        occurrence_count: group.len(),
        pr_count: prs.len(),
        pr_numbers: prs.into_iter().rev().collect(),
        // 修正 PR の作成者はレビュアーではないため入れない
        reviewers: Vec::new(),
        affected_paths: paths.into_iter().collect(),
        priority_score,
        priority: priority_label(priority_score).to_string(),
        suggested_check_title: if classified {
            trf!("同じバグを静的チェックで止める: {}", "Stop the same bug with a static check: {}", class.title.get())
        } else {
            tr(
                "まず原因を調べる: 原因が分からない障害・バグ",
                "Find the cause first: incidents and bugs with an unknown cause",
            ).to_string()
        },
        suggested_check_snippet: snippet,
        can_apply_to_harness: true,
        signals: group,
        text_en: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pr_review::collector::build_demo_dataset;
    use crate::pr_review::model::RawLinkedIssue;

    fn pr(title: &str, body: &str) -> RawPullRequest {
        let mut p = build_demo_dataset("acme/app").remove(0);
        p.title = title.into();
        p.body = body.into();
        p.labels.clear();
        p.linked_issues.clear();
        p.head_ref = "topic".into();
        p
    }

    #[test]
    fn detects_bug_fixes_and_incidents_without_matching_features() {
        use SignalSource::{BugFix, IncidentFix};
        for (title, expected) in [
            ("fix(api): handle empty response", Some(BugFix)),
            ("Fix crash on startup", Some(BugFix)),
            ("check / run が黙ってサンプルを対象にする問題を直す", Some(BugFix)),
            ("Revert \"feat: new cache\"", Some(BugFix)),
            ("Revert \"Revert \"feat: new cache\"\"", None),
            ("hotfix: 決済が失敗する", Some(IncidentFix)),
            ("本番障害対応: 接続数の上限を変更", Some(IncidentFix)),
            ("feat: 障害対応フローの通知を追加", None),
            ("feat: バグ報告フォームを追加", None),
            ("fix(deps): bump axios", None),
            ("fix typo in README", None),
            ("fix(ci): use node 22", None),
            ("Add fixture loader", None),
        ] {
            assert_eq!(detect(&pr(title, "")), expected, "{title}");
        }

        let mut test_only = pr("fix(backend): fix flaky e2e", "");
        test_only.files = vec!["packages/backend/test/e2e/a.ts".into()];
        assert_eq!(detect(&test_only), None);

        let mut closed = pr("fix: x", "");
        closed.state = "CLOSED".into();
        assert_eq!(detect(&closed), None);

        // タイトルで分からなくても、PR と関連 Issue のラベルで判定できる
        let mut labeled = pr("Update parser", "");
        labeled.labels = vec!["debug".into()];
        assert_eq!(detect(&labeled), None);
        labeled.linked_issues = vec![RawLinkedIssue {
            number: 1,
            title: "Crash".into(),
            body: String::new(),
            labels: vec!["type: bug".into()],
        }];
        assert_eq!(detect(&labeled), Some(BugFix));
        labeled.labels = vec!["incident".into()];
        assert_eq!(detect(&labeled), Some(IncidentFix));
    }

    fn class_key(title: &str, body: &str) -> &'static str {
        class_of(&extract_signal(&pr(title, body)).unwrap()).key
    }

    #[test]
    fn classifies_by_cause_section_and_ignores_template_noise() {
        // 影響の説明に別の原因の語があっても、原因の見出しを優先する
        let body = "<!-- timeout と migration を書く -->\n## 影響\n一覧がタイムアウトした\n## 原因\n`customer` が null の行を考慮せず参照した\n## 確認\n- [ ] マイグレーションを確認した";
        assert_eq!(class_key("fix: 一覧が表示されない", body), "null-deref");
        assert_eq!(class_key("fix: NOT NULL 追加でデプロイが失敗する", ""), "migration");
        // 見出しのない本文に 1 語出てくるだけでは原因と決めない
        assert_eq!(class_key("fix: 宛先を復元できない", "閲覧の認可は変えていない"), UNCLASSIFIED_KEY);
        // `trace` や `zoom` を race / oom と誤認しない
        assert_eq!(class_key("fix: trace zoom button", ""), UNCLASSIFIED_KEY);
        assert_eq!(class_key("fix: nano banana", ""), UNCLASSIFIED_KEY);
    }

    #[test]
    fn builds_static_checks_for_detected_languages_only() {
        let mut incident = pr("hotfix: 顧客が null のとき落ちる", "");
        incident.files = vec!["src/a.test.ts".into(), "src/a.ts".into()];
        let mut unknown = pr("fix: ボタンの位置", "");
        unknown.number = 2;
        let signals: Vec<ReviewSignal> =
            [&incident, &unknown].into_iter().filter_map(extract_signal).collect();
        let inv = RepoCheckInventory {
            languages: vec![RUST.into()],
            ..Default::default()
        };
        let patterns = build_patterns(&signals, &inv);
        assert_eq!(patterns.len(), 2);

        // 1 件の障害でもパターンになり、優先度は high になる
        let null = patterns.iter().find(|p| p.id == "pat-bug-null-deref").unwrap();
        assert_eq!(null.priority, "high");
        assert_eq!(null.affected_paths, ["src/a.ts"]);
        assert!(null.suggested_check_snippet.contains("clippy::unwrap_used"));
        assert!(!null.suggested_check_snippet.contains("typescript-eslint"));

        // 原因が分からないものは機械化できると判定しない
        let other = patterns.iter().find(|p| p.id == "pat-bug-unclassified").unwrap();
        assert_eq!(other.mechanizability, Mechanizability::HumanOnly);
    }

    #[test]
    fn inventory_language_names_match_checks() {
        // 言語名がインベントリの表記とずれると、言語別の案が使われなくなる
        let dir = tempfile::tempdir().unwrap();
        for f in ["Cargo.toml", "pyproject.toml", "go.mod"] {
            std::fs::write(dir.path().join(f), "").unwrap();
        }
        std::fs::write(dir.path().join("package.json"), "{}").unwrap();
        let inv = crate::pr_review::collector::scan_repo_inventory(dir.path());
        for lang in [RUST, TS, PYTHON, GO] {
            assert!(inv.languages.iter().any(|l| l == lang), "{lang}");
        }
    }

    #[test]
    fn english_text_covers_every_bug_class_and_language() {
        use crate::pr_review::localize::contains_japanese;
        use hc_core::i18n::{Locale, with_locale};
        let raw = with_locale(Locale::En, || build_demo_dataset("acme/app"));
        let no_checks = RepoCheckInventory::default();
        let out = crate::pr_review::analyzer::analyze_pull_requests(&raw, &no_checks, false);
        let bug = |source| out.signals.iter().find(|s| s.source == source).unwrap().clone();
        let signals = [bug(SignalSource::BugFix), bug(SignalSource::IncidentFix)];
        for class in BUG_CLASSES {
            let langs = class.checks.iter().map(|(lang, _)| lang.to_string()).collect();
            let all_langs = RepoCheckInventory { languages: langs, ..Default::default() };
            for inv in [&no_checks, &all_langs] {
                for group in [&signals[..1], &signals[1..], &signals[..]] {
                    let texts = || {
                        let p = build_pattern(class, group.to_vec(), inv);
                        [p.title, p.summary, p.rationale, p.existing_gap, p.suggested_check_title, p.suggested_check_snippet]
                    };
                    for text in with_locale(Locale::En, texts) {
                        assert!(!text.is_empty() && !contains_japanese(&text), "{}: {text}", class.key);
                    }
                    let ja = with_locale(Locale::Ja, texts);
                    assert!(ja[..4].iter().all(|t| contains_japanese(t)), "{}: {ja:?}", class.key);
                }
            }
        }
    }
}
