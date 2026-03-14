use chrono::Datelike;
use clap::Args;
use penny_core::config::Config;
use penny_core::db::spend::{query_spending, spending_total};
use rusqlite::Connection;

use crate::output::Output;

#[derive(Args)]
#[command(after_help = "\
Examples:
  penny spend --month 2
  penny spend --category Food
  penny spend --all --json")]
pub struct SpendArgs {
    /// Month to show (1-12 for current year, or YYYY-MM for a specific year)
    #[arg(long)]
    pub month: Option<String>,

    /// Filter by category
    #[arg(long)]
    pub category: Option<String>,

    /// Show all time
    #[arg(long)]
    pub all: bool,
}

pub fn run(
    args: &SpendArgs,
    _config: &Config,
    conn: &Connection,
    out: &Output,
) -> anyhow::Result<()> {
    let month = if args.all {
        None
    } else {
        Some(match &args.month {
            Some(m) => parse_month(m)?,
            None => chrono::Local::now().format("%Y-%m").to_string(),
        })
    };

    let rows = query_spending(conn, month.as_deref(), args.category.as_deref())?;

    if rows.is_empty() {
        let period = month
            .as_deref()
            .map(format_month_label)
            .unwrap_or_else(|| "all time".to_string());
        if out.json {
            println!("[]");
        } else {
            out.message(&format!("No spending found for {period}"));
        }
        return Ok(());
    }

    let period = month
        .as_deref()
        .map(format_month_label)
        .unwrap_or_else(|| "All Time".to_string());

    out.message(&format!("Spending: {period}"));
    out.message("");

    out.print_data(&rows, || {
        let cat_width = rows
            .iter()
            .map(|r| r.category.len())
            .max()
            .unwrap_or(8)
            .max("Category".len());
        let sep_width = cat_width + 2 + 10 + 4 + 12;
        println!(
            "{:<cat_width$} {:>10}   {:>12}",
            "Category", "Amount", "Transactions"
        );
        println!("{}", "─".repeat(sep_width));

        for row in &rows {
            let amount = format!("${:.2}", row.total.abs());
            println!(
                "{:<cat_width$} {:>10}   {:>12}",
                row.category, amount, row.count
            );
        }

        let (total, count) = spending_total(&rows);
        println!("{}", "─".repeat(sep_width));
        let total_str = format!("${:.2}", total.abs());
        println!("{:<cat_width$} {:>10}   {:>12}", "Total", total_str, count);
    });

    if rows.iter().any(|r| r.category == "Uncategorized") {
        out.message("");
        out.message("Tip: add rules to ~/.config/penny/config.toml to categorize transactions");
    }

    Ok(())
}

/// Parse flexible month input into YYYY-MM format.
/// Accepts: "2", "02", "2026-2", "2026-02"
fn parse_month(input: &str) -> anyhow::Result<String> {
    let err = || anyhow::anyhow!("invalid month '{input}' – use a number (2) or YYYY-MM (2026-02)");

    let (year, month) = if let Some((year_str, month_str)) = input.split_once('-') {
        let year: u32 = year_str.parse().map_err(|_| err())?;
        let month: u32 = month_str.parse().map_err(|_| err())?;
        (year, month)
    } else {
        let month: u32 = input.parse().map_err(|_| err())?;
        let year: u32 = chrono::Local::now().year() as u32;
        (year, month)
    };

    if !(1..=12).contains(&month) {
        anyhow::bail!("invalid month '{input}' – month must be 1-12");
    }
    if !(2000..=2099).contains(&year) {
        anyhow::bail!("invalid year in '{input}' – year must be 2000-2099");
    }

    Ok(format!("{year:04}-{month:02}"))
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_month_bare_number() {
        let year = chrono::Local::now().format("%Y").to_string();
        assert_eq!(parse_month("2").unwrap(), format!("{year}-02"));
        assert_eq!(parse_month("02").unwrap(), format!("{year}-02"));
        assert_eq!(parse_month("12").unwrap(), format!("{year}-12"));
    }

    #[test]
    fn parse_month_with_year() {
        assert_eq!(parse_month("2026-2").unwrap(), "2026-02");
        assert_eq!(parse_month("2026-02").unwrap(), "2026-02");
        assert_eq!(parse_month("2025-12").unwrap(), "2025-12");
    }

    #[test]
    fn parse_month_invalid_month() {
        assert!(parse_month("0").is_err());
        assert!(parse_month("13").is_err());
        assert!(parse_month("abc").is_err());
        assert!(parse_month("2026-0").is_err());
        assert!(parse_month("2026-13").is_err());
    }

    #[test]
    fn parse_month_invalid_year() {
        assert!(parse_month("1999-01").is_err());
        assert!(parse_month("2100-01").is_err());
        assert!(parse_month("0-01").is_err());
    }
}
