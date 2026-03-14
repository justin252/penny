mod commands;
mod output;

use std::fs;
use std::path::PathBuf;

use anyhow::Result;
use clap::{CommandFactory, Parser, Subcommand};
use penny_core::config::Config;

use crate::output::Output;

#[derive(Parser)]
#[command(name = "penny", version, about = "Your personal finance assistant")]
struct Cli {
    #[command(subcommand)]
    command: Commands,

    /// Verbose output
    #[arg(long, short, global = true)]
    verbose: bool,

    /// Suppress non-essential output
    #[arg(long, short, global = true, conflicts_with = "verbose")]
    quiet: bool,

    /// Output as JSON
    #[arg(long, global = true)]
    json: bool,

    /// Disable color output
    #[arg(long, global = true)]
    no_color: bool,
}

#[derive(Subcommand)]
enum Commands {
    /// Import transactions from a CSV file
    #[command(
        long_about = "Import transactions from a CSV file.\n\nExample:\n  penny import transactions.csv --format amex --account 'Amex Gold'"
    )]
    Import(commands::import::ImportArgs),
    /// Show spending by category
    #[command(
        long_about = "Show spending by category.\n\nShows all time by default. Use --month to narrow to a specific month.\n\nExample:\n  penny spend --month 3"
    )]
    Spend(commands::spend::SpendArgs),
    /// Show account balances
    #[command(
        long_about = "Show account balances.\n\nExample:\n  penny balance --account 'Amex Gold'"
    )]
    Balance(commands::balance::BalanceArgs),
    /// Emit CLI schema as JSON (for agent tooling)
    #[command(hide = true)]
    Describe,
}

fn config_path() -> Option<PathBuf> {
    dirs::config_dir().map(|d| d.join("penny").join("config.toml"))
}

fn db_path() -> Option<PathBuf> {
    dirs::home_dir().map(|d| d.join(".local/share/penny/penny.db"))
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    let no_color = cli.no_color || std::env::var_os("NO_COLOR").is_some();
    let out = Output {
        json: cli.json,
        quiet: cli.quiet,
        no_color,
    };

    if matches!(cli.command, Commands::Describe) {
        return commands::describe::run(&Cli::command());
    }

    let config = match config_path() {
        Some(path) => Config::load(&path)?,
        None => Config::default(),
    };

    let db_path = db_path().ok_or_else(|| anyhow::anyhow!("can't determine data directory"))?;
    if let Some(parent) = db_path.parent() {
        fs::create_dir_all(parent)?;
    }
    let conn = penny_core::db::open(&db_path)?;

    match &cli.command {
        Commands::Import(args) => commands::import::run(args, &config, &conn, &out),
        Commands::Spend(args) => commands::spend::run(args, &config, &conn, &out),
        Commands::Balance(args) => commands::balance::run(args, &config, &conn, &out),
        Commands::Describe => unreachable!("handled above"),
    }
}
