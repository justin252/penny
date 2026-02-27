use std::collections::{HashMap, HashSet};
use std::str::FromStr;

use rusqlite::Connection;
use rust_decimal::Decimal;

use crate::error::PennyError;

#[derive(Debug)]
pub struct DuplicateGroup {
    pub date: String,
    pub amount: Decimal,
    pub entries: Vec<DuplicateEntry>,
}

#[derive(Debug)]
pub struct DuplicateEntry {
    pub transaction_id: i64,
    pub account_name: String,
    pub description: String,
}

struct TxnRow {
    id: i64,
    account_id: i64,
    description: String,
    account_name: String,
}

/// Find potential cross-account duplicates: same date, same absolute amount,
/// across different accounts. Within-account matches are excluded (handled by dedup hash).
pub fn find_potential_duplicates(conn: &Connection) -> Result<Vec<DuplicateGroup>, PennyError> {
    let mut stmt = conn.prepare(
        "SELECT t.id, t.date, t.amount, t.description, t.account_id, a.name
         FROM transactions t
         JOIN accounts a ON t.account_id = a.id
         ORDER BY t.date, t.amount",
    )?;

    let rows: Vec<(i64, String, String, String, i64, String)> = stmt
        .query_map([], |row| {
            Ok((
                row.get(0)?,
                row.get(1)?,
                row.get(2)?,
                row.get(3)?,
                row.get(4)?,
                row.get(5)?,
            ))
        })?
        .collect::<Result<_, _>>()?;

    // Group by (date, abs_amount)
    let mut groups: HashMap<(String, String), Vec<TxnRow>> = HashMap::new();

    for (id, date, amount_str, desc, account_id, account_name) in rows {
        let amount = Decimal::from_str(&amount_str)
            .map_err(|e| PennyError::Import(format!("can't parse amount '{amount_str}': {e}")))?;
        let abs_key = amount.abs().to_string();
        groups.entry((date, abs_key)).or_default().push(TxnRow {
            id,
            account_id,
            description: desc,
            account_name,
        });
    }

    // Filter to groups that span multiple accounts
    let mut result: Vec<DuplicateGroup> = Vec::new();
    for ((date, abs_amount_str), entries) in groups {
        let unique_accounts: HashSet<i64> = entries.iter().map(|r| r.account_id).collect();
        if unique_accounts.len() < 2 {
            continue;
        }

        let amount = Decimal::from_str(&abs_amount_str)
            .map_err(|e| PennyError::Import(format!("can't parse amount: {e}")))?;

        result.push(DuplicateGroup {
            date,
            amount,
            entries: entries
                .into_iter()
                .map(|r| DuplicateEntry {
                    transaction_id: r.id,
                    account_name: r.account_name,
                    description: r.description,
                })
                .collect(),
        });
    }

    result.sort_by(|a, b| a.date.cmp(&b.date));
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::transactions::{insert_transaction, InsertTransaction};
    use crate::db::{self, accounts};

    #[test]
    fn no_duplicates_single_account() {
        let conn = Connection::open_in_memory().unwrap();
        db::init_db(&conn).unwrap();
        let acct = accounts::ensure_account(&conn, "Amex", Some("credit")).unwrap();

        insert_transaction(
            &conn,
            &InsertTransaction {
                account_id: acct,
                date: "2026-01-15",
                amount: "-42.50",
                description: "COFFEE",
                bank_category: None,
                category_id: None,
                import_hash: "h1",
            },
        )
        .unwrap();
        insert_transaction(
            &conn,
            &InsertTransaction {
                account_id: acct,
                date: "2026-01-15",
                amount: "-42.50",
                description: "COFFEE AGAIN",
                bank_category: None,
                category_id: None,
                import_hash: "h2",
            },
        )
        .unwrap();

        let dupes = find_potential_duplicates(&conn).unwrap();
        assert!(
            dupes.is_empty(),
            "same-account matches should not be flagged"
        );
    }

    #[test]
    fn cross_account_duplicate_detected() {
        let conn = Connection::open_in_memory().unwrap();
        db::init_db(&conn).unwrap();
        let bofa = accounts::ensure_account(&conn, "BofA", Some("checking")).unwrap();
        let cap = accounts::ensure_account(&conn, "Venture X", Some("credit")).unwrap();

        // Same date, same absolute amount, different accounts
        insert_transaction(
            &conn,
            &InsertTransaction {
                account_id: bofa,
                date: "2026-02-09",
                amount: "-8.68",
                description: "COSTCO WHSE",
                bank_category: None,
                category_id: None,
                import_hash: "h1",
            },
        )
        .unwrap();
        insert_transaction(
            &conn,
            &InsertTransaction {
                account_id: cap,
                date: "2026-02-09",
                amount: "-8.68",
                description: "COSTCO WHSE #0243",
                bank_category: None,
                category_id: None,
                import_hash: "h2",
            },
        )
        .unwrap();

        let dupes = find_potential_duplicates(&conn).unwrap();
        assert_eq!(dupes.len(), 1);
        assert_eq!(dupes[0].entries.len(), 2);
        assert_eq!(dupes[0].amount, Decimal::new(868, 2));
    }

    #[test]
    fn different_amounts_not_flagged() {
        let conn = Connection::open_in_memory().unwrap();
        db::init_db(&conn).unwrap();
        let acct1 = accounts::ensure_account(&conn, "Acct1", Some("checking")).unwrap();
        let acct2 = accounts::ensure_account(&conn, "Acct2", Some("credit")).unwrap();

        insert_transaction(
            &conn,
            &InsertTransaction {
                account_id: acct1,
                date: "2026-01-15",
                amount: "-10.00",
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
                account_id: acct2,
                date: "2026-01-15",
                amount: "-15.00",
                description: "Coffee",
                bank_category: None,
                category_id: None,
                import_hash: "h2",
            },
        )
        .unwrap();

        let dupes = find_potential_duplicates(&conn).unwrap();
        assert!(dupes.is_empty());
    }

    #[test]
    fn different_dates_not_flagged() {
        let conn = Connection::open_in_memory().unwrap();
        db::init_db(&conn).unwrap();
        let acct1 = accounts::ensure_account(&conn, "Acct1", Some("checking")).unwrap();
        let acct2 = accounts::ensure_account(&conn, "Acct2", Some("credit")).unwrap();

        insert_transaction(
            &conn,
            &InsertTransaction {
                account_id: acct1,
                date: "2026-01-15",
                amount: "-10.00",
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
                account_id: acct2,
                date: "2026-01-16",
                amount: "-10.00",
                description: "Coffee",
                bank_category: None,
                category_id: None,
                import_hash: "h2",
            },
        )
        .unwrap();

        let dupes = find_potential_duplicates(&conn).unwrap();
        assert!(dupes.is_empty());
    }

    #[test]
    fn positive_negative_same_abs_flagged() {
        // e.g. checking debit -50 and credit card +50 refund on same date
        let conn = Connection::open_in_memory().unwrap();
        db::init_db(&conn).unwrap();
        let acct1 = accounts::ensure_account(&conn, "Checking", Some("checking")).unwrap();
        let acct2 = accounts::ensure_account(&conn, "Credit", Some("credit")).unwrap();

        insert_transaction(
            &conn,
            &InsertTransaction {
                account_id: acct1,
                date: "2026-01-15",
                amount: "-50.00",
                description: "STORE",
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
                amount: "50.00",
                description: "STORE REFUND",
                bank_category: None,
                category_id: None,
                import_hash: "h2",
            },
        )
        .unwrap();

        let dupes = find_potential_duplicates(&conn).unwrap();
        assert_eq!(dupes.len(), 1);
    }
}
