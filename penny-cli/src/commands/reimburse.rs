use std::fs;
use std::path::PathBuf;

use anyhow::{bail, Context, Result};
use clap::{Args, Subcommand};
use penny_core::config::Config;
use penny_core::db::Connection;
use penny_core::modules::receipts;

#[derive(Args)]
pub struct ReimburseArgs {
    #[command(subcommand)]
    pub command: ReimburseCommand,
}

#[derive(Subcommand)]
pub enum ReimburseCommand {
    /// Flag a transaction for reimbursement
    Flag {
        /// Transaction ID
        transaction_id: i64,
        /// Who owes you
        #[arg(long)]
        owed_by: String,
        /// Path to receipt file
        #[arg(long)]
        receipt: Option<PathBuf>,
    },
    /// Mark reimbursement as submitted
    Submit {
        /// Reimbursement ID
        id: i64,
    },
    /// Mark reimbursement as reimbursed
    Done {
        /// Reimbursement ID
        id: i64,
    },
    /// Show reimbursement summary
    Status,
    /// List reimbursements
    List {
        /// Filter by status
        #[arg(long, short)]
        status: Option<String>,
    },
}

fn receipts_dir() -> Result<PathBuf> {
    let data_dir = dirs::data_dir()
        .or_else(|| dirs::home_dir().map(|h| h.join(".local/share")))
        .context("can't determine data directory")?;
    Ok(data_dir.join("penny").join("receipts"))
}

fn copy_receipt(source: &PathBuf) -> Result<String> {
    let dest_dir = receipts_dir()?;
    fs::create_dir_all(&dest_dir)?;
    let file_name = source
        .file_name()
        .context("receipt path has no file name")?;
    let dest = dest_dir.join(file_name);
    fs::copy(source, &dest).with_context(|| {
        format!(
            "can't copy receipt '{}' to '{}'",
            source.display(),
            dest.display()
        )
    })?;
    // Store relative path from penny data dir
    Ok(format!("receipts/{}", file_name.to_string_lossy()))
}

pub fn run(args: &ReimburseArgs, _config: &Config, conn: &Connection) -> Result<()> {
    match &args.command {
        ReimburseCommand::Flag {
            transaction_id,
            owed_by,
            receipt,
        } => run_flag(&conn, *transaction_id, owed_by, receipt.as_ref()),
        ReimburseCommand::Submit { id } => run_submit(&conn, *id),
        ReimburseCommand::Done { id } => run_done(&conn, *id),
        ReimburseCommand::Status => run_status(&conn),
        ReimburseCommand::List { status } => run_list(&conn, status.as_deref()),
    }
}

fn run_flag(
    conn: &penny_core::db::Connection,
    transaction_id: i64,
    owed_by: &str,
    receipt: Option<&PathBuf>,
) -> Result<()> {
    let reimb_id = receipts::flag_transaction(conn, transaction_id, owed_by)?;

    if let Some(path) = receipt {
        let relative_path = copy_receipt(path)?;
        receipts::attach_receipt(conn, reimb_id, &relative_path)?;
        println!(
            "Flagged transaction {transaction_id} for reimbursement by {owed_by} (receipt attached)"
        );
    } else {
        println!("Flagged transaction {transaction_id} for reimbursement by {owed_by}");
    }
    println!("  Reimbursement ID: {reimb_id}");
    Ok(())
}

fn run_submit(conn: &penny_core::db::Connection, id: i64) -> Result<()> {
    receipts::submit(conn, id)?;
    println!("Marked reimbursement {id} as submitted");
    Ok(())
}

fn run_done(conn: &penny_core::db::Connection, id: i64) -> Result<()> {
    receipts::mark_reimbursed(conn, id)?;
    println!("Marked reimbursement {id} as reimbursed");
    Ok(())
}

fn run_status(conn: &penny_core::db::Connection) -> Result<()> {
    let summary = receipts::reimbursement_summary(conn)?;
    let total_pending = summary.flagged_count + summary.submitted_count;

    if total_pending == 0 && summary.reimbursed_count == 0 {
        println!("No reimbursements tracked yet.");
        println!("  Use `penny reimburse flag <transaction-id> --owed-by <entity>` to start.");
        return Ok(());
    }

    if summary.flagged_count > 0 {
        println!(
            "Flagged:     {} items, ${:.2}",
            summary.flagged_count,
            summary.flagged_total.abs()
        );
    }
    if summary.submitted_count > 0 {
        println!(
            "Submitted:   {} items, ${:.2}",
            summary.submitted_count,
            summary.submitted_total.abs()
        );
    }
    if summary.reimbursed_count > 0 {
        println!(
            "Reimbursed:  {} items, ${:.2}",
            summary.reimbursed_count,
            summary.reimbursed_total.abs()
        );
    }

    if total_pending > 0 {
        let pending_total = (summary.flagged_total + summary.submitted_total).abs();
        println!();
        println!("Outstanding: ${:.2}", pending_total);
    }

    Ok(())
}

fn run_list(conn: &penny_core::db::Connection, status: Option<&str>) -> Result<()> {
    // Validate status filter
    if let Some(s) = status {
        if !matches!(s, "flagged" | "submitted" | "reimbursed" | "all") {
            bail!("invalid status '{s}'; expected: flagged, submitted, reimbursed, all");
        }
    }

    let filter = match status {
        Some("all") | None => None,
        Some(s) => Some(s),
    };

    let items = receipts::query_reimbursements(conn, filter)?;

    if items.is_empty() {
        match status {
            Some(s) if s != "all" => println!("No {s} reimbursements."),
            _ => println!("No reimbursements found."),
        }
        return Ok(());
    }

    // Header
    println!(
        "{:<5} {:<6} {:<12} {:>10} {:<30} {:<15} {:<10}",
        "ID", "TXN", "DATE", "AMOUNT", "DESCRIPTION", "OWED BY", "STATUS"
    );
    println!("{}", "-".repeat(92));

    for item in &items {
        let desc = if item.transaction_description.len() > 28 {
            format!("{}...", &item.transaction_description[..28])
        } else {
            item.transaction_description.clone()
        };
        println!(
            "{:<5} {:<6} {:<12} {:>10} {:<30} {:<15} {:<10}",
            item.id,
            item.transaction_id,
            item.transaction_date,
            format!("${:.2}", item.transaction_amount.abs()),
            desc,
            item.owed_by,
            item.status,
        );
    }

    Ok(())
}
