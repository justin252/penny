use rusqlite::Connection;
use rust_decimal::Decimal;
use serde::Serialize;

use crate::error::PennyError;

#[derive(Debug, Serialize)]
pub struct BalanceRow {
    pub account_name: String,
    pub account_type: String,
    pub balance: Decimal,
}

/// Query balance per account (SUM of all transaction amounts).
pub fn query_balances(
    conn: &Connection,
    account_filter: Option<&str>,
) -> Result<Vec<BalanceRow>, PennyError> {
    let mut sql = String::from(
        "SELECT a.name, a.account_type, COALESCE(SUM(CAST(t.amount AS REAL)), 0) as balance
         FROM accounts a
         LEFT JOIN transactions t ON a.id = t.account_id",
    );
    let mut params: Vec<Box<dyn rusqlite::types::ToSql>> = Vec::new();

    if let Some(name) = account_filter {
        sql.push_str(" WHERE a.name = ?");
        params.push(Box::new(name.to_string()));
    }

    sql.push_str(" GROUP BY a.id ORDER BY a.name");

    let param_refs: Vec<&dyn rusqlite::types::ToSql> = params.iter().map(|p| p.as_ref()).collect();
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt
        .query_map(param_refs.as_slice(), |row| {
            let name: String = row.get(0)?;
            let acct_type: String = row.get(1)?;
            let balance: f64 = row.get(2)?;
            Ok((name, acct_type, balance))
        })?
        .collect::<Result<Vec<_>, _>>()?;

    rows.into_iter()
        .map(|(name, acct_type, balance_f64)| {
            let balance = Decimal::try_from(balance_f64)
                .map_err(|e| PennyError::Import(format!("can't convert balance: {e}")))?;
            Ok(BalanceRow {
                account_name: name,
                account_type: acct_type,
                balance,
            })
        })
        .collect()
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
}
