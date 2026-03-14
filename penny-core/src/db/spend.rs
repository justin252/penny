use rusqlite::Connection;
use rust_decimal::Decimal;
use serde::Serialize;

use crate::error::PennyError;

#[derive(Debug, Serialize)]
pub struct SpendingRow {
    pub category: String,
    pub total: Decimal,
    pub count: i64,
}

/// Query spending grouped by category. Filters to expenses (amount < 0).
/// Returns rows sorted by total descending (largest expense first).
pub fn query_spending(
    conn: &Connection,
    month: Option<&str>,
    category_prefix: Option<&str>,
) -> Result<Vec<SpendingRow>, PennyError> {
    let mut sql = String::from(
        "SELECT COALESCE(c.full_path, 'Uncategorized') as category,
                SUM(t.amount) as total,
                COUNT(*) as count
         FROM transactions t
         LEFT JOIN categories c ON t.category_id = c.id
         WHERE CAST(t.amount AS REAL) < 0",
    );
    let mut params: Vec<Box<dyn rusqlite::types::ToSql>> = Vec::new();

    if let Some(m) = month {
        sql.push_str(" AND t.date LIKE ?");
        params.push(Box::new(format!("{m}%")));
    }

    if let Some(prefix) = category_prefix {
        sql.push_str(" AND (c.full_path = ? OR c.full_path LIKE ?)");
        params.push(Box::new(prefix.to_string()));
        params.push(Box::new(format!("{prefix} > %")));
    }

    sql.push_str(" GROUP BY category ORDER BY CAST(total AS REAL) ASC");

    let param_refs: Vec<&dyn rusqlite::types::ToSql> = params.iter().map(|p| p.as_ref()).collect();
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt
        .query_map(param_refs.as_slice(), |row| {
            let category: String = row.get(0)?;
            let total: f64 = row.get(1)?;
            let count: i64 = row.get(2)?;
            Ok((category, total, count))
        })?
        .collect::<Result<Vec<_>, _>>()?;

    rows.into_iter()
        .map(|(category, total_f64, count)| {
            let total = Decimal::try_from(total_f64)
                .map_err(|e| PennyError::Import(format!("can't convert sum {total_f64}: {e}")))?;
            Ok(SpendingRow {
                category,
                total,
                count,
            })
        })
        .collect()
}

/// Compute the total across all spending rows.
pub fn spending_total(rows: &[SpendingRow]) -> (Decimal, i64) {
    rows.iter()
        .fold((Decimal::ZERO, 0i64), |(total, count), row| {
            (total + row.total, count + row.count)
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::transactions::{insert_transaction, InsertTransaction};
    use crate::db::{self, accounts, categories};

    fn setup_with_data() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        db::init_db(&conn).unwrap();
        let acct_id = accounts::ensure_account(&conn, "Test", Some("credit")).unwrap();
        let food_id = categories::ensure_category(&conn, "Food > Restaurants").unwrap();
        let grocery_id = categories::ensure_category(&conn, "Food > Groceries").unwrap();
        let transport_id = categories::ensure_category(&conn, "Transport").unwrap();

        // Jan transactions
        insert_transaction(
            &conn,
            &InsertTransaction {
                account_id: acct_id,
                date: "2026-01-15",
                amount: "-42.50",
                description: "Coffee",
                bank_category: None,
                category_id: Some(food_id),
                import_hash: "h1",
            },
        )
        .unwrap();
        insert_transaction(
            &conn,
            &InsertTransaction {
                account_id: acct_id,
                date: "2026-01-16",
                amount: "-87.33",
                description: "Grocery",
                bank_category: None,
                category_id: Some(grocery_id),
                import_hash: "h2",
            },
        )
        .unwrap();
        insert_transaction(
            &conn,
            &InsertTransaction {
                account_id: acct_id,
                date: "2026-01-17",
                amount: "-23.45",
                description: "Uber",
                bank_category: None,
                category_id: Some(transport_id),
                import_hash: "h3",
            },
        )
        .unwrap();

        // Feb transaction
        insert_transaction(
            &conn,
            &InsertTransaction {
                account_id: acct_id,
                date: "2026-02-01",
                amount: "-15.00",
                description: "Lunch",
                bank_category: None,
                category_id: Some(food_id),
                import_hash: "h4",
            },
        )
        .unwrap();

        // Uncategorized
        insert_transaction(
            &conn,
            &InsertTransaction {
                account_id: acct_id,
                date: "2026-01-18",
                amount: "-10.00",
                description: "Random",
                bank_category: None,
                category_id: None,
                import_hash: "h5",
            },
        )
        .unwrap();

        // Credit (positive) — should be excluded from spending
        insert_transaction(
            &conn,
            &InsertTransaction {
                account_id: acct_id,
                date: "2026-01-20",
                amount: "50.00",
                description: "Refund",
                bank_category: None,
                category_id: None,
                import_hash: "h6",
            },
        )
        .unwrap();

        conn
    }

    #[test]
    fn spending_all_time() {
        let conn = setup_with_data();
        let rows = query_spending(&conn, None, None).unwrap();
        assert!(!rows.is_empty());
        let (total, count) = spending_total(&rows);
        assert_eq!(total, Decimal::new(-17828, 2)); // -42.50 - 87.33 - 23.45 - 15.00 - 10.00
        assert_eq!(count, 5);
    }

    #[test]
    fn spending_by_month() {
        let conn = setup_with_data();
        let rows = query_spending(&conn, Some("2026-01"), None).unwrap();
        let (total, count) = spending_total(&rows);
        assert_eq!(total, Decimal::new(-16328, 2)); // -42.50 - 87.33 - 23.45 - 10.00
        assert_eq!(count, 4);
    }

    #[test]
    fn spending_by_category() {
        let conn = setup_with_data();
        let rows = query_spending(&conn, None, Some("Food")).unwrap();
        let (total, count) = spending_total(&rows);
        assert_eq!(total, Decimal::new(-14483, 2)); // -42.50 - 87.33 - 15.00
        assert_eq!(count, 3);
    }

    #[test]
    fn spending_excludes_credits() {
        let conn = setup_with_data();
        let rows = query_spending(&conn, None, None).unwrap();
        // Refund (+50) should not appear
        for row in &rows {
            assert!(row.total < Decimal::ZERO);
        }
    }

    #[test]
    fn spending_empty_result() {
        let conn = Connection::open_in_memory().unwrap();
        db::init_db(&conn).unwrap();
        let rows = query_spending(&conn, None, None).unwrap();
        assert!(rows.is_empty());
    }
}
