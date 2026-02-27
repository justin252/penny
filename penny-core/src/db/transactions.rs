use rusqlite::Connection;
use rust_decimal::Decimal;
use std::str::FromStr;

use crate::error::PennyError;
use crate::models::transaction::Transaction;

pub struct InsertTransaction<'a> {
    pub account_id: i64,
    pub date: &'a str,
    pub amount: &'a str,
    pub description: &'a str,
    pub bank_category: Option<&'a str>,
    pub category_id: Option<i64>,
    pub import_hash: &'a str,
}

/// Insert a transaction. Returns Ok(true) if inserted, Ok(false) if duplicate (hash exists).
pub fn insert_transaction(conn: &Connection, txn: &InsertTransaction) -> Result<bool, PennyError> {
    let result = conn.execute(
        "INSERT OR IGNORE INTO transactions (account_id, date, amount, description, bank_category, category_id, import_hash)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        rusqlite::params![
            txn.account_id,
            txn.date,
            txn.amount,
            txn.description,
            txn.bank_category,
            txn.category_id,
            txn.import_hash
        ],
    );

    match result {
        Ok(0) => Ok(false), // IGNORE'd — duplicate hash
        Ok(_) => Ok(true),
        Err(e) => Err(PennyError::Db(e)),
    }
}

/// Fetch all transactions from the database, ordered by date.
pub fn all_transactions(conn: &Connection) -> Result<Vec<Transaction>, PennyError> {
    let mut stmt = conn.prepare(
        "SELECT id, account_id, date, amount, description, bank_category, \
         category_id, notes, import_hash FROM transactions ORDER BY date",
    )?;

    let rows = stmt.query_map([], |row| {
        let amount_str: String = row.get(3)?;
        let date_str: String = row.get(2)?;
        Ok(TransactionRow {
            id: row.get(0)?,
            account_id: row.get(1)?,
            date_str,
            amount_str,
            description: row.get(4)?,
            bank_category: row.get(5)?,
            category_id: row.get(6)?,
            notes: row.get(7)?,
            import_hash: row.get(8)?,
        })
    })?;

    let mut txns = Vec::new();
    for row in rows {
        let r = row?;
        let date = chrono::NaiveDate::parse_from_str(&r.date_str, "%Y-%m-%d")
            .map_err(|e| PennyError::Import(format!("bad date in DB: {e}")))?;
        let amount = Decimal::from_str(&r.amount_str)
            .map_err(|e| PennyError::Import(format!("bad amount in DB: {e}")))?;

        txns.push(Transaction {
            id: r.id,
            account_id: r.account_id,
            date,
            amount,
            description: r.description,
            bank_category: r.bank_category,
            category_id: r.category_id,
            notes: r.notes,
            import_hash: r.import_hash,
        });
    }
    Ok(txns)
}

struct TransactionRow {
    id: i64,
    account_id: i64,
    date_str: String,
    amount_str: String,
    description: String,
    bank_category: Option<String>,
    category_id: Option<i64>,
    notes: Option<String>,
    import_hash: String,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::{accounts, init_db};

    fn setup() -> (Connection, i64) {
        let conn = Connection::open_in_memory().unwrap();
        init_db(&conn).unwrap();
        let acct_id = accounts::ensure_account(&conn, "Test", Some("credit")).unwrap();
        (conn, acct_id)
    }

    #[test]
    fn insert_new_transaction() {
        let (conn, acct_id) = setup();
        let inserted = insert_transaction(
            &conn,
            &InsertTransaction {
                account_id: acct_id,
                date: "2026-01-15",
                amount: "-42.50",
                description: "Coffee",
                bank_category: None,
                category_id: None,
                import_hash: "hash1",
            },
        )
        .unwrap();
        assert!(inserted);

        let count: i64 = conn
            .query_row("SELECT COUNT(*) FROM transactions", [], |row| row.get(0))
            .unwrap();
        assert_eq!(count, 1);
    }

    #[test]
    fn duplicate_hash_skipped() {
        let (conn, acct_id) = setup();
        let txn = InsertTransaction {
            account_id: acct_id,
            date: "2026-01-15",
            amount: "-42.50",
            description: "Coffee",
            bank_category: None,
            category_id: None,
            import_hash: "hash1",
        };
        let first = insert_transaction(&conn, &txn).unwrap();
        let second = insert_transaction(&conn, &txn).unwrap();
        assert!(first);
        assert!(!second);

        let count: i64 = conn
            .query_row("SELECT COUNT(*) FROM transactions", [], |row| row.get(0))
            .unwrap();
        assert_eq!(count, 1);
    }

    #[test]
    fn different_hash_inserts() {
        let (conn, acct_id) = setup();
        insert_transaction(
            &conn,
            &InsertTransaction {
                account_id: acct_id,
                date: "2026-01-15",
                amount: "-42.50",
                description: "Coffee",
                bank_category: None,
                category_id: None,
                import_hash: "hash1",
            },
        )
        .unwrap();
        insert_transaction(
            &conn,
            &InsertTransaction {
                account_id: acct_id,
                date: "2026-01-15",
                amount: "-42.50",
                description: "Coffee",
                bank_category: None,
                category_id: None,
                import_hash: "hash2",
            },
        )
        .unwrap();

        let count: i64 = conn
            .query_row("SELECT COUNT(*) FROM transactions", [], |row| row.get(0))
            .unwrap();
        assert_eq!(count, 2);
    }

    #[test]
    fn insert_with_category() {
        let (conn, acct_id) = setup();
        let cat_id = crate::db::categories::ensure_category(&conn, "Food > Restaurants").unwrap();
        insert_transaction(
            &conn,
            &InsertTransaction {
                account_id: acct_id,
                date: "2026-01-15",
                amount: "-42.50",
                description: "Coffee",
                bank_category: Some("Restaurant-Café"),
                category_id: Some(cat_id),
                import_hash: "hash1",
            },
        )
        .unwrap();

        let (bank_cat, result_cat_id): (Option<String>, Option<i64>) = conn
            .query_row(
                "SELECT bank_category, category_id FROM transactions WHERE import_hash = 'hash1'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!(bank_cat.as_deref(), Some("Restaurant-Café"));
        assert!(result_cat_id.is_some());
    }

    #[test]
    fn all_transactions_empty() {
        let (conn, _) = setup();
        let txns = all_transactions(&conn).unwrap();
        assert!(txns.is_empty());
    }

    #[test]
    fn all_transactions_returns_sorted() {
        let (conn, acct_id) = setup();
        conn.execute(
            "INSERT INTO transactions (account_id, date, amount, description, import_hash) \
             VALUES (?1, '2025-02-01', '-10.00', 'B Store', 'hash2')",
            rusqlite::params![acct_id],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO transactions (account_id, date, amount, description, import_hash) \
             VALUES (?1, '2025-01-01', '-5.00', 'A Store', 'hash1')",
            rusqlite::params![acct_id],
        )
        .unwrap();

        let txns = all_transactions(&conn).unwrap();
        assert_eq!(txns.len(), 2);
        assert_eq!(txns[0].description, "A Store");
        assert_eq!(txns[1].description, "B Store");
    }
}
