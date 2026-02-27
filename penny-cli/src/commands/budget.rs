use anyhow::{Context, Result};
use clap::{Args, Subcommand};
use penny_core::db;
use rusqlite::Connection;
use rust_decimal::Decimal;

#[derive(Args)]
pub struct BudgetArgs {
    #[command(subcommand)]
    pub command: Option<BudgetCommand>,

    /// Month to show (YYYY-MM), defaults to current month
    #[arg(long)]
    pub month: Option<String>,
}

#[derive(Subcommand)]
pub enum BudgetCommand {
    /// Set a budget for a category
    Set {
        /// Category path (e.g. "Food" or "Food > Restaurants")
        category: String,
        /// Monthly budget amount
        amount: String,
        /// Budget period
        #[arg(long, default_value = "monthly")]
        period: String,
        /// Alert threshold (0.0-1.0)
        #[arg(long, default_value = "0.8")]
        alert_threshold: f64,
    },
    /// Remove a budget
    Rm {
        /// Budget ID to remove
        id: i64,
    },
}

pub fn run(args: &BudgetArgs, conn: &Connection) -> Result<()> {
    match &args.command {
        Some(BudgetCommand::Set {
            category,
            amount,
            period,
            alert_threshold,
        }) => run_set(conn, category, amount, period, *alert_threshold),
        Some(BudgetCommand::Rm { id }) => run_rm(conn, *id),
        None => run_status(conn, args.month.as_deref()),
    }
}

fn run_set(
    conn: &Connection,
    category: &str,
    amount: &str,
    period: &str,
    alert_threshold: f64,
) -> Result<()> {
    let amount: Decimal = amount
        .parse()
        .context("invalid amount; expected a number like '500' or '250.00'")?;

    let id = db::budgets::create_budget(conn, category, period, amount, alert_threshold)?;
    println!("Budget set: {category} = {amount}/month (id: {id})");
    Ok(())
}

fn run_rm(conn: &Connection, id: i64) -> Result<()> {
    db::budgets::delete_budget(conn, id)?;
    println!("Deleted budget {id}");
    Ok(())
}

fn run_status(conn: &Connection, month: Option<&str>) -> Result<()> {
    let month = match month {
        Some(m) => m.to_string(),
        None => chrono::Local::now().format("%Y-%m").to_string(),
    };

    let statuses = db::budgets::query_budget_status(conn, &month)?;

    if statuses.is_empty() {
        println!("No budgets set. Use `penny budget set <category> <amount>` to create one.");
        return Ok(());
    }

    println!("Budget status for {month}");
    println!(
        "{:<25} {:>10} {:>10} {:>10}  {:<20} {:>6}",
        "Category", "Budget", "Spent", "Remaining", "Progress", "%"
    );
    println!("{}", "-".repeat(87));

    let mut total_budget = Decimal::ZERO;
    let mut total_spent = Decimal::ZERO;

    for s in &statuses {
        total_budget += s.limit;
        total_spent += s.spent;

        let bar = progress_bar(s.percent_used, 20);
        let indicator = if s.over_budget {
            " !!"
        } else if s.alert {
            " !"
        } else {
            ""
        };

        println!(
            "{:<25} {:>10} {:>10} {:>10}  {:<20} {:>5.1}%{}",
            truncate(&s.category_path, 25),
            s.limit,
            s.spent,
            s.remaining,
            bar,
            s.percent_used,
            indicator,
        );
    }

    let total_remaining = total_budget - total_spent;
    use rust_decimal::prelude::ToPrimitive;
    let total_pct = if total_budget.is_zero() {
        0.0
    } else {
        (total_spent.to_f64().unwrap_or(0.0) / total_budget.to_f64().unwrap_or(1.0)) * 100.0
    };

    println!("{}", "-".repeat(87));
    println!(
        "{:<25} {:>10} {:>10} {:>10}  {:<20} {:>5.1}%",
        "TOTAL",
        total_budget,
        total_spent,
        total_remaining,
        progress_bar(total_pct, 20),
        total_pct,
    );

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
