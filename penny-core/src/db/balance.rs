use std::collections::BTreeMap;
use std::str::FromStr;

use rusqlite::Connection;
use rust_decimal::Decimal;

use crate::error::PennyError;

#[derive(Debug)]
pub struct BalanceRow {
    pub account_name: String,
    pub account_type: String,
    pub balance: Decimal,
}

/// Query balance per account. Sums amounts in Rust with exact Decimal arithmetic
/// to avoid floating-point drift from SQLite's REAL aggregation.
pub fn query_balances(
    conn: &Connection,
    account_filter: Option<&str>,
) -> Result<Vec<BalanceRow>, PennyError> {
    // Get all accounts
    let mut acct_sql = String::from("SELECT id, name, account_type FROM accounts");
    let mut acct_params: Vec<Box<dyn rusqlite::types::ToSql>> = Vec::new();
    if let Some(name) = account_filter {
        acct_sql.push_str(" WHERE name = ?");
        acct_params.push(Box::new(name.to_string()));
    }
    acct_sql.push_str(" ORDER BY name");

    let acct_refs: Vec<&dyn rusqlite::types::ToSql> =
        acct_params.iter().map(|p| p.as_ref()).collect();
    let mut acct_stmt = conn.prepare(&acct_sql)?;
    let accounts: Vec<(i64, String, String)> = acct_stmt
        .query_map(acct_refs.as_slice(), |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?))
        })?
        .collect::<Result<_, _>>()?;

    if accounts.is_empty() {
        return Ok(vec![]);
    }

    // Fetch all amounts grouped by account_id, sum in Rust
    let account_ids: Vec<i64> = accounts.iter().map(|(id, _, _)| *id).collect();
    let placeholders: Vec<String> = account_ids.iter().map(|_| "?".to_string()).collect();
    let txn_sql = format!(
        "SELECT account_id, amount FROM transactions WHERE account_id IN ({})",
        placeholders.join(",")
    );
    let txn_params: Vec<Box<dyn rusqlite::types::ToSql>> =
        account_ids.iter().map(|id| Box::new(*id) as _).collect();
    let txn_refs: Vec<&dyn rusqlite::types::ToSql> =
        txn_params.iter().map(|p| p.as_ref()).collect();

    let mut stmt = conn.prepare(&txn_sql)?;
    let mut sums: BTreeMap<i64, Decimal> = BTreeMap::new();
    let rows = stmt.query_map(txn_refs.as_slice(), |row| {
        let acct_id: i64 = row.get(0)?;
        let amount_str: String = row.get(1)?;
        Ok((acct_id, amount_str))
    })?;

    for row in rows {
        let (acct_id, amount_str) = row?;
        let amount = Decimal::from_str(&amount_str)
            .map_err(|e| PennyError::Import(format!("can't parse amount '{amount_str}': {e}")))?;
        *sums.entry(acct_id).or_insert(Decimal::ZERO) += amount;
    }

    Ok(accounts
        .into_iter()
        .map(|(id, name, acct_type)| BalanceRow {
            account_name: name,
            account_type: acct_type,
            balance: sums.get(&id).copied().unwrap_or(Decimal::ZERO),
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::transactions::{insert_transaction, InsertTransaction};
    use crate::db::{self, accounts};

    #[test]
    fn single_account_balance() {
        let conn = Connection::open_in_memory().unwrap();
        db::init_db(&conn).unwrap();
        let acct_id = accounts::ensure_account(&conn, "Amex Gold", Some("credit")).unwrap();

        insert_transaction(
            &conn,
            &InsertTransaction {
                account_id: acct_id,
                date: "2026-01-15",
                amount: "-42.50",
                description: "Coffee",
                bank_category: None,
                category_id: None,
                import_hash: "h1",
            },
        )
        .unwrap();
        insert_transaction(
            &conn,
            &InsertTransaction {
                account_id: acct_id,
                date: "2026-01-16",
                amount: "100.00",
                description: "Payment",
                bank_category: None,
                category_id: None,
                import_hash: "h2",
            },
        )
        .unwrap();

        let rows = query_balances(&conn, None).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].account_name, "Amex Gold");
        assert_eq!(rows[0].account_type, "credit");
        assert_eq!(rows[0].balance, Decimal::new(5750, 2)); // -42.50 + 100.00
    }

    #[test]
    fn multiple_accounts() {
        let conn = Connection::open_in_memory().unwrap();
        db::init_db(&conn).unwrap();
        let acct1 = accounts::ensure_account(&conn, "Amex Gold", Some("credit")).unwrap();
        let acct2 = accounts::ensure_account(&conn, "Checking", Some("checking")).unwrap();

        insert_transaction(
            &conn,
            &InsertTransaction {
                account_id: acct1,
                date: "2026-01-15",
                amount: "-50.00",
                description: "Dinner",
                bank_category: None,
                category_id: None,
                import_hash: "h1",
            },
        )
        .unwrap();
        insert_transaction(
            &conn,
            &InsertTransaction {
                account_id: acct2,
                date: "2026-01-15",
                amount: "3000.00",
                description: "Salary",
                bank_category: None,
                category_id: None,
                import_hash: "h2",
            },
        )
        .unwrap();

        let rows = query_balances(&conn, None).unwrap();
        assert_eq!(rows.len(), 2);
    }

    #[test]
    fn filter_by_account() {
        let conn = Connection::open_in_memory().unwrap();
        db::init_db(&conn).unwrap();
        accounts::ensure_account(&conn, "Amex Gold", Some("credit")).unwrap();
        accounts::ensure_account(&conn, "Checking", Some("checking")).unwrap();

        let rows = query_balances(&conn, Some("Checking")).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].account_name, "Checking");
    }

    #[test]
    fn empty_account_shows_zero() {
        let conn = Connection::open_in_memory().unwrap();
        db::init_db(&conn).unwrap();
        accounts::ensure_account(&conn, "Empty", Some("savings")).unwrap();

        let rows = query_balances(&conn, None).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].balance, Decimal::ZERO);
    }

    #[test]
    fn no_accounts() {
        let conn = Connection::open_in_memory().unwrap();
        db::init_db(&conn).unwrap();
        let rows = query_balances(&conn, None).unwrap();
        assert!(rows.is_empty());
    }

    #[test]
    fn balance_exact_decimal_precision() {
        // Regression: SUM via REAL loses precision. Verify exact cent accuracy.
        let conn = Connection::open_in_memory().unwrap();
        db::init_db(&conn).unwrap();
        let acct_id = accounts::ensure_account(&conn, "Test", Some("credit")).unwrap();

        // 0.1 + 0.2 = 0.3 exactly, not 0.30000000000000004
        for (i, amount) in ["0.10", "0.20"].iter().enumerate() {
            insert_transaction(
                &conn,
                &InsertTransaction {
                    account_id: acct_id,
                    date: "2026-01-15",
                    amount,
                    description: "Test",
                    bank_category: None,
                    category_id: None,
                    import_hash: &format!("h{i}"),
                },
            )
            .unwrap();
        }

        let rows = query_balances(&conn, None).unwrap();
        assert_eq!(rows[0].balance, Decimal::new(30, 2));
    }
}
