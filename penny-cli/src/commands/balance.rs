use clap::Args;
use penny_core::config::Config;
use penny_core::db::balance::query_balances;
use rusqlite::Connection;
use rust_decimal::Decimal;

use crate::output::Output;

#[derive(Args)]
#[command(after_help = "\
Examples:
  penny balance
  penny balance --account \"Amex Gold\" --json")]
pub struct BalanceArgs {
    /// Filter by account name
    #[arg(long, short)]
    pub account: Option<String>,
}

pub fn run(
    args: &BalanceArgs,
    _config: &Config,
    conn: &Connection,
    out: &Output,
) -> anyhow::Result<()> {
    let rows = query_balances(conn, args.account.as_deref())?;

    if rows.is_empty() {
        if out.json {
            println!("[]");
        } else {
            out.message("No accounts found");
        }
        return Ok(());
    }

    out.print_data(&rows, || {
        println!("{:<24} {:<10} {:>12}", "Account", "Type", "Balance");
        println!("{}", "─".repeat(48));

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
            println!("{}", "─".repeat(48));
            println!("{:<24} {:<10} {:>12}", "Total", "", format_balance(total));
        }
    });

    Ok(())
}

fn format_balance(amount: Decimal) -> String {
    if amount < Decimal::ZERO {
        format!("-${:.2}", amount.abs())
    } else {
        format!("${:.2}", amount)
    }
}
