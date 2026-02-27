use anyhow::{Context, Result};
use chrono::NaiveDate;
use clap::{Args, Subcommand};
use penny_core::db;
use rusqlite::Connection;
use rust_decimal::Decimal;

#[derive(Args)]
pub struct GoalArgs {
    #[command(subcommand)]
    pub command: Option<GoalCommand>,

    /// Filter by status (active, completed, cancelled)
    #[arg(long)]
    pub status: Option<String>,
}

#[derive(Subcommand)]
pub enum GoalCommand {
    /// Create a new savings goal
    Set {
        /// Goal name
        name: String,
        /// Target amount
        amount: String,
        /// Target deadline (YYYY-MM-DD)
        #[arg(long)]
        deadline: Option<String>,
        /// Associated account name
        #[arg(long, short)]
        account: Option<String>,
    },
    /// Add funds toward a goal
    Add {
        /// Goal ID
        id: i64,
        /// Amount to add
        amount: String,
    },
    /// Mark a goal as completed
    Complete {
        /// Goal ID
        id: i64,
    },
    /// Cancel a goal
    Cancel {
        /// Goal ID
        id: i64,
    },
}

pub fn run(args: &GoalArgs, conn: &Connection) -> Result<()> {
    match &args.command {
        Some(GoalCommand::Set {
            name,
            amount,
            deadline,
            account,
        }) => run_set(conn, name, amount, deadline.as_deref(), account.as_deref()),
        Some(GoalCommand::Add { id, amount }) => run_add(conn, *id, amount),
        Some(GoalCommand::Complete { id }) => run_complete(conn, *id),
        Some(GoalCommand::Cancel { id }) => run_cancel(conn, *id),
        None => run_list(conn, args.status.as_deref()),
    }
}

fn run_set(
    conn: &Connection,
    name: &str,
    amount: &str,
    deadline: Option<&str>,
    account: Option<&str>,
) -> Result<()> {
    let target: Decimal = amount
        .parse()
        .context("invalid amount; expected a number like '5000' or '10000.00'")?;

    let deadline_date = match deadline {
        Some(d) => Some(
            NaiveDate::parse_from_str(d, "%Y-%m-%d")
                .context("invalid deadline; expected YYYY-MM-DD")?,
        ),
        None => None,
    };

    let account_id = match account {
        Some(name) => {
            let id: Option<i64> = conn
                .query_row(
                    "SELECT id FROM accounts WHERE name = ?1",
                    rusqlite::params![name],
                    |row| row.get(0),
                )
                .ok();
            if id.is_none() {
                anyhow::bail!("account '{name}' not found");
            }
            id
        }
        None => None,
    };

    let id = db::goals::create_goal(conn, name, target, deadline_date, account_id)?;
    println!("Goal created: \"{name}\" target {target} (id: {id})");
    if let Some(d) = deadline {
        println!("  Deadline: {d}");
    }
    Ok(())
}

fn run_add(conn: &Connection, id: i64, amount: &str) -> Result<()> {
    let amount: Decimal = amount
        .parse()
        .context("invalid amount; expected a number")?;

    db::goals::update_goal_amount(conn, id, amount)?;
    println!("Added {amount} to goal {id}");

    let goals = db::goals::query_goals(conn, None, chrono::Local::now().date_naive())?;
    if let Some(g) = goals.iter().find(|g| g.goal_id == id) {
        println!(
            "  Progress: {}/{} ({:.1}%)",
            g.current, g.target, g.percent_complete
        );
    }

    Ok(())
}

fn run_complete(conn: &Connection, id: i64) -> Result<()> {
    db::goals::update_goal_status(conn, id, "completed")?;
    println!("Goal {id} marked as completed");
    Ok(())
}

fn run_cancel(conn: &Connection, id: i64) -> Result<()> {
    db::goals::update_goal_status(conn, id, "cancelled")?;
    println!("Goal {id} cancelled");
    Ok(())
}

fn run_list(conn: &Connection, status: Option<&str>) -> Result<()> {
    let today = chrono::Local::now().date_naive();
    let goals = db::goals::query_goals(conn, status, today)?;

    if goals.is_empty() {
        let filter = status.map(|s| format!(" ({s})")).unwrap_or_default();
        println!("No goals{filter}. Use `penny goal set <name> <amount>` to create one.");
        return Ok(());
    }

    println!(
        "{:<25} {:>10} {:>10} {:>10} {:>10} {:>8}",
        "Name", "Target", "Saved", "Remaining", "Deadline", "Pace"
    );
    println!("{}", "-".repeat(83));

    for g in &goals {
        let deadline_str = g
            .deadline
            .map(|d| d.format("%Y-%m-%d").to_string())
            .unwrap_or_else(|| "-".to_string());

        let pace_str = g
            .required_per_month
            .map(|r| format!("{r}/mo"))
            .unwrap_or_else(|| "-".to_string());

        let bar = progress_bar(g.percent_complete, 15);
        let status_indicator = match g.status.as_str() {
            "completed" => " [done]",
            "cancelled" => " [cancelled]",
            _ => "",
        };

        println!(
            "{:<25} {:>10} {:>10} {:>10} {:>10} {:>8}",
            truncate(&format!("{}{}", g.name, status_indicator), 25),
            g.target,
            g.current,
            g.remaining,
            deadline_str,
            pace_str,
        );
        println!("  {bar} {:.1}%", g.percent_complete);
    }

    Ok(())
}

fn progress_bar(percent: f64, width: usize) -> String {
    let filled = ((percent / 100.0) * width as f64).round() as usize;
    let filled = filled.min(width);
    let empty = width - filled;
    format!("[{}{}]", "#".repeat(filled), ".".repeat(empty))
}

fn truncate(s: &str, max: usize) -> String {
    if s.len() <= max {
        s.to_string()
    } else {
        format!("{}...", &s[..max - 3])
    }
}
