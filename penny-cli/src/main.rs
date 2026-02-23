mod commands;

use anyhow::Result;
use clap::{Parser, Subcommand};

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
}

#[derive(Subcommand)]
enum Commands {
    /// Import transactions from a CSV file
    Import(commands::import::ImportArgs),
    /// Show spending by category
    Spending(commands::spending::SpendingArgs),
    /// Show account balances
    Balance(commands::balance::BalanceArgs),
}

fn main() -> Result<()> {
    let cli = Cli::parse();

    match &cli.command {
        Commands::Import(args) => commands::import::run(args, cli.verbose),
        Commands::Spending(args) => commands::spending::run(args, cli.verbose),
        Commands::Balance(args) => commands::balance::run(args, cli.verbose),
    }
}
