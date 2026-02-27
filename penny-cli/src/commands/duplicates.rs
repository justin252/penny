use clap::Args;
use penny_core::config::Config;
use penny_core::db::duplicates::find_potential_duplicates;
use rusqlite::Connection;

#[derive(Args)]
pub struct DuplicatesArgs {}

pub fn run(_args: &DuplicatesArgs, _config: &Config, conn: &Connection) -> anyhow::Result<()> {
    let groups = find_potential_duplicates(conn)?;

    if groups.is_empty() {
        println!("No potential cross-source duplicates found.");
        return Ok(());
    }

    println!("Potential cross-source duplicates:");
    println!();

    for group in &groups {
        for entry in &group.entries {
            println!(
                "  {}  ${:.2}  \"{}\" ({})",
                group.date, group.amount, entry.description, entry.account_name
            );
        }
        println!("  Reason: same date, same absolute amount, different accounts");
        println!();
    }

    let label = if groups.len() == 1 { "group" } else { "groups" };
    println!("Found {} potential duplicate {}.", groups.len(), label);

    Ok(())
}
