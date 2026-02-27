use chrono::NaiveDate;
use rusqlite::{params, Connection};
use rust_decimal::Decimal;

use crate::error::PennyError;

#[derive(Debug)]
pub struct PersonBalance {
    pub person_id: i64,
    pub name: String,
    pub venmo_handle: Option<String>,
    pub owed_to_you: Decimal,
    pub unsettled_count: i64,
}

#[derive(Debug)]
pub struct SplitDetail {
    pub split_id: i64,
    pub person_name: String,
    pub transaction_date: NaiveDate,
    pub transaction_description: String,
    pub transaction_total: Decimal,
    pub split_amount: Decimal,
    pub settled: bool,
}

/// Create person if not exists, update venmo_handle if provided. Returns person id.
pub fn ensure_person(
    conn: &Connection,
    name: &str,
    venmo_handle: Option<&str>,
) -> Result<i64, PennyError> {
    let existing: Option<(i64, Option<String>)> = conn
        .query_row(
            "SELECT id, venmo_handle FROM people WHERE name = ?1",
            params![name],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;

    match existing {
        Some((id, _)) => {
            if let Some(handle) = venmo_handle {
                conn.execute(
                    "UPDATE people SET venmo_handle = ?1 WHERE id = ?2",
                    params![handle, id],
                )?;
            }
            Ok(id)
        }
        None => {
            conn.execute(
                "INSERT INTO people (name, venmo_handle) VALUES (?1, ?2)",
                params![name, venmo_handle],
            )?;
            Ok(conn.last_insert_rowid())
        }
    }
}

/// Split a transaction evenly among the given people (plus you).
/// Each person's share = amount / (len + 1), rounded to 2 decimal places.
pub fn split_evenly(
    conn: &Connection,
    transaction_id: i64,
    person_ids: &[i64],
) -> Result<(), PennyError> {
    let amount: String = conn.query_row(
        "SELECT amount FROM transactions WHERE id = ?1",
        params![transaction_id],
        |row| row.get(0),
    )?;
    let total: Decimal = amount
        .parse()
        .map_err(|e| PennyError::Split(format!("invalid transaction amount: {e}")))?;

    let divisor = Decimal::from(person_ids.len() as i64 + 1);
    let share = (total / divisor).round_dp(2);

    for &pid in person_ids {
        conn.execute(
            "INSERT INTO splits (transaction_id, person_id, amount) VALUES (?1, ?2, ?3)",
            params![transaction_id, pid, share.to_string()],
        )?;
    }

    add_shared_tag(conn, transaction_id)?;
    Ok(())
}

/// Split a transaction with explicit amounts per person.
/// Validates that the sum of splits does not exceed the transaction amount.
pub fn split_transaction(
    conn: &Connection,
    transaction_id: i64,
    splits: &[(i64, Decimal)],
) -> Result<(), PennyError> {
    let amount: String = conn.query_row(
        "SELECT amount FROM transactions WHERE id = ?1",
        params![transaction_id],
        |row| row.get(0),
    )?;
    let total: Decimal = amount
        .parse()
        .map_err(|e| PennyError::Split(format!("invalid transaction amount: {e}")))?;

    let split_sum: Decimal = splits.iter().map(|(_, a)| a).sum();
    if split_sum > total {
        return Err(PennyError::Split(format!(
            "split total {split_sum} exceeds transaction amount {total}"
        )));
    }

    for &(pid, amt) in splits {
        conn.execute(
            "INSERT INTO splits (transaction_id, person_id, amount) VALUES (?1, ?2, ?3)",
            params![transaction_id, pid, amt.to_string()],
        )?;
    }

    add_shared_tag(conn, transaction_id)?;
    Ok(())
}

/// Settle all unsettled splits for a person. Returns total settled amount.
pub fn settle_person(conn: &Connection, person_id: i64) -> Result<Decimal, PennyError> {
    let mut stmt =
        conn.prepare("SELECT amount FROM splits WHERE person_id = ?1 AND settled = 0")?;
    let amounts: Vec<String> = stmt
        .query_map(params![person_id], |row| row.get(0))?
        .collect::<Result<_, _>>()?;

    let mut total = Decimal::ZERO;
    for a in &amounts {
        let d: Decimal = a
            .parse()
            .map_err(|e| PennyError::Split(format!("invalid split amount: {e}")))?;
        total += d;
    }

    conn.execute(
        "UPDATE splits SET settled = 1, settled_at = datetime('now') WHERE person_id = ?1 AND settled = 0",
        params![person_id],
    )?;

    Ok(total)
}

/// Settle a single split by id.
pub fn settle_split(conn: &Connection, split_id: i64) -> Result<(), PennyError> {
    let updated = conn.execute(
        "UPDATE splits SET settled = 1, settled_at = datetime('now') WHERE id = ?1 AND settled = 0",
        params![split_id],
    )?;
    if updated == 0 {
        return Err(PennyError::Split(format!(
            "split {split_id} not found or already settled"
        )));
    }
    Ok(())
}

/// Per-person balances: sum of unsettled splits owed to you.
pub fn query_person_balances(conn: &Connection) -> Result<Vec<PersonBalance>, PennyError> {
    let mut stmt = conn.prepare(
        "SELECT p.id, p.name, p.venmo_handle,
                COALESCE(SUM(CASE WHEN s.settled = 0 THEN CAST(s.amount AS REAL) ELSE 0 END), 0),
                COUNT(CASE WHEN s.settled = 0 THEN 1 END)
         FROM people p
         LEFT JOIN splits s ON s.person_id = p.id
         GROUP BY p.id
         ORDER BY p.name",
    )?;

    let rows = stmt.query_map([], |row| {
        let amount_f64: f64 = row.get(3)?;
        Ok((
            row.get::<_, i64>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, Option<String>>(2)?,
            amount_f64,
            row.get::<_, i64>(4)?,
        ))
    })?;

    let mut balances = Vec::new();
    for r in rows {
        let (id, name, venmo, amt_f64, count) = r?;
        // Convert through string to avoid f64 precision issues
        let owed = Decimal::from_str_exact(&format!("{amt_f64:.2}")).unwrap_or(Decimal::ZERO);
        balances.push(PersonBalance {
            person_id: id,
            name,
            venmo_handle: venmo,
            owed_to_you: owed,
            unsettled_count: count,
        });
    }
    Ok(balances)
}

/// Query unsettled splits with transaction details. Optionally filter by person.
pub fn query_unsettled_splits(
    conn: &Connection,
    person_id_filter: Option<i64>,
) -> Result<Vec<SplitDetail>, PennyError> {
    let sql = "SELECT s.id, p.name, t.date, t.description, t.amount, s.amount, s.settled
               FROM splits s
               JOIN people p ON p.id = s.person_id
               JOIN transactions t ON t.id = s.transaction_id
               WHERE s.settled = 0
               AND (?1 IS NULL OR s.person_id = ?1)
               ORDER BY t.date, p.name";

    let mut stmt = conn.prepare(sql)?;
    let rows = stmt.query_map(params![person_id_filter], |row| {
        Ok((
            row.get::<_, i64>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
            row.get::<_, String>(3)?,
            row.get::<_, String>(4)?,
            row.get::<_, String>(5)?,
            row.get::<_, bool>(6)?,
        ))
    })?;

    let mut details = Vec::new();
    for r in rows {
        let (split_id, person_name, date_str, desc, total_str, amount_str, settled) = r?;
        let transaction_date = NaiveDate::parse_from_str(&date_str, "%Y-%m-%d")
            .map_err(|e| PennyError::Split(format!("invalid date in transaction: {e}")))?;
        let transaction_total: Decimal = total_str
            .parse()
            .map_err(|e| PennyError::Split(format!("invalid transaction amount: {e}")))?;
        let split_amount: Decimal = amount_str
            .parse()
            .map_err(|e| PennyError::Split(format!("invalid split amount: {e}")))?;

        details.push(SplitDetail {
            split_id,
            person_name,
            transaction_date,
            transaction_description: desc,
            transaction_total,
            split_amount,
            settled,
        });
    }
    Ok(details)
}

/// Look up a person by name. Returns (id, venmo_handle) if found.
pub fn find_person_by_name(
    conn: &Connection,
    name: &str,
) -> Result<Option<(i64, Option<String>)>, PennyError> {
    conn.query_row(
        "SELECT id, venmo_handle FROM people WHERE name = ?1",
        params![name],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )
    .optional()
    .map_err(PennyError::from)
}

/// Query splits for a specific transaction.
pub fn query_splits_for_transaction(
    conn: &Connection,
    transaction_id: i64,
) -> Result<Vec<SplitDetail>, PennyError> {
    let sql = "SELECT s.id, p.name, t.date, t.description, t.amount, s.amount, s.settled
               FROM splits s
               JOIN people p ON p.id = s.person_id
               JOIN transactions t ON t.id = s.transaction_id
               WHERE s.transaction_id = ?1
               ORDER BY p.name";

    let mut stmt = conn.prepare(sql)?;
    let rows = stmt.query_map(params![transaction_id], |row| {
        Ok((
            row.get::<_, i64>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
            row.get::<_, String>(3)?,
            row.get::<_, String>(4)?,
            row.get::<_, String>(5)?,
            row.get::<_, bool>(6)?,
        ))
    })?;

    let mut details = Vec::new();
    for r in rows {
        let (split_id, person_name, date_str, desc, total_str, amount_str, settled) = r?;
        let transaction_date = NaiveDate::parse_from_str(&date_str, "%Y-%m-%d")
            .map_err(|e| PennyError::Split(format!("invalid date in transaction: {e}")))?;
        let transaction_total: Decimal = total_str
            .parse()
            .map_err(|e| PennyError::Split(format!("invalid transaction amount: {e}")))?;
        let split_amount: Decimal = amount_str
            .parse()
            .map_err(|e| PennyError::Split(format!("invalid split amount: {e}")))?;

        details.push(SplitDetail {
            split_id,
            person_name,
            transaction_date,
            transaction_description: desc,
            transaction_total,
            split_amount,
            settled,
        });
    }
    Ok(details)
}

fn add_shared_tag(conn: &Connection, transaction_id: i64) -> Result<(), PennyError> {
    conn.execute(
        "INSERT OR IGNORE INTO tags (transaction_id, tag) VALUES (?1, 'shared')",
        params![transaction_id],
    )?;
    Ok(())
}

use rusqlite::OptionalExtension;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::init_db;

    fn setup() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        init_db(&conn).unwrap();
        // Insert a test account and transaction
        conn.execute(
            "INSERT INTO accounts (id, name, account_type) VALUES (1, 'checking', 'checking')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO transactions (id, account_id, date, amount, description, import_hash) \
             VALUES (1, 1, '2025-01-15', '90.00', 'Dinner', 'hash1')",
            [],
        )
        .unwrap();
        conn
    }

    // -- ensure_person --

    #[test]
    fn ensure_person_creates_new() {
        let conn = setup();
        let id = ensure_person(&conn, "alice", None).unwrap();
        assert!(id > 0);

        let name: String = conn
            .query_row("SELECT name FROM people WHERE id = ?1", params![id], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(name, "alice");
    }

    #[test]
    fn ensure_person_returns_existing() {
        let conn = setup();
        let id1 = ensure_person(&conn, "alice", None).unwrap();
        let id2 = ensure_person(&conn, "alice", None).unwrap();
        assert_eq!(id1, id2);
    }

    #[test]
    fn ensure_person_updates_venmo() {
        let conn = setup();
        let id = ensure_person(&conn, "alice", None).unwrap();
        ensure_person(&conn, "alice", Some("@alice-v")).unwrap();

        let handle: Option<String> = conn
            .query_row(
                "SELECT venmo_handle FROM people WHERE id = ?1",
                params![id],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(handle.as_deref(), Some("@alice-v"));
    }

    #[test]
    fn ensure_person_preserves_venmo_when_none() {
        let conn = setup();
        ensure_person(&conn, "alice", Some("@alice-v")).unwrap();
        ensure_person(&conn, "alice", None).unwrap();

        let handle: Option<String> = conn
            .query_row(
                "SELECT venmo_handle FROM people WHERE name = 'alice'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(handle.as_deref(), Some("@alice-v"));
    }

    // -- split_evenly --

    #[test]
    fn split_evenly_two_people() {
        let conn = setup();
        let alice = ensure_person(&conn, "alice", None).unwrap();
        let bob = ensure_person(&conn, "bob", None).unwrap();

        split_evenly(&conn, 1, &[alice, bob]).unwrap();

        let splits: Vec<(i64, String)> = conn
            .prepare(
                "SELECT person_id, amount FROM splits WHERE transaction_id = 1 ORDER BY person_id",
            )
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();

        assert_eq!(splits.len(), 2);
        // 90 / 3 = 30.00 each
        assert_eq!(splits[0].1, "30.00");
        assert_eq!(splits[1].1, "30.00");
    }

    #[test]
    fn split_evenly_adds_shared_tag() {
        let conn = setup();
        let alice = ensure_person(&conn, "alice", None).unwrap();
        split_evenly(&conn, 1, &[alice]).unwrap();

        let tag: String = conn
            .query_row("SELECT tag FROM tags WHERE transaction_id = 1", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(tag, "shared");
    }

    #[test]
    fn split_evenly_remainder_handling() {
        let conn = setup();
        // 100 / 3 = 33.33 each (you absorb the extra cent)
        conn.execute(
            "INSERT INTO transactions (id, account_id, date, amount, description, import_hash) \
             VALUES (2, 1, '2025-01-16', '100.00', 'Drinks', 'hash2')",
            [],
        )
        .unwrap();
        let alice = ensure_person(&conn, "alice", None).unwrap();
        let bob = ensure_person(&conn, "bob", None).unwrap();

        split_evenly(&conn, 2, &[alice, bob]).unwrap();

        let amounts: Vec<String> = conn
            .prepare("SELECT amount FROM splits WHERE transaction_id = 2")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();

        for a in &amounts {
            assert_eq!(a, "33.33");
        }
    }

    // -- split_transaction (explicit amounts) --

    #[test]
    fn split_transaction_explicit_amounts() {
        let conn = setup();
        let alice = ensure_person(&conn, "alice", None).unwrap();
        let bob = ensure_person(&conn, "bob", None).unwrap();

        let splits = vec![
            (alice, Decimal::new(2000, 2)), // 20.00
            (bob, Decimal::new(3000, 2)),   // 30.00
        ];
        split_transaction(&conn, 1, &splits).unwrap();

        let stored: Vec<(i64, String)> = conn
            .prepare(
                "SELECT person_id, amount FROM splits WHERE transaction_id = 1 ORDER BY person_id",
            )
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();

        assert_eq!(stored.len(), 2);
        assert_eq!(stored[0].1, "20.00");
        assert_eq!(stored[1].1, "30.00");
    }

    #[test]
    fn split_transaction_exceeds_total() {
        let conn = setup();
        let alice = ensure_person(&conn, "alice", None).unwrap();

        let splits = vec![(alice, Decimal::new(10000, 2))]; // 100.00 > 90.00
        let result = split_transaction(&conn, 1, &splits);
        assert!(result.is_err());
        match result.unwrap_err() {
            PennyError::Split(msg) => assert!(msg.contains("exceeds")),
            other => panic!("expected Split error, got: {other:?}"),
        }
    }

    // -- settle --

    #[test]
    fn settle_person_marks_settled() {
        let conn = setup();
        let alice = ensure_person(&conn, "alice", None).unwrap();
        split_evenly(&conn, 1, &[alice]).unwrap();

        let total = settle_person(&conn, alice).unwrap();
        assert_eq!(total, Decimal::new(4500, 2)); // 90/2 = 45.00

        let count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM splits WHERE person_id = ?1 AND settled = 0",
                params![alice],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(count, 0);
    }

    #[test]
    fn settle_person_returns_zero_when_nothing_owed() {
        let conn = setup();
        let alice = ensure_person(&conn, "alice", None).unwrap();
        let total = settle_person(&conn, alice).unwrap();
        assert_eq!(total, Decimal::ZERO);
    }

    #[test]
    fn settle_single_split() {
        let conn = setup();
        let alice = ensure_person(&conn, "alice", None).unwrap();
        let bob = ensure_person(&conn, "bob", None).unwrap();
        split_evenly(&conn, 1, &[alice, bob]).unwrap();

        let split_id: i64 = conn
            .query_row(
                "SELECT id FROM splits WHERE person_id = ?1",
                params![alice],
                |r| r.get(0),
            )
            .unwrap();

        settle_split(&conn, split_id).unwrap();

        let settled: bool = conn
            .query_row(
                "SELECT settled FROM splits WHERE id = ?1",
                params![split_id],
                |r| r.get(0),
            )
            .unwrap();
        assert!(settled);

        // Bob's split should still be unsettled
        let bob_settled: bool = conn
            .query_row(
                "SELECT settled FROM splits WHERE person_id = ?1",
                params![bob],
                |r| r.get(0),
            )
            .unwrap();
        assert!(!bob_settled);
    }

    #[test]
    fn settle_split_already_settled() {
        let conn = setup();
        let alice = ensure_person(&conn, "alice", None).unwrap();
        split_evenly(&conn, 1, &[alice]).unwrap();

        let split_id: i64 = conn
            .query_row("SELECT id FROM splits LIMIT 1", [], |r| r.get(0))
            .unwrap();

        settle_split(&conn, split_id).unwrap();
        let result = settle_split(&conn, split_id);
        assert!(result.is_err());
    }

    // -- query_person_balances --

    #[test]
    fn query_balances_shows_unsettled() {
        let conn = setup();
        let alice = ensure_person(&conn, "alice", None).unwrap();
        let bob = ensure_person(&conn, "bob", None).unwrap();
        split_evenly(&conn, 1, &[alice, bob]).unwrap();

        let balances = query_person_balances(&conn).unwrap();
        assert_eq!(balances.len(), 2);
        assert_eq!(balances[0].name, "alice");
        assert_eq!(balances[0].owed_to_you, Decimal::new(3000, 2));
        assert_eq!(balances[0].unsettled_count, 1);
        assert_eq!(balances[1].name, "bob");
        assert_eq!(balances[1].owed_to_you, Decimal::new(3000, 2));
    }

    #[test]
    fn query_balances_after_settle() {
        let conn = setup();
        let alice = ensure_person(&conn, "alice", None).unwrap();
        split_evenly(&conn, 1, &[alice]).unwrap();
        settle_person(&conn, alice).unwrap();

        let balances = query_person_balances(&conn).unwrap();
        assert_eq!(balances.len(), 1);
        assert_eq!(balances[0].owed_to_you, Decimal::ZERO);
        assert_eq!(balances[0].unsettled_count, 0);
    }

    // -- query_unsettled_splits --

    #[test]
    fn query_unsettled_splits_all() {
        let conn = setup();
        let alice = ensure_person(&conn, "alice", None).unwrap();
        let bob = ensure_person(&conn, "bob", None).unwrap();
        split_evenly(&conn, 1, &[alice, bob]).unwrap();

        let details = query_unsettled_splits(&conn, None).unwrap();
        assert_eq!(details.len(), 2);
        assert_eq!(details[0].transaction_description, "Dinner");
        assert_eq!(details[0].transaction_total, Decimal::new(9000, 2));
    }

    #[test]
    fn query_unsettled_splits_filtered() {
        let conn = setup();
        let alice = ensure_person(&conn, "alice", None).unwrap();
        let bob = ensure_person(&conn, "bob", None).unwrap();
        split_evenly(&conn, 1, &[alice, bob]).unwrap();

        let details = query_unsettled_splits(&conn, Some(alice)).unwrap();
        assert_eq!(details.len(), 1);
        assert_eq!(details[0].person_name, "alice");
    }

    // -- find_person_by_name --

    #[test]
    fn find_person_existing() {
        let conn = setup();
        ensure_person(&conn, "alice", Some("@alice")).unwrap();
        let result = find_person_by_name(&conn, "alice").unwrap();
        assert!(result.is_some());
        let (_, handle) = result.unwrap();
        assert_eq!(handle.as_deref(), Some("@alice"));
    }

    #[test]
    fn find_person_missing() {
        let conn = setup();
        let result = find_person_by_name(&conn, "nobody").unwrap();
        assert!(result.is_none());
    }

    // -- integration: full lifecycle --

    #[test]
    fn full_lifecycle_split_settle() {
        let conn = setup();
        // Add a second transaction
        conn.execute(
            "INSERT INTO transactions (id, account_id, date, amount, description, import_hash) \
             VALUES (2, 1, '2025-01-20', '60.00', 'Lunch', 'hash2')",
            [],
        )
        .unwrap();

        let alice = ensure_person(&conn, "alice", Some("@alice-v")).unwrap();
        let bob = ensure_person(&conn, "bob", None).unwrap();

        // Split dinner evenly among 3 (you + alice + bob)
        split_evenly(&conn, 1, &[alice, bob]).unwrap();
        // Split lunch: alice owes 20, bob owes 25
        split_transaction(
            &conn,
            2,
            &[(alice, Decimal::new(2000, 2)), (bob, Decimal::new(2500, 2))],
        )
        .unwrap();

        // Check balances
        let balances = query_person_balances(&conn).unwrap();
        assert_eq!(balances.len(), 2);
        // alice: 30 + 20 = 50
        assert_eq!(balances[0].name, "alice");
        assert_eq!(balances[0].owed_to_you, Decimal::new(5000, 2));
        assert_eq!(balances[0].unsettled_count, 2);
        // bob: 30 + 25 = 55
        assert_eq!(balances[1].name, "bob");
        assert_eq!(balances[1].owed_to_you, Decimal::new(5500, 2));
        assert_eq!(balances[1].unsettled_count, 2);

        // Settle alice
        let settled = settle_person(&conn, alice).unwrap();
        assert_eq!(settled, Decimal::new(5000, 2));

        // Alice zeroed, bob unchanged
        let balances = query_person_balances(&conn).unwrap();
        let alice_bal = balances.iter().find(|b| b.name == "alice").unwrap();
        let bob_bal = balances.iter().find(|b| b.name == "bob").unwrap();
        assert_eq!(alice_bal.owed_to_you, Decimal::ZERO);
        assert_eq!(alice_bal.unsettled_count, 0);
        assert_eq!(bob_bal.owed_to_you, Decimal::new(5500, 2));

        // Unsettled splits should only show bob's
        let unsettled = query_unsettled_splits(&conn, None).unwrap();
        assert_eq!(unsettled.len(), 2);
        assert!(unsettled.iter().all(|s| s.person_name == "bob"));

        // Shared tags on both transactions
        let tag_count: i64 = conn
            .query_row("SELECT COUNT(*) FROM tags WHERE tag = 'shared'", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(tag_count, 2);
    }
}
