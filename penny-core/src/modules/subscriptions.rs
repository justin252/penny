use chrono::NaiveDate;
use rust_decimal::Decimal;
use std::collections::HashMap;
use std::str::FromStr;

use crate::models::subscription::{Frequency, RecurringPattern};
use crate::models::transaction::Transaction;

/// Normalize a merchant description for grouping.
/// Lowercases, strips common suffixes, domain extensions, and trailing punctuation.
pub fn normalize_merchant(description: &str) -> String {
    let lower = description.to_lowercase();

    // Split into tokens, stripping domain-like suffixes within tokens (e.g. "netflix.com")
    let domain_suffixes = [".com", ".net", ".org", ".io", ".co"];
    let tokens: Vec<String> = lower
        .split_whitespace()
        .map(|t| {
            let mut s = t.to_string();
            for ext in &domain_suffixes {
                if let Some(stripped) = s.strip_suffix(ext) {
                    s = stripped.to_string();
                    break;
                }
            }
            s
        })
        .collect();

    // Strip trailing tokens that are common business suffixes
    let suffixes = ["inc", "llc", "com", "corp", "ltd"];
    let mut tokens: Vec<&str> = tokens.iter().map(|s| s.as_str()).collect();
    while let Some(last) = tokens.last() {
        let trimmed = last.trim_matches(|c: char| c.is_ascii_punctuation());
        if suffixes.contains(&trimmed) || trimmed.is_empty() {
            tokens.pop();
        } else {
            break;
        }
    }

    let joined = tokens.join(" ");
    joined
        .trim_end_matches(|c: char| c.is_ascii_punctuation())
        .to_string()
}

/// Detect recurring charge patterns from a set of transactions.
/// `as_of` is the reference date for recency scoring (typically today).
/// Requires at least 3 charges from the same merchant to consider it recurring.
pub fn detect_recurring(transactions: &[Transaction], as_of: NaiveDate) -> Vec<RecurringPattern> {
    let mut groups: HashMap<String, Vec<&Transaction>> = HashMap::new();
    for txn in transactions {
        let key = normalize_merchant(&txn.description);
        groups.entry(key).or_default().push(txn);
    }

    let mut patterns = Vec::new();

    for (merchant, mut txns) in groups {
        if txns.len() < 3 {
            continue;
        }

        txns.sort_by_key(|t| t.date);

        let intervals: Vec<i64> = txns
            .windows(2)
            .map(|w| (w[1].date - w[0].date).num_days())
            .collect();

        if intervals.is_empty() {
            continue;
        }

        let Some(frequency) = classify_frequency(&intervals) else {
            continue;
        };

        let amounts: Vec<Decimal> = txns.iter().map(|t| t.amount.abs()).collect();
        let median_amount = median_decimal(&amounts);

        let last_seen = txns.last().expect("non-empty after len check").date;
        let confidence = compute_confidence(&intervals, &amounts, last_seen, &frequency, as_of);

        if confidence < 0.7 {
            continue;
        }

        let next_expected =
            last_seen.checked_add_signed(chrono::Duration::days(frequency.typical_days()));

        patterns.push(RecurringPattern {
            merchant,
            amount: median_amount,
            frequency,
            last_seen,
            next_expected,
            confidence,
        });
    }

    patterns.sort_by(|a, b| a.merchant.cmp(&b.merchant));
    patterns
}

/// Classify intervals into a frequency bucket.
fn classify_frequency(intervals: &[i64]) -> Option<Frequency> {
    let mean = intervals.iter().sum::<i64>() as f64 / intervals.len() as f64;

    if (5.0..=10.0).contains(&mean) {
        Some(Frequency::Weekly)
    } else if (20.0..=40.0).contains(&mean) {
        Some(Frequency::Monthly)
    } else if (300.0..=400.0).contains(&mean) {
        Some(Frequency::Yearly)
    } else {
        None
    }
}

fn compute_confidence(
    intervals: &[i64],
    amounts: &[Decimal],
    last_seen: NaiveDate,
    frequency: &Frequency,
    as_of: NaiveDate,
) -> f64 {
    let expected_days = frequency.typical_days() as f64;

    // Interval consistency (weight: 0.35)
    let mean_interval = intervals.iter().sum::<i64>() as f64 / intervals.len() as f64;
    let variance = intervals
        .iter()
        .map(|&i| (i as f64 - mean_interval).powi(2))
        .sum::<f64>()
        / intervals.len() as f64;
    let std_dev = variance.sqrt();
    let interval_score = (1.0 - std_dev / expected_days).max(0.0);

    // Amount consistency (weight: 0.25)
    let median = median_decimal(amounts);
    let consistent_count = amounts
        .iter()
        .filter(|&&a| {
            let diff = (a - median).abs();
            let threshold = median * Decimal::from_str("0.1").expect("valid decimal literal");
            diff <= threshold
        })
        .count();
    let amount_score = consistent_count as f64 / amounts.len() as f64;

    // Recency (weight: 0.25)
    let days_since = (as_of - last_seen).num_days() as f64;
    let recency_score = if days_since <= expected_days * 2.0 {
        1.0
    } else {
        (1.0 - (days_since - expected_days * 2.0) / expected_days).max(0.0)
    };

    // Count bonus (weight: 0.15)
    let count = amounts.len();
    let count_score = if count >= 6 {
        1.0
    } else {
        0.7 + (count as f64 - 3.0) * 0.1
    };

    0.35 * interval_score + 0.25 * amount_score + 0.25 * recency_score + 0.15 * count_score
}

fn median_decimal(values: &[Decimal]) -> Decimal {
    let mut sorted = values.to_vec();
    sorted.sort();
    let len = sorted.len();
    if len == 0 {
        return Decimal::ZERO;
    }
    if len.is_multiple_of(2) {
        (sorted[len / 2 - 1] + sorted[len / 2]) / Decimal::from(2)
    } else {
        sorted[len / 2]
    }
}

/// Calculate the total monthly cost of a set of recurring patterns.
pub fn monthly_recurring_total(patterns: &[RecurringPattern]) -> Decimal {
    patterns
        .iter()
        .map(|p| match p.frequency {
            Frequency::Weekly => p.amount * Decimal::from_str("4.33").expect("valid literal"),
            Frequency::Monthly => p.amount,
            Frequency::Yearly => p.amount / Decimal::from(12),
        })
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_txn(description: &str, amount: &str, date: &str) -> Transaction {
        Transaction {
            id: 0,
            account_id: 1,
            date: NaiveDate::parse_from_str(date, "%Y-%m-%d").unwrap(),
            amount: Decimal::from_str(amount).unwrap(),
            description: description.to_string(),
            bank_category: None,
            category_id: None,
            notes: None,
            import_hash: String::new(),
        }
    }

    // --- normalize_merchant tests ---

    #[test]
    fn normalize_lowercase() {
        assert_eq!(normalize_merchant("NETFLIX"), "netflix");
    }

    #[test]
    fn normalize_strips_inc() {
        assert_eq!(normalize_merchant("Netflix Inc"), "netflix");
    }

    #[test]
    fn normalize_strips_llc() {
        assert_eq!(normalize_merchant("SPOTIFY LLC"), "spotify");
    }

    #[test]
    fn normalize_strips_dotcom_inline() {
        assert_eq!(normalize_merchant("NETFLIX.COM"), "netflix");
    }

    #[test]
    fn normalize_strips_dotcom_as_word() {
        assert_eq!(normalize_merchant("HULU .COM"), "hulu");
    }

    #[test]
    fn normalize_same_key_for_variants() {
        let a = normalize_merchant("NETFLIX.COM");
        let b = normalize_merchant("Netflix Inc");
        assert_eq!(a, b);
    }

    #[test]
    fn normalize_preserves_meaningful_words() {
        assert_eq!(normalize_merchant("Amazon Prime"), "amazon prime");
    }

    #[test]
    fn normalize_strips_corp() {
        assert_eq!(normalize_merchant("APPLE CORP"), "apple");
    }

    #[test]
    fn normalize_strips_ltd() {
        assert_eq!(normalize_merchant("WIDGET LTD"), "widget");
    }

    #[test]
    fn normalize_trailing_punctuation() {
        assert_eq!(normalize_merchant("NETFLIX, INC."), "netflix");
    }

    // --- classify_frequency tests ---

    #[test]
    fn classify_weekly() {
        assert_eq!(classify_frequency(&[7, 7, 7]), Some(Frequency::Weekly));
    }

    #[test]
    fn classify_monthly() {
        assert_eq!(
            classify_frequency(&[30, 31, 30, 31]),
            Some(Frequency::Monthly)
        );
    }

    #[test]
    fn classify_yearly() {
        assert_eq!(classify_frequency(&[365, 366]), Some(Frequency::Yearly));
    }

    #[test]
    fn classify_irregular_returns_none() {
        // Mean ~50 days: doesn't match any bucket
        assert_eq!(classify_frequency(&[42, 55, 48]), None);
    }

    // --- detect_recurring tests ---

    #[test]
    fn detect_monthly_subscription() {
        let as_of = NaiveDate::from_ymd_opt(2025, 7, 1).unwrap();
        let txns: Vec<Transaction> = (0..6)
            .map(|i| make_txn("NETFLIX.COM", "-15.99", &format!("2025-{:02}-15", i + 1)))
            .collect();

        let patterns = detect_recurring(&txns, as_of);
        assert_eq!(patterns.len(), 1);
        assert_eq!(patterns[0].merchant, "netflix");
        assert_eq!(patterns[0].frequency, Frequency::Monthly);
        assert_eq!(patterns[0].amount, Decimal::from_str("15.99").unwrap());
    }

    #[test]
    fn detect_requires_minimum_3_charges() {
        let as_of = NaiveDate::from_ymd_opt(2025, 3, 1).unwrap();
        let txns = vec![
            make_txn("NETFLIX.COM", "-15.99", "2025-01-15"),
            make_txn("NETFLIX.COM", "-15.99", "2025-02-15"),
        ];

        let patterns = detect_recurring(&txns, as_of);
        assert!(patterns.is_empty());
    }

    #[test]
    fn detect_groups_by_normalized_merchant() {
        let as_of = NaiveDate::from_ymd_opt(2025, 5, 1).unwrap();
        let txns = vec![
            make_txn("NETFLIX INC", "-15.99", "2025-01-15"),
            make_txn("Netflix Inc", "-15.99", "2025-02-15"),
            make_txn("NETFLIX.COM", "-15.99", "2025-03-15"),
            make_txn("netflix", "-15.99", "2025-04-15"),
        ];

        let patterns = detect_recurring(&txns, as_of);
        assert_eq!(patterns.len(), 1);
    }

    #[test]
    fn detect_skips_irregular_intervals() {
        let as_of = NaiveDate::from_ymd_opt(2025, 5, 1).unwrap();
        let txns = vec![
            make_txn("RANDOM STORE", "-25.00", "2025-01-01"),
            make_txn("RANDOM STORE", "-25.00", "2025-01-10"),
            make_txn("RANDOM STORE", "-25.00", "2025-03-20"),
            make_txn("RANDOM STORE", "-25.00", "2025-04-01"),
        ];

        let patterns = detect_recurring(&txns, as_of);
        assert!(patterns.is_empty());
    }

    #[test]
    fn detect_multiple_subscriptions() {
        let as_of = NaiveDate::from_ymd_opt(2025, 5, 1).unwrap();
        let mut txns = Vec::new();
        for i in 0..4 {
            txns.push(make_txn(
                "NETFLIX.COM",
                "-15.99",
                &format!("2025-{:02}-15", i + 1),
            ));
            txns.push(make_txn(
                "SPOTIFY LLC",
                "-9.99",
                &format!("2025-{:02}-01", i + 1),
            ));
        }

        let patterns = detect_recurring(&txns, as_of);
        assert_eq!(patterns.len(), 2);
        let merchants: Vec<&str> = patterns.iter().map(|p| p.merchant.as_str()).collect();
        assert!(merchants.contains(&"netflix"));
        assert!(merchants.contains(&"spotify"));
    }

    #[test]
    fn detect_sets_next_expected() {
        let as_of = NaiveDate::from_ymd_opt(2025, 5, 1).unwrap();
        let txns: Vec<Transaction> = (0..4)
            .map(|i| make_txn("NETFLIX", "-15.99", &format!("2025-{:02}-15", i + 1)))
            .collect();

        let patterns = detect_recurring(&txns, as_of);
        assert_eq!(patterns.len(), 1);
        assert!(patterns[0].next_expected.is_some());
    }

    // --- monthly_recurring_total tests ---

    #[test]
    fn monthly_total_monthly_subs() {
        let patterns = vec![
            RecurringPattern {
                merchant: "netflix".to_string(),
                amount: Decimal::from_str("15.99").unwrap(),
                frequency: Frequency::Monthly,
                last_seen: NaiveDate::from_ymd_opt(2025, 6, 15).unwrap(),
                next_expected: None,
                confidence: 0.9,
            },
            RecurringPattern {
                merchant: "spotify".to_string(),
                amount: Decimal::from_str("9.99").unwrap(),
                frequency: Frequency::Monthly,
                last_seen: NaiveDate::from_ymd_opt(2025, 6, 1).unwrap(),
                next_expected: None,
                confidence: 0.85,
            },
        ];

        let total = monthly_recurring_total(&patterns);
        assert_eq!(total, Decimal::from_str("25.98").unwrap());
    }

    #[test]
    fn monthly_total_yearly_sub() {
        let patterns = vec![RecurringPattern {
            merchant: "prime".to_string(),
            amount: Decimal::from_str("120.00").unwrap(),
            frequency: Frequency::Yearly,
            last_seen: NaiveDate::from_ymd_opt(2025, 1, 1).unwrap(),
            next_expected: None,
            confidence: 0.9,
        }];

        let total = monthly_recurring_total(&patterns);
        assert_eq!(total, Decimal::from_str("10").unwrap());
    }

    #[test]
    fn monthly_total_weekly_sub() {
        let patterns = vec![RecurringPattern {
            merchant: "gym".to_string(),
            amount: Decimal::from_str("10.00").unwrap(),
            frequency: Frequency::Weekly,
            last_seen: NaiveDate::from_ymd_opt(2025, 6, 1).unwrap(),
            next_expected: None,
            confidence: 0.9,
        }];

        let total = monthly_recurring_total(&patterns);
        assert_eq!(total, Decimal::from_str("43.30").unwrap());
    }

    #[test]
    fn monthly_total_empty() {
        assert_eq!(monthly_recurring_total(&[]), Decimal::ZERO);
    }

    // --- median tests ---

    #[test]
    fn median_odd_count() {
        let vals = vec![Decimal::from(1), Decimal::from(3), Decimal::from(5)];
        assert_eq!(median_decimal(&vals), Decimal::from(3));
    }

    #[test]
    fn median_even_count() {
        let vals = vec![
            Decimal::from(1),
            Decimal::from(2),
            Decimal::from(3),
            Decimal::from(4),
        ];
        assert_eq!(median_decimal(&vals), Decimal::from_str("2.5").unwrap());
    }

    #[test]
    fn median_empty() {
        assert_eq!(median_decimal(&[]), Decimal::ZERO);
    }
}
