use Client::*;
use hc_core::mcp::{self, Addition, Client, Issue, Selection, Status};
use hc_core::sandbox::{apply_transaction, is_allowed_path, rollback_snapshot};
use std::fs;
use std::path::Path;
use tempfile::tempdir;

fn write(root: &Path, client: Client, content: &str) {
    let path = root.join(client.path());
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, content).unwrap();
}

fn select(root: &Path, entries: &[(Client, &str)]) -> Selection {
    let report = mcp::inspect(root, &Client::ALL).unwrap();
    Selection {
        revision: report.revision,
        clients: report.clients,
        additions: entries
            .iter()
            .map(|&(client, name)| Addition { client, name: name.into() })
            .collect(),
    }
}

#[test]
fn sync_round_trip_in_all_directions_preserves_unrelated_bytes() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let original = [
        (Claude, r#"{ "mcpServers": { "db": { "command": "db-server" } }, "key": 1.00100 }"#),
        (
            Codex,
            "# local\nmodel = 'x'\n[mcp_servers.docs]\nurl = 'https://example.org/docs' # comment\n",
        ),
        (
            Gemini,
            "{\r\n  \"mcpServers\": {\r\n    \"qa\": {\"command\":\"QA\",\"args\":[\"東京\", \"a=b\"]}\r\n  }\r\n}\r\n",
        ),
    ];
    for (client, s) in original {
        write(root, client, s);
    }
    let sel = select(
        root,
        &[
            (Codex, "qa"),
            (Claude, "qa"),
            (Gemini, "db"),
            (Codex, "db"),
            (Claude, "docs"),
            (Gemini, "docs"),
        ],
    );
    let plan = mcp::preview(root, &sel).unwrap();
    assert_eq!(plan.changes.len(), 3);
    assert!(apply_transaction(root, &plan, None).is_err());
    let snap = mcp::apply(root, &sel, &plan.id, None).unwrap();
    let read = |c: Client| fs::read_to_string(root.join(c.path())).unwrap();
    assert!(read(Codex).starts_with(original[1].1));
    assert!(read(Claude).contains("\"key\": 1.00100"));
    assert!(read(Claude).contains("\"type\": \"http\""));
    assert!(read(Gemini).contains("\"httpUrl\": \"https://example.org/docs\""));
    assert!(!read(Gemini).replace("\r\n", "").contains('\n'));
    let report = mcp::inspect(root, &Client::ALL).unwrap();
    assert_eq!(report.rows.len(), 3);
    assert!(report.rows.iter().all(|r| r.status == Status::Aligned));
    assert!(mcp::apply(root, &sel, &plan.id, None).is_err());
    rollback_snapshot(root, &snap.id).unwrap();
    for (client, s) in original {
        assert_eq!(read(client), s);
    }
}

#[test]
fn previews_omit_existing_values_and_allow_partial_file_selection() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    write(
        root,
        Claude,
        r#"{"mcpServers":{"db":{"command":"db-server"},"auth":{"command":"run","env":{"TOKEN":"hidden"}}}}"#,
    );
    write(root, Gemini, r#"{"other":"hidden"}"#);
    let selection = select(root, &[(Codex, "db"), (Gemini, "db")]);
    let plan = mcp::preview(root, &selection).unwrap();
    let report = serde_json::to_string(&mcp::inspect(root, &Client::ALL).unwrap()).unwrap();
    assert!(!report.contains("hidden") && !report.contains("db-server"));
    assert!(!serde_json::to_string(&plan).unwrap().contains("hidden"));
    assert!(plan.changes.iter().all(|c| c.old_content.is_none() && c.new_content.is_empty()));
    let snap = mcp::apply(root, &selection, &plan.id, Some(&[Codex.path().into()])).unwrap();
    assert!(root.join(Codex.path()).is_file());
    assert_eq!(fs::read_to_string(root.join(Gemini.path())).unwrap(), r#"{"other":"hidden"}"#);
    rollback_snapshot(root, &snap.id).unwrap();
    assert!(!root.join(Codex.path()).exists());
    assert!(!is_allowed_path(Codex.path()) && !is_allowed_path(Gemini.path()));
}

#[test]
fn blocks_changed_source_target_project_and_selection() {
    let dir = tempdir().unwrap();
    let other = tempdir().unwrap();
    let root = dir.path();
    let src = r#"{"mcpServers":{"db":{"command":"server"}}}"#;
    write(root, Claude, src);
    write(other.path(), Claude, src);
    let mut sel = select(root, &[(Codex, "db")]);
    let plan = mcp::preview(root, &sel).unwrap();
    assert!(mcp::apply(other.path(), &sel, &plan.id, None).is_err());
    sel.additions[0].client = Gemini;
    assert!(mcp::apply(root, &sel, &plan.id, None).is_err());
    sel.additions[0].client = Codex;
    write(root, Claude, "{}");
    assert!(mcp::apply(root, &sel, &plan.id, None).is_err());
    write(root, Claude, src);
    write(root, Codex, "# new");
    assert!(mcp::apply(root, &sel, &plan.id, None).is_err());
    assert_eq!(fs::read_to_string(root.join(Codex.path())).unwrap(), "# new");
}

#[test]
fn refuses_conflicts_and_nonportable_definitions() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    write(
        root,
        Claude,
        r#"{"mcpServers":{
        "custom":{"command":"a","timeout":100},"different":{"command":"x","args":["--local"]},
        "sse":{"type":"sse","url":"https://example.org/events"},
        "headers":{"url":"https://example.org","headers":{"Authorization":"secret"}},
        "url":{"type":"http","url":"https://example.org/?key=secret"},
        "invalid":{"command":"x","args":"bad"},"variable":{"command":"x","args":["${PORT}"]},
        "credential":{"command":"x","args":["--api-key","hidden"]},"bad.name":{"command":"x"}
    }}"#,
    );
    write(root, Codex, "[mcp_servers.different]\ncommand = 'x'\nargs = ['--remote']");
    write(root, Gemini, r#"{"mcpServers":{"legacy":{"url":"https://example.org/sse"}}}"#);
    let report = mcp::inspect(root, &Client::ALL).unwrap();
    assert_eq!(report.rows.len(), 10);
    for row in report.rows {
        if row.name == "different" {
            assert_eq!(row.status, Status::Conflict);
            assert_eq!(row.issue, Some(Issue::Arguments));
        } else {
            assert_eq!(row.status, Status::Review);
        }
        assert!(mcp::preview(root, &select(root, &[(Codex, &row.name)])).is_err());
    }
}

#[test]
fn rejects_invalid_or_ambiguous_input_without_echoing_values() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    for text in [
        r#"{"mcpServers":null}"#,
        r#"{"mcpServers":{"a":{},"a":{}}}"#,
        r#"{"mcpServers":{"a":{"command":"a","command":"b"}}}"#,
        r#"{"mcpServers":{},"mcpServers":{}}"#,
        "[]",
        "{hidden",
    ] {
        write(root, Claude, text);
        assert!(mcp::inspect(root, &Client::ALL).is_err());
    }
    write(root, Codex, "model = hidden");
    let err = mcp::inspect(root, &[Gemini, Codex]).err().unwrap().to_string();
    assert!(!err.contains("hidden") && err.contains(Codex.path()));
    write(root, Codex, "# ok");
    assert!(mcp::inspect(root, &[Gemini, Codex]).unwrap().rows.is_empty());
    assert!(mcp::inspect(root, &[Gemini, Gemini]).is_err());
}

#[test]
fn never_overwrites_existing_entries_or_duplicates_targets() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    write(root, Codex, "[mcp_servers.foo]\ncommand='foo'");
    for items in [
        vec![(Codex, "foo")],
        vec![(Claude, "foo"), (Claude, "foo")],
        vec![(Claude, "nope")],
        vec![],
    ] {
        assert!(mcp::preview(root, &select(root, &items)).is_err());
    }
}

#[cfg(unix)]
#[test]
fn rejects_symlinks_and_hard_links_even_before_preview() {
    use std::os::unix::fs::symlink;
    let dir = tempdir().unwrap();
    let root = dir.path();
    symlink(root.join("absent"), root.join(".codex")).unwrap();
    assert!(mcp::inspect(root, &Client::ALL).is_err());
    write(root, Claude, "{}");
    fs::hard_link(root.join(Claude.path()), root.join("alias")).unwrap();
    assert!(mcp::inspect(root, &[Claude, Gemini]).is_err());
}

#[test]
fn home_directory_is_not_a_project() {
    let Some(home) = dirs::home_dir() else { return };
    assert!(mcp::inspect(&home, &Client::ALL).is_err());
}

#[test]
fn quick_create_rejects_broken_files_and_duplicates() {
    use hc_core::wiring::{CreateAssetRequest, build_create_asset_plan};
    let dir = tempdir().unwrap();
    let request: CreateAssetRequest = serde_json::from_value(serde_json::json!({
        "kind": "mcp", "name": "db", "description": ""
    }))
    .unwrap();
    for original in ["{", r#"{"mcpServers":{"db":{"command":"keep"}}}"#, r#"{"mcpServers":[]}"#] {
        write(dir.path(), Claude, original);
        assert!(build_create_asset_plan(dir.path(), &request).is_err());
        assert_eq!(fs::read_to_string(dir.path().join(Claude.path())).unwrap(), original);
    }
}

#[test]
fn docs_match_the_sample_and_real_previews() {
    let project = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/mcp-drift");
    let demo: serde_json::Value =
        serde_json::from_str(include_str!("../../../docs/mcp-demo.json")).unwrap();
    let report = mcp::inspect(&project, &Client::ALL).unwrap();
    assert_eq!(report.rows.len(), 7);
    assert_eq!(report.rows.iter().filter(|r| r.status == Status::Missing).count(), 3);
    for (client, name) in [(Claude, "search"), (Codex, "api-docs"), (Gemini, "tickets")] {
        let plan = mcp::preview(&project, &select(&project, &[(client, name)])).unwrap();
        assert_eq!(demo[name], plan.changes[0].unified_diff);
    }
}
