//! 解析エンジンの結合テスト（同梱テンプレートと意図的に壊した仕様を使う）。

use hc_spec::analyze;

const ESCROW: &str = include_str!("../templates/escrow.meta");

#[test]
fn エスクロー仕様は証明証明書_アウトライン_決定表_状態グラフを返す() {
    let a = analyze(ESCROW, None);
    assert!(a.ok, "diagnostics: {:?}", a.diagnostics);
    let proof = a.proof.as_ref().unwrap();
    assert!(!proof.machines.is_empty());
    let m = &proof.machines[0];
    assert!(m.reachable_states > 0);
    assert!(m.graph.as_ref().is_some_and(|g| !g.states.is_empty()));
    assert!(!proof.decisions.is_empty());
    assert!(!a.tables.is_empty());
    let t = &a.tables[0];
    assert_eq!(t.header.len(), t.params.len());
    assert!(t.rows.iter().all(|r| r.inputs.len() == t.header.len()));
    // 決定表の範囲が実テキストの行を正しく指していること
    let region: String = ESCROW
        .chars()
        .skip(t.table_range.from)
        .take(t.table_range.to - t.table_range.from)
        .collect();
    assert!(region.trim_start().starts_with('|'));
    assert!(a.outline.iter().any(|n| n.kind == "spec"));
    assert!(a.symbols.iter().any(|s| s.kind == "variant"));
}

#[test]
fn 網羅性の欠けた決定表は反例付きの_e0510_を返す() {
    let bad = "type Role = Guest | Admin\nspec t {\n  decision allow(r: Role) -> Bool {\n    | r | -> | Bool |\n    | Guest | -> | false |\n  }\n}\n";
    let a = analyze(bad, None);
    assert!(!a.ok);
    let d = a.diagnostics.iter().find(|d| d.code == "E0510").expect("E0510");
    let all = format!("{} {:?} {:?} {:?}", d.message, d.notes, d.label, d.help);
    assert!(all.contains("Admin"), "{all}");
    assert!(d.range.line >= 3);
    // エラー時も部分アウトラインと決定表ビューは出る
    assert_eq!(a.tables.len(), 1);
    assert!(a.proof.is_none());
}

#[test]
fn 構文エラーでもアウトラインと補完候補を返す() {
    let broken = "type Status = Open | Closed\nspec s {\n  machine M {\n    state { s: Status }\n    init { s: Open \n  }\n}\n";
    let a = analyze(broken, None);
    assert!(a.counts.errors > 0);
    assert!(a.symbols.iter().any(|s| s.name == "Status"));
}

#[test]
fn フォーマッタは正規形を返す() {
    let out = hc_spec::format("spec   x {\n tier standard\n}\n").unwrap();
    assert!(out.contains("spec x {"));
}

#[test]
fn サンプルプロジェクトの仕様はエラーなしで検証される() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/pocket-ledger");
    let text = std::fs::read_to_string(dir.join("gate.meta")).unwrap();
    let a = analyze(&text, Some(&dir));
    let errs: Vec<_> = a
        .diagnostics
        .iter()
        .map(|d| format!("{} L{} {} {:?} {:?}", d.code, d.range.line, d.message, d.notes, d.help))
        .collect();
    assert!(a.ok, "{errs:#?}");
    let p = a.proof.unwrap();
    assert_eq!(p.machines.len(), 1);
    assert!(p.machines[0].exhaustive, "{:?} {}", p.machines[0].bounds, p.machines[0].verdict);
    // 静的 Gate もサンプルリポジトリに対して通ること
    let run = hc_spec::gate::run_static_gate(&text, "gate.meta", &dir).unwrap();
    assert_eq!(run.report["passed"], true, "{:#}", run.report);
}
