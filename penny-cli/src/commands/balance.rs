use clap::Args;
use penny_core::config::Config;
use penny_core::db::balance::query_balances;
use penny_core::db::Connection;
use rust_decimal::Decimal;

#[derive(Args)]
pub struct BalanceArgs {
    /// Filter by account name
    #[arg(long, short)]
    pub account: Option<String>,
}

pub fn run(args: &BalanceArgs, _config: &Config, conn: &Connection) -> anyhow::Result<()> {
    let rows = query_balances(conn, args.account.as_deref())?;

    if rows.is_empty() {
        println!("No accounts found");
        return Ok(());
    }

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

    Ok(())
}

fn format_balance(amount: Decimal) -> String {
    let abs = amount.abs();
    let formatted = format!("{:.2}", abs);
    let parts: Vec<&str> = formatted.split('.').collect();
    let integer = parts[0];
    let decimal = parts[1];

    // Add thousands separators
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
