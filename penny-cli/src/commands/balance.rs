use clap::{Args, Subcommand};
use penny_core::config::Config;
use penny_core::db::balance::{query_balances, upsert_snapshot};
use rusqlite::Connection;
use rust_decimal::Decimal;

#[derive(Args)]
pub struct BalanceArgs {
    #[command(subcommand)]
    pub command: Option<BalanceCommand>,

    /// Filter by account name
    #[arg(long, short)]
    pub account: Option<String>,
}

#[derive(Subcommand)]
pub enum BalanceCommand {
    /// Set manual balance for an account
    Set(BalanceSetArgs),
}

#[derive(Args)]
pub struct BalanceSetArgs {
    /// Account name
    pub account: String,

    /// Balance amount
    pub amount: String,

    /// Date for the snapshot (YYYY-MM-DD, defaults to today)
    #[arg(long)]
    pub date: Option<String>,
}

pub fn run(args: &BalanceArgs, _config: &Config, conn: &Connection) -> anyhow::Result<()> {
    match &args.command {
        Some(BalanceCommand::Set(set_args)) => run_set(set_args, conn),
        None => run_show(args, conn),
    }
}

fn run_show(args: &BalanceArgs, conn: &Connection) -> anyhow::Result<()> {
    let rows = query_balances(conn, args.account.as_deref())?;

    if rows.is_empty() {
        println!("No accounts found");
        return Ok(());
    }

    println!("{:<24} {:<10} {:>12}", "Account", "Type", "Balance");
    println!("{}", "\u{2500}".repeat(48));

    let mut total = Decimal::ZERO;
    for row in &rows {
        let balance_str = format_balance(row.balance);
        println!(
            "{:<24} {:<10} {:>12}",
            row.account_name, row.account_type, balance_str
        );
        total += row.balance;
    }

    if rows.len() > 1 {
        println!("{}", "\u{2500}".repeat(48));
        println!("{:<24} {:<10} {:>12}", "Total", "", format_balance(total));
    }

    Ok(())
}

fn run_set(args: &BalanceSetArgs, conn: &Connection) -> anyhow::Result<()> {
    let amount: Decimal = args
        .amount
        .parse()
        .map_err(|e| anyhow::anyhow!("can't parse amount '{}': {e}", args.amount))?;

    let date = args
        .date
        .clone()
        .unwrap_or_else(|| chrono::Local::now().format("%Y-%m-%d").to_string());

    // Account must already exist
    let account_id: i64 = conn
        .query_row(
            "SELECT id FROM accounts WHERE name = ?1",
            [&args.account],
            |row| row.get(0),
        )
        .map_err(|_| {
            anyhow::anyhow!(
                "account '{}' not found -- import transactions first",
                args.account
            )
        })?;

    upsert_snapshot(conn, account_id, &date, amount)?;
    println!(
        "Set balance for '{}' to {} as of {date}",
        args.account,
        format_balance(amount)
    );

    Ok(())
}

fn format_balance(amount: Decimal) -> String {
    let abs = amount.abs();
    let formatted = format!("{:.2}", abs);
    let parts: Vec<&str> = formatted.split('.').collect();
    let integer = parts[0];
    let decimal = parts[1];

    let with_commas: String = integer
        .chars()
        .rev()
        .enumerate()
        .flat_map(|(i, c)| {
            if i > 0 && i % 3 == 0 {
                vec![',', c]
            } else {
                vec![c]
            }
        })
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();

    if amount < Decimal::ZERO {
        format!("-${with_commas}.{decimal}")
    } else {
        format!("${with_commas}.{decimal}")
    }
}
