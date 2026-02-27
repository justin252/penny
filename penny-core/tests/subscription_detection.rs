use chrono::NaiveDate;
use rusqlite::Connection;
use rust_decimal::Decimal;
use std::str::FromStr;

use penny_core::db;
use penny_core::models::subscription::{Frequency, SubscriptionStatus};
use penny_core::modules::subscriptions;

fn setup_db_with_transactions(conn: &Connection) {
    db::init_db(conn).unwrap();

    // Create a test account
    conn.execute(
        "INSERT INTO accounts (name, account_type) VALUES ('test', 'checking')",
        [],
    )
    .unwrap();

    // Insert 6 months of Netflix charges (monthly)
    for i in 1..=6 {
        let date = format!("2025-{i:02}-15");
        let hash = format!("netflix-{i}");
        conn.execute(
            "INSERT INTO transactions (account_id, date, amount, description, import_hash) \
             VALUES (1, ?1, '-15.99', 'NETFLIX.COM', ?2)",
            rusqlite::params![date, hash],
        )
        .unwrap();
    }

    // Insert 4 months of Spotify charges (monthly)
    for i in 1..=4 {
        let date = format!("2025-{i:02}-01");
        let hash = format!("spotify-{i}");
        conn.execute(
            "INSERT INTO transactions (account_id, date, amount, description, import_hash) \
             VALUES (1, ?1, '-9.99', 'SPOTIFY LLC', ?2)",
            rusqlite::params![date, hash],
        )
        .unwrap();
    }

    // Insert 2 random one-off charges (should not be detected)
    conn.execute(
        "INSERT INTO transactions (account_id, date, amount, description, import_hash) \
         VALUES (1, '2025-03-10', '-42.50', 'RANDOM SHOP', 'random-1')",
        [],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO transactions (account_id, date, amount, description, import_hash) \
         VALUES (1, '2025-05-22', '-18.00', 'ANOTHER STORE', 'random-2')",
        [],
    )
    .unwrap();
}

#[test]
fn end_to_end_subscription_detection() {
    let conn = Connection::open_in_memory().unwrap();
    setup_db_with_transactions(&conn);

    // Fetch transactions from DB
    let transactions = db::transactions::all_transactions(&conn).unwrap();
    assert_eq!(transactions.len(), 12); // 6 netflix + 4 spotify + 2 random

    // Detect recurring patterns (as_of shortly after last charge)
    let as_of = NaiveDate::from_ymd_opt(2025, 7, 1).unwrap();
    let patterns = subscriptions::detect_recurring(&transactions, as_of);

    // Should detect Netflix and Spotify, not random charges
    assert_eq!(patterns.len(), 2);
    let merchants: Vec<&str> = patterns.iter().map(|p| p.merchant.as_str()).collect();
    assert!(merchants.contains(&"netflix"));
    assert!(merchants.contains(&"spotify"));

    // Verify Netflix pattern details
    let netflix = patterns.iter().find(|p| p.merchant == "netflix").unwrap();
    assert_eq!(netflix.frequency, Frequency::Monthly);
    assert_eq!(netflix.amount, Decimal::from_str("15.99").unwrap());
    assert!(netflix.confidence >= 0.7);
    assert!(netflix.next_expected.is_some());

    // Sync to DB
    let result = db::subscriptions::sync_subscriptions(&conn, &patterns).unwrap();
    assert_eq!(result.new, 2);
    assert_eq!(result.updated, 0);
    assert_eq!(result.possibly_cancelled, 0);

    // Query all subscriptions
    let subs = db::subscriptions::query_subscriptions(&conn, None).unwrap();
    assert_eq!(subs.len(), 2);

    // Query active only
    let active = db::subscriptions::query_subscriptions(&conn, Some("active")).unwrap();
    assert_eq!(active.len(), 2);

    // Monthly total should include both
    let monthly = subscriptions::monthly_recurring_total(&patterns);
    assert!(monthly > Decimal::from_str("25").unwrap());

    // Now simulate Spotify going away: re-sync with only Netflix
    let netflix_only: Vec<_> = patterns
        .iter()
        .filter(|p| p.merchant == "netflix")
        .cloned()
        .collect();
    let result = db::subscriptions::sync_subscriptions(&conn, &netflix_only).unwrap();
    assert_eq!(result.updated, 1); // netflix updated
    assert_eq!(result.possibly_cancelled, 1); // spotify cancelled

    let cancelled =
        db::subscriptions::query_subscriptions(&conn, Some("possibly_cancelled")).unwrap();
    assert_eq!(cancelled.len(), 1);
    assert_eq!(cancelled[0].merchant, "spotify");
    assert_eq!(cancelled[0].status, SubscriptionStatus::PossiblyCancelled);
}
