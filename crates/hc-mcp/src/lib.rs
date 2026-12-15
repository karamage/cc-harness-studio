//! Studio と単体 CLI で共通の MCP チェックを実行する。
use anyhow::{Result, ensure};
use clap::Args;
use hc_core::i18n::{Locale, with_locale};
use hc_core::mcp::{self, Addition, Client, Selection, Status};
use std::path::PathBuf;

fn client(value: &str) -> Result<Client, String> {
    match value {
        "claude" => Ok(Client::Claude),
        "codex" => Ok(Client::Codex),
        "gemini" => Ok(Client::Gemini),
        _ => Err("expected claude, codex or gemini".into()),
    }
}

#[derive(Args)]
pub struct Options {
    #[arg(value_name = "PROJECT")]
    path: Option<PathBuf>,
    #[arg(long, value_delimiter = ',', default_value = "claude,codex,gemini", value_parser = client, help = "Compare two or three clients")]
    clients: Vec<Client>,
    #[arg(long, conflicts_with = "to", help = "Print a JSON report without configuration values")]
    json: bool,
    #[arg(
        long,
        conflicts_with = "to",
        help = "Exit 2 on missing, conflicting or unverified entries"
    )]
    check: bool,
    #[arg(long, value_parser = client, requires = "server", help = "Preview additions for one client")]
    to: Option<Client>,
    #[arg(long, requires = "to", help = "Select a missing server by name (repeatable)")]
    server: Vec<String>,
    #[arg(long, requires = "to", help = "Apply the selected additions and save a local snapshot")]
    write: bool,
}

pub fn run(opts: Options, repo: Option<PathBuf>) -> Result<()> {
    with_locale(Locale::En, || {
        ensure!(repo.is_none() || opts.path.is_none(), "Specify only one project");
        let root = opts.path.or(repo).unwrap_or_else(|| ".".into());
        let report = mcp::inspect(&root, &opts.clients)?;
        if let Some(client) = opts.to {
            let selection = Selection {
                revision: report.revision,
                clients: report.clients,
                additions: opts.server.into_iter().map(|name| Addition { name, client }).collect(),
            };
            let plan = mcp::preview(&root, &selection)?;
            println!("{}", plan.description);
            for change in plan.changes {
                print!("{}", change.unified_diff);
            }
            if opts.write {
                let snap = mcp::apply(&root, &selection, &plan.id, None)?;
                println!("Applied. Snapshot {}", snap.id);
            } else {
                println!("Preview only. Use --write to apply.");
            }
            return Ok(());
        }
        if opts.json {
            println!("{}", serde_json::to_string_pretty(&report)?);
        } else {
            print!("{:<28}", "SERVER");
            for c in &report.clients {
                print!("{:<10}", format!("{c:?}"));
            }
            println!("STATUS");
            for row in &report.rows {
                print!("{:<28}", row.name.escape_debug().to_string());
                for c in &report.clients {
                    print!("{:<10}", if row.present.contains(c) { "yes" } else { "-" });
                }
                print!("{:?}", row.status);
                if let Some(issue) = row.issue {
                    print!(" ({issue:?})");
                }
                println!();
            }
            println!(
                "{} servers, {} aligned",
                report.rows.len(),
                report.rows.iter().filter(|r| r.status == Status::Aligned).count()
            );
        }
        if opts.check && report.rows.iter().any(|r| r.status != Status::Aligned) {
            std::process::exit(2);
        }
        Ok(())
    })
}
