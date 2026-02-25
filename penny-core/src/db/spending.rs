use std::collections::BTreeMap;
use std::str::FromStr;

use rusqlite::Connection;
use rust_decimal::Decimal;

use crate::error::PennyError;

#[derive(Debug)]
pub struct SpendingRow {
    pub category: String,
    pub total: Decimal,
    pub count: i64,
}

/// Query spending grouped by category. Filters to expenses (amount < 0).
/// Returns rows sorted by total ascending (largest expense first, since negative).
/// Aggregates amounts in Rust with exact Decimal arithmetic.
pub fn query_spending(
    conn: &Connection,
    month: Option<&str>,
    category_prefix: Option<&str>,
) -> Result<Vec<SpendingRow>, PennyError> {
    let mut sql = String::from(
        "SELECT COALESCE(c.full_path, 'Uncategorized') as category, t.amount
         FROM transactions t
         LEFT JOIN categories c ON t.category_id = c.id
         WHERE 1=1",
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

    let param_refs: Vec<&dyn rusqlite::types::ToSql> = params.iter().map(|p| p.as_ref()).collect();
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt
        .query_map(param_refs.as_slice(), |row| {
            let category: String = row.get(0)?;
            let amount_str: String = row.get(1)?;
            Ok((category, amount_str))
        })?
        .collect::<Result<Vec<_>, _>>()?;

    // Group by category and sum in Rust with exact Decimal
    let mut groups: BTreeMap<String, (Decimal, i64)> = BTreeMap::new();
    for (category, amount_str) in rows {
        let amount = Decimal::from_str(&amount_str)
            .map_err(|e| PennyError::Import(format!("can't parse amount '{amount_str}': {e}")))?;
        if amount >= Decimal::ZERO {
            continue; // Skip credits
        }
        let entry = groups.entry(category).or_insert((Decimal::ZERO, 0));
        entry.0 += amount;
        entry.1 += 1;
    }

    let mut result: Vec<SpendingRow> = groups
        .into_iter()
        .map(|(category, (total, count))| SpendingRow {
            category,
            total,
            count,
        })
        .collect();

    // Sort by total ascending (most negative = largest expense first)
    result.sort_by(|a, b| a.total.cmp(&b.total));
    Ok(result)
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
