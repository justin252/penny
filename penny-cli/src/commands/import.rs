use std::fs::File;

use clap::Args;
use penny_core::config::Config;
use penny_core::db;
use penny_core::import;
use rusqlite::Connection;

use crate::output::Output;

#[derive(Args)]
pub struct ImportArgs {
    /// CSV file to import
    pub file: String,

    /// Bank format (built-in: amex; or define custom in config)
    #[arg(long, value_name = "NAME")]
    pub format: Option<String>,

    /// Account name (run `penny balance` to see existing accounts)
    #[arg(long, short)]
    pub account: Option<String>,

    /// Account type for new accounts [credit, checking, savings]
    #[arg(long, value_name = "TYPE")]
    pub account_type: Option<String>,

    /// Preview without writing to DB
    #[arg(long)]
    pub dry_run: bool,
}

pub fn run(
    args: &ImportArgs,
    config: &Config,
    conn: &Connection,
    out: &Output,
) -> anyhow::Result<()> {
    // Resolve format name
    let format_name = args
        .format
        .as_deref()
        .or(config.default_format.as_deref())
        .ok_or_else(|| {
            let available = import::available_format_names(config);
            anyhow::anyhow!(
                "no format specified. Available: {}. Use --format or set default_format in config",
                available.join(", ")
            )
        })?;

    let schema = import::resolve_format(format_name, config)?;

    // Resolve account name
    let account_name = args
        .account
        .as_deref()
        .or(config.default_account.as_deref())
        .ok_or_else(|| {
            let accounts = db::accounts::list_accounts(conn).unwrap_or_default();
            if accounts.is_empty() {
                anyhow::anyhow!(
                    "no account specified. Use --account NAME --account-type TYPE to create one, or set default_account in config"
                )
            } else {
                let list: Vec<String> = accounts
                    .iter()
                    .map(|(name, typ)| format!("{name} ({typ})"))
                    .collect();
                anyhow::anyhow!(
                    "no account specified. Existing accounts: {}. Use --account or set default_account in config",
                    list.join(", ")
                )
            }
        })?;

    // Parse CSV
    let file =
        File::open(&args.file).map_err(|e| anyhow::anyhow!("can't read '{}': {e}", args.file))?;
    let transactions = import::parse_csv(file, &schema)?;

    if transactions.is_empty() {
        out.message(&format!("No transactions found in '{}'", args.file));
        return Ok(());
    }

    if args.dry_run {
        out.message(&format!(
            "Dry run: would import {} transactions",
            transactions.len()
        ));
        out.message(&format!("Account: {account_name}"));
        if let (Some(min), Some(max)) = (
            transactions.iter().map(|t| t.date).min(),
            transactions.iter().map(|t| t.date).max(),
        ) {
            out.message(&format!("Date range: {min} to {max}"));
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
    if out.json {
        println!(
            "{}",
            serde_json::to_string_pretty(&result).expect("JSON serialization failed")
        );
    } else {
        out.message(&format!(
            "Imported {} transactions ({} duplicates skipped)",
            result.imported, result.skipped
        ));
        out.message(&format!("Account: {account_name}"));
        if let Some((start, end)) = result.date_range {
            out.message(&format!("Date range: {start} to {end}"));
        }
        let categorized = transactions.len() - result.uncategorized;
        out.message(&format!(
            "Categorized: {}/{} ({} uncategorized)",
            categorized,
            transactions.len(),
            result.uncategorized
        ));
        out.message("");
        out.message("Run `penny spend` to see breakdown");
    }

    Ok(())
}
