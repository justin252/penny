use std::str::FromStr;

use anyhow::Result;
use clap::Args;
use penny_core::db::Connection;
use penny_core::models::subscription::{Frequency, SubscriptionStatus};
use rust_decimal::Decimal;

#[derive(Args)]
pub struct SubscriptionsArgs {
    /// Filter by status: active, cancelled, all
    #[arg(long, short, default_value = "active")]
    pub status: String,

    /// Show annualized costs instead of monthly
    #[arg(long)]
    pub yearly: bool,

    /// Output as JSON
    #[arg(long)]
    pub json: bool,
}

pub fn run(
    args: &SubscriptionsArgs,
    _config: &penny_core::config::Config,
    conn: &Connection,
) -> Result<()> {
    // Fetch all transactions and detect recurring patterns
    let transactions = penny_core::db::transactions::all_transactions(conn)?;
    let as_of = chrono::Local::now().date_naive();
    let patterns = penny_core::modules::subscriptions::detect_recurring(&transactions, as_of);

    // Sync to DB
    let _sync_result = penny_core::db::subscriptions::sync_subscriptions(conn, &patterns)?;

    // Query based on status filter
    let status_filter = match args.status.as_str() {
        "all" => None,
        "cancelled" => Some("possibly_cancelled"),
        other => Some(other),
    };
    let subs = penny_core::db::subscriptions::query_subscriptions(conn, status_filter)?;

    if subs.is_empty() {
        println!("No subscriptions detected.");
        if transactions.is_empty() {
            println!("Run `penny import` to load transactions first.");
        }
        return Ok(());
    }

    if args.json {
        print_json(&subs, args.yearly)?;
        return Ok(());
    }

    // Print table
    println!(
        "{:<20} {:>10} {:>10} {:>14} {:>12}",
        "Service", "Amount", "Frequency", "Next expected", "Confidence"
    );
    println!("{}", "-".repeat(70));

    for sub in &subs {
        let display_amount = if args.yearly {
            annualize(&sub.amount, &sub.frequency)
        } else {
            sub.amount
        };

        let next = sub
            .next_expected
            .map(|d| d.to_string())
            .unwrap_or_else(|| "-".to_string());

        let confidence_dots = confidence_indicator(sub.confidence);

        let status_suffix = if sub.status == SubscriptionStatus::PossiblyCancelled {
            " (cancelled?)"
        } else {
            ""
        };

        println!(
            "{:<20} {:>10} {:>10} {:>14} {:>12}{}",
            truncate(&sub.merchant, 20),
            format!("${:.2}", display_amount),
            sub.frequency,
            next,
            confidence_dots,
            status_suffix,
        );
    }

    println!();

    // Monthly total (only active)
    let active_patterns: Vec<_> = patterns.iter().collect();
    let monthly_total = penny_core::modules::subscriptions::monthly_recurring_total(&patterns);
    let display_total = if args.yearly {
        monthly_total * Decimal::from(12)
    } else {
        monthly_total
    };
    let label = if args.yearly { "year" } else { "month" };
    println!(
        "Total recurring: ${:.2}/{} ({} subscriptions)",
        display_total,
        label,
        active_patterns.len()
    );

    // Show possibly cancelled if viewing active
    if args.status == "active" {
        let cancelled =
            penny_core::db::subscriptions::query_subscriptions(conn, Some("possibly_cancelled"))?;
        if !cancelled.is_empty() {
            println!();
            println!(
                "{} possibly cancelled subscription{}:",
                cancelled.len(),
                if cancelled.len() == 1 { "" } else { "s" }
            );
            for sub in &cancelled {
                println!(
                    "  {} (${:.2}/{}, last seen {})",
                    sub.merchant, sub.amount, sub.frequency, sub.last_seen
                );
            }
        }
    }

    Ok(())
}

fn annualize(amount: &Decimal, frequency: &Frequency) -> Decimal {
    match frequency {
        Frequency::Weekly => *amount * Decimal::from_str("52.14").expect("valid literal"),
        Frequency::Monthly => *amount * Decimal::from(12),
        Frequency::Yearly => *amount,
    }
}

fn confidence_indicator(confidence: f64) -> &'static str {
    if confidence >= 0.95 {
        "●●●●●"
    } else if confidence >= 0.9 {
        "●●●●○"
    } else if confidence >= 0.85 {
        "●●●○○"
    } else if confidence >= 0.8 {
        "●●○○○"
    } else {
        "●○○○○"
    }
}

fn truncate(s: &str, max: usize) -> String {
    if s.len() <= max {
        s.to_string()
    } else {
        format!("{}...", &s[..max - 3])
    }
}

fn print_json(subs: &[penny_core::models::subscription::Subscription], yearly: bool) -> Result<()> {
    print!("[");
    for (i, sub) in subs.iter().enumerate() {
        let display_amount = if yearly {
            annualize(&sub.amount, &sub.frequency)
        } else {
            sub.amount
        };
        if i > 0 {
            print!(",");
        }
        let next = sub
            .next_expected
            .map(|d| format!("\"{}\"", d))
            .unwrap_or_else(|| "null".to_string());
        print!(
            "{{\"merchant\":\"{}\",\"amount\":\"{:.2}\",\"frequency\":\"{}\",\
             \"last_seen\":\"{}\",\"next_expected\":{},\"status\":\"{}\",\
             \"confidence\":{:.2}}}",
            sub.merchant,
            display_amount,
            sub.frequency,
            sub.last_seen,
            next,
            sub.status,
            sub.confidence,
        );
    }
    println!("]");
    Ok(())
}
