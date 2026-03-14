use rusqlite::{Connection, OptionalExtension};

use crate::error::PennyError;

const VALID_ACCOUNT_TYPES: &[&str] = &["credit", "checking", "savings"];

/// Get or create an account by name. Returns the account id.
/// If the account doesn't exist, `account_type` is required.
pub fn ensure_account(
    conn: &Connection,
    name: &str,
    account_type: Option<&str>,
) -> Result<i64, PennyError> {
    let existing: Option<i64> = conn
        .query_row("SELECT id FROM accounts WHERE name = ?1", [name], |row| {
            row.get(0)
        })
        .optional()?;

    match existing {
        Some(id) => Ok(id),
        None => {
            let acct_type = account_type.ok_or_else(|| {
                PennyError::Import(format!(
                    "account '{name}' doesn't exist — add --account-type credit|checking|savings to create it"
                ))
            })?;
            if !VALID_ACCOUNT_TYPES.contains(&acct_type) {
                return Err(PennyError::Import(format!(
                    "unknown account type '{acct_type}' — valid types: {}",
                    VALID_ACCOUNT_TYPES.join(", ")
                )));
            }
            conn.execute(
                "INSERT INTO accounts (name, account_type) VALUES (?1, ?2)",
                rusqlite::params![name, acct_type],
            )?;
            Ok(conn.last_insert_rowid())
        }
    }
}

/// List all existing accounts as (name, type) pairs.
pub fn list_accounts(conn: &Connection) -> Result<Vec<(String, String)>, PennyError> {
    let mut stmt = conn.prepare("SELECT name, account_type FROM accounts ORDER BY name")?;
    let rows = stmt
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::init_db;

    fn setup() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        init_db(&conn).unwrap();
        conn
    }

    #[test]
    fn create_new_account() {
        let conn = setup();
        let id = ensure_account(&conn, "Amex Gold", Some("credit")).unwrap();
        assert!(id > 0);

        let (name, acct_type): (String, String) = conn
            .query_row(
                "SELECT name, account_type FROM accounts WHERE id = ?1",
                [id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!(name, "Amex Gold");
        assert_eq!(acct_type, "credit");
    }

    #[test]
    fn reuse_existing_account() {
        let conn = setup();
        let id1 = ensure_account(&conn, "Amex Gold", Some("credit")).unwrap();
        let id2 = ensure_account(&conn, "Amex Gold", None).unwrap();
        assert_eq!(id1, id2);
    }

    #[test]
    fn invalid_account_type_errors() {
        let conn = setup();
        let err = ensure_account(&conn, "Test", Some("debit")).unwrap_err();
        match err {
            PennyError::Import(msg) => {
                assert!(msg.contains("debit"));
                assert!(msg.contains("credit, checking, savings"));
            }
            other => panic!("expected Import error, got: {other:?}"),
        }
    }

    #[test]
    fn list_accounts_returns_all() {
        let conn = setup();
        ensure_account(&conn, "Amex Gold", Some("credit")).unwrap();
        ensure_account(&conn, "Chase Checking", Some("checking")).unwrap();
        let accounts = list_accounts(&conn).unwrap();
        assert_eq!(accounts.len(), 2);
        assert_eq!(accounts[0].0, "Amex Gold");
        assert_eq!(accounts[1].0, "Chase Checking");
    }

    #[test]
    fn new_account_without_type_errors() {
        let conn = setup();
        let err = ensure_account(&conn, "New Account", None).unwrap_err();
        match err {
            PennyError::Import(msg) => assert!(msg.contains("--account-type")),
            other => panic!("expected Import error, got: {other:?}"),
        }
    }
}
