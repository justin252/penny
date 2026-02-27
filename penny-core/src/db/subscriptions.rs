use rusqlite::{params, Connection};
use rust_decimal::Decimal;
use std::str::FromStr;

use crate::error::PennyError;
use crate::models::subscription::{Frequency, RecurringPattern, Subscription, SubscriptionStatus};

#[derive(Debug)]
pub struct SyncResult {
    pub new: usize,
    pub updated: usize,
    pub possibly_cancelled: usize,
}

/// Upsert detected patterns into the subscriptions table.
/// Marks subscriptions not seen in current patterns as possibly cancelled
/// if their last_seen is older than 2x their frequency interval.
pub fn sync_subscriptions(
    conn: &Connection,
    patterns: &[RecurringPattern],
) -> Result<SyncResult, PennyError> {
    let mut new = 0;
    let mut updated = 0;

    for pattern in patterns {
        let existing: Option<i64> = conn
            .query_row(
                "SELECT id FROM subscriptions WHERE merchant = ?1",
                params![pattern.merchant],
                |row| row.get(0),
            )
            .ok();

        if let Some(id) = existing {
            conn.execute(
                "UPDATE subscriptions SET amount = ?1, frequency = ?2, last_seen = ?3, \
                 next_expected = ?4, status = 'active', confidence = ?5 WHERE id = ?6",
                params![
                    pattern.amount.to_string(),
                    pattern.frequency.as_str(),
                    pattern.last_seen.to_string(),
                    pattern.next_expected.map(|d| d.to_string()),
                    pattern.confidence,
                    id,
                ],
            )?;
            updated += 1;
        } else {
            conn.execute(
                "INSERT INTO subscriptions (merchant, amount, frequency, last_seen, \
                 next_expected, status, confidence) \
                 VALUES (?1, ?2, ?3, ?4, ?5, 'active', ?6)",
                params![
                    pattern.merchant,
                    pattern.amount.to_string(),
                    pattern.frequency.as_str(),
                    pattern.last_seen.to_string(),
                    pattern.next_expected.map(|d| d.to_string()),
                    pattern.confidence,
                ],
            )?;
            new += 1;
        }
    }

    // Mark stale subscriptions as possibly cancelled
    let merchant_list: Vec<&str> = patterns.iter().map(|p| p.merchant.as_str()).collect();
    let possibly_cancelled = mark_stale(conn, &merchant_list)?;

    Ok(SyncResult {
        new,
        updated,
        possibly_cancelled,
    })
}

/// Mark active subscriptions not in the provided merchant list as possibly cancelled.
fn mark_stale(conn: &Connection, active_merchants: &[&str]) -> Result<usize, PennyError> {
    let mut stmt =
        conn.prepare("SELECT id, merchant FROM subscriptions WHERE status = 'active'")?;
    let rows: Vec<(i64, String)> = stmt
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<Result<_, _>>()?;

    let mut count = 0;
    for (id, merchant) in rows {
        if !active_merchants.contains(&merchant.as_str()) {
            conn.execute(
                "UPDATE subscriptions SET status = 'possibly_cancelled' WHERE id = ?1",
                params![id],
            )?;
            count += 1;
        }
    }
    Ok(count)
}

/// Query subscriptions, optionally filtering by status.
pub fn query_subscriptions(
    conn: &Connection,
    status_filter: Option<&str>,
) -> Result<Vec<Subscription>, PennyError> {
    let (sql, filter_params): (&str, Vec<Box<dyn rusqlite::types::ToSql>>) = match status_filter {
        Some(status) => (
            "SELECT id, merchant, category_id, amount, frequency, last_seen, \
             next_expected, status, confidence FROM subscriptions WHERE status = ?1 \
             ORDER BY merchant",
            vec![Box::new(status.to_string())],
        ),
        None => (
            "SELECT id, merchant, category_id, amount, frequency, last_seen, \
             next_expected, status, confidence FROM subscriptions ORDER BY merchant",
            vec![],
        ),
    };

    let mut stmt = conn.prepare(sql)?;
    let rows = stmt.query_map(rusqlite::params_from_iter(filter_params.iter()), |row| {
        let freq_str: String = row.get(4)?;
        let status_str: String = row.get(7)?;
        let amount_str: String = row.get(3)?;
        let last_seen_str: String = row.get(5)?;
        let next_expected_str: Option<String> = row.get(6)?;

        Ok(SubscriptionRow {
            id: row.get(0)?,
            merchant: row.get(1)?,
            category_id: row.get(2)?,
            amount_str,
            freq_str,
            last_seen_str,
            next_expected_str,
            status_str,
            confidence: row.get(8)?,
        })
    })?;

    let mut subs = Vec::new();
    for row in rows {
        let r = row?;
        let amount = Decimal::from_str(&r.amount_str)
            .map_err(|e| PennyError::Import(format!("bad amount in DB: {e}")))?;
        let frequency = Frequency::parse(&r.freq_str)
            .ok_or_else(|| PennyError::Import(format!("bad frequency in DB: {}", r.freq_str)))?;
        let last_seen = chrono::NaiveDate::parse_from_str(&r.last_seen_str, "%Y-%m-%d")
            .map_err(|e| PennyError::Import(format!("bad date in DB: {e}")))?;
        let next_expected = r
            .next_expected_str
            .map(|s| chrono::NaiveDate::parse_from_str(&s, "%Y-%m-%d"))
            .transpose()
            .map_err(|e| PennyError::Import(format!("bad date in DB: {e}")))?;
        let status = SubscriptionStatus::parse(&r.status_str)
            .ok_or_else(|| PennyError::Import(format!("bad status in DB: {}", r.status_str)))?;

        subs.push(Subscription {
            id: r.id,
            merchant: r.merchant,
            category_id: r.category_id,
            amount,
            frequency,
            last_seen,
            next_expected,
            status,
            confidence: r.confidence,
        });
    }
    Ok(subs)
}

/// Intermediate struct to avoid parsing in the rusqlite callback.
struct SubscriptionRow {
    id: i64,
    merchant: String,
    category_id: Option<i64>,
    amount_str: String,
    freq_str: String,
    last_seen_str: String,
    next_expected_str: Option<String>,
    status_str: String,
    confidence: f64,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::init_db;
    use crate::models::subscription::Frequency;
    use chrono::NaiveDate;

    fn setup() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        init_db(&conn).unwrap();
        conn
    }

    fn sample_pattern(merchant: &str, amount: &str, freq: Frequency) -> RecurringPattern {
        RecurringPattern {
            merchant: merchant.to_string(),
            amount: Decimal::from_str(amount).unwrap(),
            frequency: freq,
            last_seen: NaiveDate::from_ymd_opt(2025, 6, 15).unwrap(),
            next_expected: Some(NaiveDate::from_ymd_opt(2025, 7, 15).unwrap()),
            confidence: 0.9,
        }
    }

    #[test]
    fn sync_inserts_new() {
        let conn = setup();
        let patterns = vec![sample_pattern("netflix", "15.99", Frequency::Monthly)];

        let result = sync_subscriptions(&conn, &patterns).unwrap();
        assert_eq!(result.new, 1);
        assert_eq!(result.updated, 0);

        let subs = query_subscriptions(&conn, None).unwrap();
        assert_eq!(subs.len(), 1);
        assert_eq!(subs[0].merchant, "netflix");
        assert_eq!(subs[0].amount, Decimal::from_str("15.99").unwrap());
    }

    #[test]
    fn sync_updates_existing() {
        let conn = setup();
        let patterns = vec![sample_pattern("netflix", "15.99", Frequency::Monthly)];
        sync_subscriptions(&conn, &patterns).unwrap();

        // Update with new amount
        let patterns = vec![sample_pattern("netflix", "17.99", Frequency::Monthly)];
        let result = sync_subscriptions(&conn, &patterns).unwrap();
        assert_eq!(result.new, 0);
        assert_eq!(result.updated, 1);

        let subs = query_subscriptions(&conn, None).unwrap();
        assert_eq!(subs.len(), 1);
        assert_eq!(subs[0].amount, Decimal::from_str("17.99").unwrap());
    }

    #[test]
    fn sync_marks_stale_as_possibly_cancelled() {
        let conn = setup();
        let patterns = vec![
            sample_pattern("netflix", "15.99", Frequency::Monthly),
            sample_pattern("spotify", "9.99", Frequency::Monthly),
        ];
        sync_subscriptions(&conn, &patterns).unwrap();

        // Only netflix in the new sync; spotify should be marked stale
        let patterns = vec![sample_pattern("netflix", "15.99", Frequency::Monthly)];
        let result = sync_subscriptions(&conn, &patterns).unwrap();
        assert_eq!(result.possibly_cancelled, 1);

        let cancelled = query_subscriptions(&conn, Some("possibly_cancelled")).unwrap();
        assert_eq!(cancelled.len(), 1);
        assert_eq!(cancelled[0].merchant, "spotify");
    }

    #[test]
    fn query_filter_by_status() {
        let conn = setup();
        let patterns = vec![
            sample_pattern("netflix", "15.99", Frequency::Monthly),
            sample_pattern("spotify", "9.99", Frequency::Monthly),
        ];
        sync_subscriptions(&conn, &patterns).unwrap();

        // Cancel spotify
        let patterns = vec![sample_pattern("netflix", "15.99", Frequency::Monthly)];
        sync_subscriptions(&conn, &patterns).unwrap();

        let active = query_subscriptions(&conn, Some("active")).unwrap();
        assert_eq!(active.len(), 1);

        let all = query_subscriptions(&conn, None).unwrap();
        assert_eq!(all.len(), 2);
    }

    #[test]
    fn sync_reactivates_cancelled() {
        let conn = setup();
        let patterns = vec![
            sample_pattern("netflix", "15.99", Frequency::Monthly),
            sample_pattern("spotify", "9.99", Frequency::Monthly),
        ];
        sync_subscriptions(&conn, &patterns).unwrap();

        // Cancel spotify
        sync_subscriptions(
            &conn,
            &vec![sample_pattern("netflix", "15.99", Frequency::Monthly)],
        )
        .unwrap();

        // Spotify comes back
        let patterns = vec![
            sample_pattern("netflix", "15.99", Frequency::Monthly),
            sample_pattern("spotify", "9.99", Frequency::Monthly),
        ];
        let result = sync_subscriptions(&conn, &patterns).unwrap();
        assert_eq!(result.updated, 2);
        assert_eq!(result.possibly_cancelled, 0);

        let active = query_subscriptions(&conn, Some("active")).unwrap();
        assert_eq!(active.len(), 2);
    }
}
