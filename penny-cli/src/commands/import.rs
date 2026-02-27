use std::fs;
use std::io::BufReader;

use clap::Args;
use penny_core::config::Config;
use penny_core::db;
use penny_core::import;
use penny_core::import::formats;
use rusqlite::Connection;

#[derive(Args)]
pub struct ImportArgs {
    /// CSV file to import
    pub file: String,

    /// Bank format name (auto-detected if omitted)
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
    // Resolve format: explicit flag > config default > auto-detect from headers
    let schema = match args.format.as_deref().or(config.default_format.as_deref()) {
        Some(name) => import::resolve_format(name, config)?,
        None => auto_detect_format(&args.file)?,
    };

    eprintln!("Detected format: {}", schema.name);

    // Resolve account name
    let account_name = args
        .account
        .as_deref()
        .or(config.default_account.as_deref())
        .ok_or_else(|| {
            anyhow::anyhow!(
                "no account specified -- use --account or set default_account in config"
            )
        })?;

    // Parse CSV
    let file = fs::File::open(&args.file)
        .map_err(|e| anyhow::anyhow!("can't read '{}': {e}", args.file))?;
    let parse_result = import::parse_csv(BufReader::new(file), &schema)?;
    let transactions = parse_result.transactions;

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
        if let Some(bal) = parse_result.ending_balance {
            println!("Ending balance: {bal}");
        }
        return Ok(());
    }

    // Ensure account exists
    let account_id =
        db::accounts::ensure_account(conn, account_name, args.account_type.as_deref())?;

    // Import transactions
    let result = import::import_transactions(
        conn,
        &transactions,
        account_id,
        &config.categorize.rules,
        &schema,
    )?;

    // Upsert balance snapshot
    if let Some((_, end_date)) = result.date_range {
        let date_str = end_date.format("%Y-%m-%d").to_string();
        let balance = if let Some(bal) = parse_result.ending_balance {
            bal
        } else {
            db::balance::compute_account_balance(conn, account_id)?
        };
        db::balance::upsert_snapshot(conn, account_id, &date_str, balance)?;
    }

    // Output
    println!(
        "Imported {} transactions ({} duplicates skipped)",
        result.imported, result.skipped
    );
    println!("Account: {account_name}");
    if let Some((start, end)) = result.date_range {
        println!("Date range: {start} to {end}");
    }
    let categorized = result.imported - result.uncategorized;
    println!(
        "Categorized: {}/{} ({} uncategorized)",
        categorized, result.imported, result.uncategorized
    );

    Ok(())
}

/// Auto-detect format by reading the first line of the CSV for headers.
fn auto_detect_format(path: &str) -> anyhow::Result<import::FormatSchema> {
    let content =
        fs::read_to_string(path).map_err(|e| anyhow::anyhow!("can't read '{}': {e}", path))?;

    // Try first line as headers
    if let Some(first_line) = content.lines().next() {
        let headers: Vec<&str> = first_line
            .split(',')
            .map(|s| s.trim().trim_matches('"'))
            .collect();
        if let Some(schema) = formats::detect_format(&headers) {
            return Ok(schema);
        }
    }

    // Try scanning for header row (preamble case)
    for line in content.lines() {
        let headers: Vec<&str> = line
            .split(',')
            .map(|s| s.trim().trim_matches('"'))
            .collect();
        if let Some(schema) = formats::detect_format(&headers) {
            return Ok(schema);
        }
    }

    Err(anyhow::anyhow!(
        "can't auto-detect format -- use --format to specify one"
    ))
}
