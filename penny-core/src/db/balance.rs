use std::collections::BTreeMap;
use std::str::FromStr;

use rusqlite::{Connection, OptionalExtension};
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

/// Upsert a balance snapshot for an account on a given date.
/// If a snapshot already exists for that (account_id, date), it's replaced.
pub fn upsert_snapshot(
    conn: &Connection,
    account_id: i64,
    date: &str,
    balance: Decimal,
) -> Result<(), PennyError> {
    conn.execute(
        "INSERT INTO balance_snapshots (account_id, date, balance)
         VALUES (?1, ?2, ?3)
         ON CONFLICT(account_id, date) DO UPDATE SET balance = excluded.balance",
        rusqlite::params![account_id, date, balance.to_string()],
    )?;
    Ok(())
}

/// Compute balance for an account by summing all transaction amounts.
pub fn compute_account_balance(conn: &Connection, account_id: i64) -> Result<Decimal, PennyError> {
    let mut stmt = conn.prepare("SELECT amount FROM transactions WHERE account_id = ?1")?;
    let rows = stmt.query_map([account_id], |row| {
        let amount_str: String = row.get(0)?;
        Ok(amount_str)
    })?;

    let mut total = Decimal::ZERO;
    for row in rows {
        let amount_str = row?;
        let amount = Decimal::from_str(&amount_str)
            .map_err(|e| PennyError::Import(format!("can't parse amount '{amount_str}': {e}")))?;
        total += amount;
    }
    Ok(total)
}

#[derive(Debug)]
pub struct NetWorthRow {
    pub account_name: String,
    pub account_type: String,
    pub balance: Decimal,
    pub source: BalanceSource,
}

#[derive(Debug, PartialEq)]
pub enum BalanceSource {
    Snapshot,
    Computed,
}

/// Query net worth: for each account, use latest balance snapshot if available,
/// otherwise compute from transaction sums.
pub fn query_net_worth(conn: &Connection) -> Result<Vec<NetWorthRow>, PennyError> {
    let mut stmt = conn.prepare("SELECT id, name, account_type FROM accounts ORDER BY name")?;
    let accounts: Vec<(i64, String, String)> = stmt
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
        .collect::<Result<_, _>>()?;

    let mut results = Vec::new();
    for (id, name, acct_type) in accounts {
        // Try latest snapshot first
        let snapshot: Option<String> = conn
            .query_row(
                "SELECT balance FROM balance_snapshots WHERE account_id = ?1 ORDER BY date DESC LIMIT 1",
                [id],
                |row| row.get(0),
            )
            .optional()?;

        let (balance, source) = if let Some(bal_str) = snapshot {
            let bal = Decimal::from_str(&bal_str)
                .map_err(|e| PennyError::Import(format!("can't parse balance '{bal_str}': {e}")))?;
            (bal, BalanceSource::Snapshot)
        } else {
            (compute_account_balance(conn, id)?, BalanceSource::Computed)
        };

        results.push(NetWorthRow {
            account_name: name,
            account_type: acct_type,
            balance,
            source,
        });
    }
    Ok(results)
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

    // --- Snapshot tests ---

    #[test]
    fn upsert_snapshot_creates_new() {
        let conn = Connection::open_in_memory().unwrap();
        db::init_db(&conn).unwrap();
        let acct_id = accounts::ensure_account(&conn, "SoFi", Some("savings")).unwrap();

        upsert_snapshot(&conn, acct_id, "2026-01-20", Decimal::new(2781235, 2)).unwrap();

        let bal: String = conn
            .query_row(
                "SELECT balance FROM balance_snapshots WHERE account_id = ?1",
                [acct_id],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(bal, "27812.35");
    }

    #[test]
    fn upsert_snapshot_updates_existing() {
        let conn = Connection::open_in_memory().unwrap();
        db::init_db(&conn).unwrap();
        let acct_id = accounts::ensure_account(&conn, "SoFi", Some("savings")).unwrap();

        upsert_snapshot(&conn, acct_id, "2026-01-20", Decimal::new(100000, 2)).unwrap();
        upsert_snapshot(&conn, acct_id, "2026-01-20", Decimal::new(200000, 2)).unwrap();

        let count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM balance_snapshots WHERE account_id = ?1",
                [acct_id],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(count, 1);

        let bal: String = conn
            .query_row(
                "SELECT balance FROM balance_snapshots WHERE account_id = ?1",
                [acct_id],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(bal, "2000.00");
    }

    #[test]
    fn compute_account_balance_sums_txns() {
        let conn = Connection::open_in_memory().unwrap();
        db::init_db(&conn).unwrap();
        let acct_id = accounts::ensure_account(&conn, "Test", Some("credit")).unwrap();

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

        let balance = compute_account_balance(&conn, acct_id).unwrap();
        assert_eq!(balance, Decimal::new(5750, 2));
    }

    #[test]
    fn compute_account_balance_empty() {
        let conn = Connection::open_in_memory().unwrap();
        db::init_db(&conn).unwrap();
        let acct_id = accounts::ensure_account(&conn, "Empty", Some("savings")).unwrap();
        let balance = compute_account_balance(&conn, acct_id).unwrap();
        assert_eq!(balance, Decimal::ZERO);
    }

    // --- Net worth tests ---

    #[test]
    fn net_worth_uses_snapshot_when_available() {
        let conn = Connection::open_in_memory().unwrap();
        db::init_db(&conn).unwrap();
        let acct_id = accounts::ensure_account(&conn, "SoFi", Some("savings")).unwrap();

        // Add a transaction
        insert_transaction(
            &conn,
            &InsertTransaction {
                account_id: acct_id,
                date: "2026-01-15",
                amount: "500.00",
                description: "Deposit",
                bank_category: None,
                category_id: None,
                import_hash: "h1",
            },
        )
        .unwrap();

        // Add a snapshot (different from computed)
        upsert_snapshot(&conn, acct_id, "2026-01-20", Decimal::new(2781235, 2)).unwrap();

        let rows = query_net_worth(&conn).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].balance, Decimal::new(2781235, 2)); // snapshot, not 500
        assert_eq!(rows[0].source, BalanceSource::Snapshot);
    }

    #[test]
    fn net_worth_falls_back_to_computed() {
        let conn = Connection::open_in_memory().unwrap();
        db::init_db(&conn).unwrap();
        let acct_id = accounts::ensure_account(&conn, "Amex", Some("credit")).unwrap();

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

        let rows = query_net_worth(&conn).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].balance, Decimal::new(-4250, 2));
        assert_eq!(rows[0].source, BalanceSource::Computed);
    }

    #[test]
    fn net_worth_mixed_sources() {
        let conn = Connection::open_in_memory().unwrap();
        db::init_db(&conn).unwrap();
        let savings = accounts::ensure_account(&conn, "SoFi", Some("savings")).unwrap();
        let credit = accounts::ensure_account(&conn, "Amex", Some("credit")).unwrap();

        // SoFi has a snapshot
        upsert_snapshot(&conn, savings, "2026-01-20", Decimal::new(1000000, 2)).unwrap();

        // Amex has only transactions
        insert_transaction(
            &conn,
            &InsertTransaction {
                account_id: credit,
                date: "2026-01-15",
                amount: "-50.00",
                description: "Dinner",
                bank_category: None,
                category_id: None,
                import_hash: "h1",
            },
        )
        .unwrap();

        let rows = query_net_worth(&conn).unwrap();
        assert_eq!(rows.len(), 2);

        let amex = rows.iter().find(|r| r.account_name == "Amex").unwrap();
        assert_eq!(amex.balance, Decimal::new(-5000, 2));
        assert_eq!(amex.source, BalanceSource::Computed);

        let sofi = rows.iter().find(|r| r.account_name == "SoFi").unwrap();
        assert_eq!(sofi.balance, Decimal::new(1000000, 2));
        assert_eq!(sofi.source, BalanceSource::Snapshot);
    }
}
