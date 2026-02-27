use clap::Args;
use penny_core::config::Config;
use penny_core::db::spending::{query_spending, spending_total};
use penny_core::db::Connection;
use rust_decimal::Decimal;

#[derive(Args)]
pub struct SpendingArgs {
    /// Month to show (YYYY-MM)
    #[arg(long)]
    pub month: Option<String>,

    /// Filter by category
    #[arg(long)]
    pub category: Option<String>,

    /// Show all time
    #[arg(long)]
    pub all: bool,
}

pub fn run(args: &SpendingArgs, _config: &Config, conn: &Connection) -> anyhow::Result<()> {
    let month = if args.all {
        None
    } else {
        Some(
            args.month
                .clone()
                .unwrap_or_else(|| chrono::Local::now().format("%Y-%m").to_string()),
        )
    };

    let rows = query_spending(conn, month.as_deref(), args.category.as_deref())?;

    if rows.is_empty() {
        let period = month
            .as_deref()
            .map(format_month_label)
            .unwrap_or_else(|| "all time".to_string());
        println!("No spending found for {period}");
        return Ok(());
    }

    // Header
    let period = month
        .as_deref()
        .map(format_month_label)
        .unwrap_or_else(|| "All Time".to_string());
    let cat_width = rows
        .iter()
        .map(|r| r.category.len())
        .max()
        .unwrap_or(8)
        .max("Category".len());
    let sep_width = cat_width + 2 + 10 + 2 + 6;
    println!("Spending: {period}");
    println!();
    println!("{:<cat_width$} {:>10} {:>6}", "Category", "Amount", "Txns");
    println!("{}", "─".repeat(sep_width));

    // Rows
    for row in &rows {
        let amount = format_amount(row.total.abs());
        println!(
            "{:<cat_width$} {:>10} {:>6}",
            row.category, amount, row.count
        );
    }

    // Total
    let (total, count) = spending_total(&rows);
    println!("{}", "─".repeat(sep_width));
    let total_str = format_amount(total.abs());
    println!("{:<cat_width$} {:>10} {:>6}", "Total", total_str, count);

    Ok(())
}

fn format_amount(amount: Decimal) -> String {
    let formatted = format!("{:.2}", amount);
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

    format!("${with_commas}.{decimal}")
}

fn format_month_label(month: &str) -> String {
    let parts: Vec<&str> = month.split('-').collect();
    if parts.len() == 2 {
        let month_name = match parts[1] {
            "01" => "January",
            "02" => "February",
            "03" => "March",
            "04" => "April",
            "05" => "May",
            "06" => "June",
            "07" => "July",
            "08" => "August",
            "09" => "September",
            "10" => "October",
            "11" => "November",
            "12" => "December",
            _ => return month.to_string(),
        };
        format!("{month_name} {}", parts[0])
    } else {
        month.to_string()
    }
}
