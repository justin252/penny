use std::fs::File;

use clap::Args;
use penny_core::config::Config;
use penny_core::db;
use penny_core::import;
use rusqlite::Connection;

#[derive(Args)]
pub struct ImportArgs {
    /// CSV file to import
    pub file: String,

    /// Bank format name
    #[arg(long)]
    pub format: Option<String>,

    /// Account name
    #[arg(long, short)]
    pub account: Option<String>,

    /// Account type (for new accounts)
    #[arg(long)]
    pub account_type: Option<String>,

    /// Preview without writing to DB
    #[arg(long)]
    pub dry_run: bool,
}

pub fn run(args: &ImportArgs, config: &Config, conn: &Connection) -> anyhow::Result<()> {
    // Resolve format name
    let format_name = args
        .format
        .as_deref()
        .or(config.default_format.as_deref())
        .ok_or_else(|| {
            anyhow::anyhow!("no format specified — use --format or set default_format in config")
        })?;

    let schema = import::resolve_format(format_name, config)?;

    // Resolve account name
    let account_name = args
        .account
        .as_deref()
        .or(config.default_account.as_deref())
        .ok_or_else(|| {
            anyhow::anyhow!("no account specified — use --account or set default_account in config")
        })?;

    // Parse CSV
    let file =
        File::open(&args.file).map_err(|e| anyhow::anyhow!("can't read '{}': {e}", args.file))?;
    let transactions = import::parse_csv(file, &schema)?;

    if transactions.is_empty() {
        println!("No transactions found in '{}'", args.file);
        return Ok(());
    }

    if args.dry_run {
        println!("Dry run: would import {} transactions", transactions.len());
        println!("Account: {account_name}");
        if let (Some(min), Some(max)) = (
            transactions.iter().map(|t| t.date).min(),
            transactions.iter().map(|t| t.date).max(),
        ) {
            println!("Date range: {min} to {max}");
        }
        return Ok(());
    }

    // Ensure account exists
    let account_id =
        db::accounts::ensure_account(conn, account_name, args.account_type.as_deref())?;

    // Import
    let result = import::import_transactions(
        conn,
        &transactions,
        account_id,
        &config.categorize.rules,
        &schema,
    )?;

    // Output
    println!(
        "Imported {} transactions ({} duplicates skipped)",
        result.imported, result.skipped
    );
    println!("Account: {account_name}");
    if let Some((start, end)) = result.date_range {
        println!("Date range: {start} to {end}");
    }
    let categorized = transactions.len() - result.uncategorized;
    println!(
        "Categorized: {}/{} ({} uncategorized)",
        categorized,
        transactions.len(),
        result.uncategorized
    );

    Ok(())
}
