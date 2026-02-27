use anyhow::Result;
use clap::{Args, Subcommand};
use rust_decimal::Decimal;

use penny_core::modules::splits;

#[derive(Args)]
pub struct SplitsArgs {
    #[command(subcommand)]
    pub command: SplitsCommand,
}

#[derive(Subcommand)]
pub enum SplitsCommand {
    /// Show per-person balance summary
    Summary,
    /// Show unsettled split details
    Detail(DetailArgs),
}

#[derive(Args)]
pub struct DetailArgs {
    /// Filter by person name
    #[arg(long, short)]
    pub person: Option<String>,
}

pub fn run(
    args: &SplitsArgs,
    _config: &penny_core::config::Config,
    conn: &penny_core::db::Connection,
) -> Result<()> {
    match &args.command {
        SplitsCommand::Summary => run_summary(&conn),
        SplitsCommand::Detail(detail_args) => run_detail(&conn, detail_args),
    }
}

fn run_summary(conn: &rusqlite::Connection) -> Result<()> {
    let balances = splits::query_person_balances(conn)?;

    if balances.is_empty() {
        println!("No splits recorded.");
        return Ok(());
    }

    println!("{:<15} {:>12} {:>10}", "Person", "Owed to you", "Items");
    println!("{}", "-".repeat(39));

    let mut total = Decimal::ZERO;
    for b in &balances {
        if b.unsettled_count > 0 {
            println!(
                "{:<15} {:>12} {:>10}",
                b.name, b.owed_to_you, b.unsettled_count
            );
            total += b.owed_to_you;
        }
    }

    println!("{}", "-".repeat(39));
    println!("{:<15} {:>12}", "Total", total);

    Ok(())
}

fn run_detail(conn: &rusqlite::Connection, args: &DetailArgs) -> Result<()> {
    let person_id = match &args.person {
        Some(name) => {
            let found = splits::find_person_by_name(conn, name)?;
            match found {
                Some((id, _)) => Some(id),
                None => {
                    eprintln!("Person '{}' not found.", name);
                    return Ok(());
                }
            }
        }
        None => None,
    };

    let details = splits::query_unsettled_splits(conn, person_id)?;

    if details.is_empty() {
        println!("No unsettled splits.");
        return Ok(());
    }

    println!(
        "{:<6} {:<12} {:<10} {:<25} {:>10} {:>10}",
        "ID", "Person", "Date", "Description", "Total", "Owed"
    );
    println!("{}", "-".repeat(75));

    for d in &details {
        let desc = if d.transaction_description.len() > 24 {
            format!("{}...", &d.transaction_description[..21])
        } else {
            d.transaction_description.clone()
        };
        println!(
            "{:<6} {:<12} {} {:<25} {:>10} {:>10}",
            d.split_id,
            d.person_name,
            d.transaction_date,
            desc,
            d.transaction_total,
            d.split_amount
        );
    }

    Ok(())
}
