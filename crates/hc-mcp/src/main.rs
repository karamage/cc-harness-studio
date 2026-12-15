use clap::Parser;

#[derive(Parser)]
#[command(version, about)]
struct Cli {
    #[command(flatten)]
    options: hc_mcp::Options,
}

fn main() -> anyhow::Result<()> {
    hc_mcp::run(Cli::parse().options, None)
}
