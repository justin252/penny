use clap::Args;
use penny_core::config::Config;
use penny_core::db::balance::query_net_worth;
use rusqlite::Connection;
use rust_decimal::Decimal;

#[derive(Args)]
pub struct NetWorthArgs {}

pub fn run(_args: &NetWorthArgs, _config: &Config, conn: &Connection) -> anyhow::Result<()> {
    let rows = query_net_worth(conn)?;

    if rows.is_empty() {
        println!("No accounts found. Run `penny import` to get started.");
        return Ok(());
    }

    let month = chrono::Local::now().format("%B %Y");
    println!("Net Worth: {month}");
    println!();

    let name_width = rows
        .iter()
        .map(|r| r.account_name.len())
        .max()
        .unwrap_or(7)
        .max("Account".len());
    let sep_width = name_width + 2 + 10 + 2 + 12;

    println!(
        "{:<name_width$}  {:<10}  {:>12}",
        "Account", "Type", "Balance"
    );
    println!("{}", "\u{2500}".repeat(sep_width));

    let mut total = Decimal::ZERO;
    for row in &rows {
        println!(
            "{:<name_width$}  {:<10}  {:>12}",
            row.account_name,
            row.account_type,
            format_balance(row.balance)
        );
        total += row.balance;
    }

    println!("{}", "\u{2500}".repeat(sep_width));
    println!(
        "{:<name_width$}  {:<10}  {:>12}",
        "Net Worth",
        "",
        format_balance(total)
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
