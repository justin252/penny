use std::str::FromStr;

use rusqlite::Connection;
use rust_decimal::Decimal;

use crate::error::PennyError;

use super::categories::ensure_category;

#[derive(Debug)]
pub struct BudgetStatus {
    pub budget_id: i64,
    pub category_path: String,
    pub period: String,
    pub limit: Decimal,
    pub spent: Decimal,
    pub remaining: Decimal,
    pub percent_used: f64,
    pub over_budget: bool,
    pub alert: bool,
}

/// Create or update a budget for a category. Returns the budget id.
pub fn create_budget(
    conn: &Connection,
    category_path: &str,
    period: &str,
    amount: Decimal,
    alert_threshold: f64,
) -> Result<i64, PennyError> {
    let category_id = ensure_category(conn, category_path)?;
    conn.execute(
        "INSERT INTO budgets (category_id, period, amount, alert_threshold)
         VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(category_id, period) DO UPDATE SET amount = ?3, alert_threshold = ?4",
        rusqlite::params![category_id, period, amount.to_string(), alert_threshold],
    )?;

    let id: i64 = conn.query_row(
        "SELECT id FROM budgets WHERE category_id = ?1 AND period = ?2",
        rusqlite::params![category_id, period],
        |row| row.get(0),
    )?;
    Ok(id)
}

/// Delete a budget by id.
pub fn delete_budget(conn: &Connection, id: i64) -> Result<(), PennyError> {
    let affected = conn.execute("DELETE FROM budgets WHERE id = ?1", rusqlite::params![id])?;
    if affected == 0 {
        return Err(PennyError::Budget(format!("no budget with id {id}")));
    }
    Ok(())
}

/// Query budget status for a given month (YYYY-MM).
/// For each budget, sums spending in that category (and subcategories) using exact
/// Decimal arithmetic in Rust, matching the pattern from spending.rs.
pub fn query_budget_status(
    conn: &Connection,
    month: &str,
) -> Result<Vec<BudgetStatus>, PennyError> {
    let mut stmt = conn.prepare(
        "SELECT b.id, c.full_path, b.period, b.amount, b.alert_threshold
         FROM budgets b
         JOIN categories c ON c.id = b.category_id
         ORDER BY c.full_path",
    )?;

    let budgets: Vec<(i64, String, String, String, f64)> = stmt
        .query_map([], |row| {
            Ok((
                row.get(0)?,
                row.get(1)?,
                row.get(2)?,
                row.get(3)?,
                row.get(4)?,
            ))
        })?
        .collect::<Result<_, _>>()?;

    let mut results = Vec::new();

    for (budget_id, category_path, period, amount_str, alert_threshold) in budgets {
        let limit = Decimal::from_str(&amount_str)
            .map_err(|e| PennyError::Budget(format!("invalid budget amount: {e}")))?;

        // Sum spending in Rust with exact Decimal, matching spending.rs pattern.
        // Fetch all matching transactions and aggregate.
        let date_prefix = format!("{month}%");
        let category_pattern = format!("{category_path}%");
        let mut txn_stmt = conn.prepare(
            "SELECT t.amount FROM transactions t
             JOIN categories c ON c.id = t.category_id
             WHERE t.date LIKE ?1 AND c.full_path LIKE ?2",
        )?;
        let amounts: Vec<String> = txn_stmt
            .query_map(rusqlite::params![date_prefix, category_pattern], |row| {
                row.get(0)
            })?
            .collect::<Result<_, _>>()?;

        let mut spent = Decimal::ZERO;
        for amount_str in &amounts {
            let amount = Decimal::from_str(amount_str)
                .map_err(|e| PennyError::Budget(format!("can't parse amount: {e}")))?;
            if amount < Decimal::ZERO {
                spent += amount.abs();
            }
        }

        let remaining = limit - spent;
        let percent_used = if limit.is_zero() {
            0.0
        } else {
            use rust_decimal::prelude::ToPrimitive;
            (spent.to_f64().unwrap_or(0.0) / limit.to_f64().unwrap_or(1.0)) * 100.0
        };

        results.push(BudgetStatus {
            budget_id,
            category_path,
            period,
            limit,
            spent,
            remaining,
            percent_used,
            over_budget: spent > limit,
            alert: percent_used >= alert_threshold * 100.0,
        });
    }

    Ok(results)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::transactions::{insert_transaction, InsertTransaction};
    use crate::db::{self, accounts, categories};

    fn setup() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        db::init_db(&conn).unwrap();
        conn
    }

    fn setup_with_account(conn: &Connection) -> i64 {
        accounts::ensure_account(conn, "Test", Some("checking")).unwrap()
    }

    fn add_txn(conn: &Connection, acct: i64, date: &str, amount: &str, category: &str, hash: &str) {
        let cat_id = categories::ensure_category(conn, category).unwrap();
        insert_transaction(
            conn,
            &InsertTransaction {
                account_id: acct,
                date,
                amount,
                description: "test",
                bank_category: None,
                category_id: Some(cat_id),
                import_hash: hash,
            },
        )
        .unwrap();
    }

    #[test]
    fn create_and_query_budget() {
        let conn = setup();
        let id = create_budget(&conn, "Food", "monthly", "500".parse().unwrap(), 0.8).unwrap();
        assert!(id > 0);

        let statuses = query_budget_status(&conn, "2026-02").unwrap();
        assert_eq!(statuses.len(), 1);
        assert_eq!(statuses[0].category_path, "Food");
        assert_eq!(statuses[0].spent, Decimal::ZERO);
        assert!(!statuses[0].over_budget);
    }

    #[test]
    fn budget_tracks_spending() {
        let conn = setup();
        let acct = setup_with_account(&conn);
        create_budget(&conn, "Food", "monthly", "200".parse().unwrap(), 0.8).unwrap();

        add_txn(&conn, acct, "2026-02-01", "-50.00", "Food", "h1");
        add_txn(&conn, acct, "2026-02-15", "-75.00", "Food", "h2");

        let statuses = query_budget_status(&conn, "2026-02").unwrap();
        let s = &statuses[0];
        assert_eq!(s.spent, Decimal::new(12500, 2));
        assert_eq!(s.remaining, Decimal::new(7500, 2));
        assert!(!s.over_budget);
    }

    #[test]
    fn budget_includes_subcategories() {
        let conn = setup();
        let acct = setup_with_account(&conn);
        create_budget(&conn, "Food", "monthly", "300".parse().unwrap(), 0.8).unwrap();

        add_txn(&conn, acct, "2026-02-01", "-100.00", "Food", "h1");
        add_txn(
            &conn,
            acct,
            "2026-02-10",
            "-80.00",
            "Food > Restaurants",
            "h2",
        );

        let statuses = query_budget_status(&conn, "2026-02").unwrap();
        let s = &statuses[0];
        assert_eq!(s.spent, Decimal::new(18000, 2));
    }

    #[test]
    fn budget_over_budget_flag() {
        let conn = setup();
        let acct = setup_with_account(&conn);
        create_budget(&conn, "Coffee", "monthly", "50".parse().unwrap(), 0.8).unwrap();

        add_txn(&conn, acct, "2026-02-01", "-30.00", "Coffee", "h1");
        add_txn(&conn, acct, "2026-02-15", "-25.00", "Coffee", "h2");

        let statuses = query_budget_status(&conn, "2026-02").unwrap();
        let s = &statuses[0];
        assert!(s.over_budget);
        assert!(s.remaining < Decimal::ZERO);
    }

    #[test]
    fn budget_alert_threshold() {
        let conn = setup();
        let acct = setup_with_account(&conn);
        create_budget(&conn, "Transport", "monthly", "100".parse().unwrap(), 0.8).unwrap();

        add_txn(&conn, acct, "2026-02-01", "-85.00", "Transport", "h1");

        let statuses = query_budget_status(&conn, "2026-02").unwrap();
        let s = &statuses[0];
        assert!(s.alert);
        assert!(!s.over_budget);
    }

    #[test]
    fn budget_upsert_on_duplicate() {
        let conn = setup();
        create_budget(&conn, "Food", "monthly", "500".parse().unwrap(), 0.8).unwrap();
        create_budget(&conn, "Food", "monthly", "600".parse().unwrap(), 0.9).unwrap();

        let statuses = query_budget_status(&conn, "2026-02").unwrap();
        assert_eq!(statuses.len(), 1);
        assert_eq!(statuses[0].limit, Decimal::new(600, 0));
    }

    #[test]
    fn delete_budget_works() {
        let conn = setup();
        let id = create_budget(&conn, "Food", "monthly", "500".parse().unwrap(), 0.8).unwrap();
        delete_budget(&conn, id).unwrap();

        let statuses = query_budget_status(&conn, "2026-02").unwrap();
        assert!(statuses.is_empty());
    }

    #[test]
    fn delete_nonexistent_budget_errors() {
        let conn = setup();
        let result = delete_budget(&conn, 999);
        assert!(result.is_err());
    }

    #[test]
    fn budget_ignores_other_months() {
        let conn = setup();
        let acct = setup_with_account(&conn);
        create_budget(&conn, "Food", "monthly", "200".parse().unwrap(), 0.8).unwrap();

        add_txn(&conn, acct, "2026-01-15", "-100.00", "Food", "h1");
        add_txn(&conn, acct, "2026-02-01", "-50.00", "Food", "h2");

        let statuses = query_budget_status(&conn, "2026-02").unwrap();
        assert_eq!(statuses[0].spent, Decimal::new(5000, 2));
    }

    #[test]
    fn budget_ignores_positive_amounts() {
        let conn = setup();
        let acct = setup_with_account(&conn);
        create_budget(&conn, "Food", "monthly", "200".parse().unwrap(), 0.8).unwrap();

        add_txn(&conn, acct, "2026-02-01", "-50.00", "Food", "h1");
        add_txn(&conn, acct, "2026-02-15", "25.00", "Food", "h2");

        let statuses = query_budget_status(&conn, "2026-02").unwrap();
        assert_eq!(statuses[0].spent, Decimal::new(5000, 2));
    }
}
