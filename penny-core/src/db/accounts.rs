use rusqlite::{Connection, OptionalExtension};

use crate::error::PennyError;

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
            conn.execute(
                "INSERT INTO accounts (name, account_type) VALUES (?1, ?2)",
                rusqlite::params![name, acct_type],
            )?;
            Ok(conn.last_insert_rowid())
        }
    }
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
    fn new_account_without_type_errors() {
        let conn = setup();
        let err = ensure_account(&conn, "New Account", None).unwrap_err();
        match err {
            PennyError::Import(msg) => assert!(msg.contains("--account-type")),
            other => panic!("expected Import error, got: {other:?}"),
        }
    }
}
