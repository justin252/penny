mod commands;

use std::fs;
use std::path::PathBuf;

use anyhow::Result;
use clap::{Parser, Subcommand};
use penny_core::config::Config;

#[derive(Parser)]
#[command(name = "penny", version, about = "Your personal finance assistant")]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Import transactions from a CSV file
    Import(commands::import::ImportArgs),
    /// Show spending by category
    Spending(commands::spending::SpendingArgs),
    /// Show account balances (computed from transactions)
    Balance(commands::balance::BalanceArgs),
    /// Show net worth across all accounts
    NetWorth(commands::net_worth::NetWorthArgs),
    /// Show potential cross-source duplicate transactions
    Duplicates(commands::duplicates::DuplicatesArgs),
}

fn config_path() -> Option<PathBuf> {
    dirs::config_dir().map(|d| d.join("penny").join("config.toml"))
}

fn db_path() -> Option<PathBuf> {
    dirs::home_dir().map(|d| d.join(".local/share/penny/penny.db"))
}

fn main() -> Result<()> {
    let cli = Cli::parse();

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
        Commands::Import(args) => commands::import::run(args, &config, &conn),
        Commands::Spending(args) => commands::spending::run(args, &config, &conn),
        Commands::Balance(args) => commands::balance::run(args, &config, &conn),
        Commands::NetWorth(args) => commands::net_worth::run(args, &config, &conn),
        Commands::Duplicates(args) => commands::duplicates::run(args, &config, &conn),
    }
}
