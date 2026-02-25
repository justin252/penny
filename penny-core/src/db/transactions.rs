use rusqlite::Connection;

use crate::error::PennyError;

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
}
