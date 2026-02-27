use anyhow::{bail, Result};
use clap::Args;
use rust_decimal::Decimal;

use penny_core::modules::splits;

#[derive(Args)]
pub struct SplitArgs {
    /// Transaction ID to split
    pub transaction_id: i64,

    /// People to split with (comma-separated names)
    #[arg(long, short, value_delimiter = ',')]
    pub with: Vec<String>,

    /// Explicit amounts per person (comma-separated, same order as --with)
    #[arg(long, value_delimiter = ',')]
    pub amounts: Vec<Decimal>,

    /// Venmo handles for new people (comma-separated, same order as --with)
    #[arg(long, value_delimiter = ',')]
    pub venmo: Vec<String>,
}

pub fn run(
    args: &SplitArgs,
    _config: &penny_core::config::Config,
    conn: &penny_core::db::Connection,
) -> Result<()> {
    if args.with.is_empty() {
        bail!("--with is required: specify people to split with");
    }

    if !args.amounts.is_empty() && args.amounts.len() != args.with.len() {
        bail!(
            "--amounts must have same count as --with ({} names, {} amounts)",
            args.with.len(),
            args.amounts.len()
        );
    }

    let mut person_ids = Vec::new();
    for (i, name) in args.with.iter().enumerate() {
        let venmo = args.venmo.get(i).map(|s| s.as_str());
        let id = splits::ensure_person(&conn, name, venmo)?;
        person_ids.push(id);
    }

    if args.amounts.is_empty() {
        splits::split_evenly(&conn, args.transaction_id, &person_ids)?;
    } else {
        let pairs: Vec<(i64, Decimal)> = person_ids
            .iter()
            .zip(args.amounts.iter())
            .map(|(&id, &amt)| (id, amt))
            .collect();
        splits::split_transaction(&conn, args.transaction_id, &pairs)?;
    }

    // Show breakdown
    let details = splits::query_splits_for_transaction(&conn, args.transaction_id)?;
    println!(
        "Split transaction {} with {}:",
        args.transaction_id,
        args.with.join(", ")
    );
    for d in &details {
        println!("  {} owes {}", d.person_name, d.split_amount);
    }

    Ok(())
}
