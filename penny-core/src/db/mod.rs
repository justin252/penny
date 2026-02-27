pub mod accounts;
pub mod balance;
pub mod categories;
pub mod spending;
pub mod transactions;

use std::path::Path;

pub use rusqlite::Connection;

use crate::error::PennyError;

const SCHEMA: &str = include_str!("schema.sql");

/// Run schema init on an existing connection. Used for in-memory DBs in tests.
pub fn init_db(conn: &Connection) -> Result<(), PennyError> {
    conn.execute_batch("PRAGMA foreign_keys = ON;")?;
    conn.execute_batch(SCHEMA)?;
    Ok(())
}

/// Open a SQLite DB at `path` and ensure schema exists. Caller must create parent dirs.
pub fn open(path: &Path) -> Result<Connection, PennyError> {
    let conn = Connection::open(path)?;
    init_db(&conn)?;
    Ok(conn)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn init_creates_tables() {
        let conn = Connection::open_in_memory().unwrap();
        init_db(&conn).unwrap();

        let tables: Vec<String> = conn
            .prepare("SELECT name FROM sqlite_master WHERE type='table' ORDER BY name")
            .unwrap()
            .query_map([], |row| row.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();

        assert_eq!(
            tables,
            vec![
                "accounts",
                "balance_snapshots",
                "categories",
                "people",
                "splits",
                "tags",
                "transactions"
            ]
        );
    }

    #[test]
    fn init_creates_indexes() {
        let conn = Connection::open_in_memory().unwrap();
        init_db(&conn).unwrap();

        let indexes: Vec<String> = conn
            .prepare(
                "SELECT name FROM sqlite_master WHERE type='index' AND name LIKE 'idx_%' ORDER BY name",
            )
            .unwrap()
            .query_map([], |row| row.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();

        assert_eq!(
            indexes,
            vec![
                "idx_splits_person",
                "idx_splits_settled",
                "idx_transactions_account",
                "idx_transactions_category",
                "idx_transactions_date",
            ]
        );
    }

    #[test]
    fn init_is_idempotent() {
        let conn = Connection::open_in_memory().unwrap();
        init_db(&conn).unwrap();
        init_db(&conn).unwrap();
    }

    #[test]
    fn foreign_keys_enforced() {
        let conn = Connection::open_in_memory().unwrap();
        init_db(&conn).unwrap();

        // Insert a transaction referencing a nonexistent account_id — should fail
        let result = conn.execute(
            "INSERT INTO transactions (account_id, date, amount, description, import_hash) VALUES (999, '2026-01-01', '-10.00', 'Test', 'h1')",
            [],
        );
        assert!(
            result.is_err(),
            "FK constraint should reject invalid account_id"
        );
    }
}
