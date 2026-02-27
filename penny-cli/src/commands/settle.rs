use anyhow::Result;
use clap::Args;

use penny_core::modules::splits;

#[derive(Args)]
pub struct SettleArgs {
    /// Person name to settle with
    pub person: String,
}

pub fn run(
    args: &SettleArgs,
    _config: &penny_core::config::Config,
    conn: &penny_core::db::Connection,
) -> Result<()> {
    let (person_id, venmo_handle) = match splits::find_person_by_name(&conn, &args.person)? {
        Some(found) => found,
        None => {
            eprintln!("Person '{}' not found.", args.person);
            return Ok(());
        }
    };

    let total = splits::settle_person(&conn, person_id)?;

    if total.is_zero() {
        println!("{} has no unsettled splits.", args.person);
    } else {
        println!("Settled {} with {}.", total, args.person);
        if let Some(handle) = venmo_handle {
            println!("Reminder: request {} on Venmo ({}).", total, handle);
        }
    }

    Ok(())
}
