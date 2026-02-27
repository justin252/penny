use chrono::NaiveDate;
use rusqlite::{params, Connection};
use rust_decimal::Decimal;

use crate::error::PennyError;

#[derive(Debug)]
pub struct ReimbursementDetail {
    pub id: i64,
    pub transaction_id: i64,
    pub transaction_date: NaiveDate,
    pub transaction_amount: Decimal,
    pub transaction_description: String,
    pub account_name: String,
    pub receipt_path: Option<String>,
    pub owed_by: String,
    pub status: String,
    pub submitted_at: Option<String>,
    pub reimbursed_at: Option<String>,
}

#[derive(Debug, Default)]
pub struct ReimbursementSummary {
    pub flagged_total: Decimal,
    pub flagged_count: i64,
    pub submitted_total: Decimal,
    pub submitted_count: i64,
    pub reimbursed_total: Decimal,
    pub reimbursed_count: i64,
}

/// Flag a transaction for reimbursement. Returns the reimbursement ID.
pub fn flag_transaction(
    conn: &Connection,
    transaction_id: i64,
    owed_by: &str,
) -> Result<i64, PennyError> {
    // Verify transaction exists
    let exists: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM transactions WHERE id = ?1)",
        params![transaction_id],
        |row| row.get(0),
    )?;
    if !exists {
        return Err(PennyError::Reimbursement(format!(
            "transaction {transaction_id} not found"
        )));
    }

    // Insert reimbursement (UNIQUE constraint handles duplicates)
    conn.execute(
        "INSERT INTO reimbursements (transaction_id, owed_by) VALUES (?1, ?2)",
        params![transaction_id, owed_by],
    )
    .map_err(|e| match e {
        rusqlite::Error::SqliteFailure(err, _)
            if err.code == rusqlite::ErrorCode::ConstraintViolation =>
        {
            PennyError::Reimbursement(format!(
                "transaction {transaction_id} is already flagged for reimbursement"
            ))
        }
        other => PennyError::Db(other),
    })?;

    let reimbursement_id = conn.last_insert_rowid();

    // Add "reimbursable" tag
    conn.execute(
        "INSERT OR IGNORE INTO tags (transaction_id, tag) VALUES (?1, 'reimbursable')",
        params![transaction_id],
    )?;

    Ok(reimbursement_id)
}

/// Attach a receipt file path to a reimbursement.
pub fn attach_receipt(
    conn: &Connection,
    reimbursement_id: i64,
    path: &str,
) -> Result<(), PennyError> {
    let updated = conn.execute(
        "UPDATE reimbursements SET receipt_path = ?1 WHERE id = ?2",
        params![path, reimbursement_id],
    )?;
    if updated == 0 {
        return Err(PennyError::Reimbursement(format!(
            "reimbursement {reimbursement_id} not found"
        )));
    }
    Ok(())
}

/// Mark a reimbursement as submitted.
pub fn submit(conn: &Connection, reimbursement_id: i64) -> Result<(), PennyError> {
    let updated = conn.execute(
        "UPDATE reimbursements SET status = 'submitted', submitted_at = datetime('now') WHERE id = ?1 AND status = 'flagged'",
        params![reimbursement_id],
    )?;
    if updated == 0 {
        // Check if it exists at all
        let status: Option<String> = conn
            .query_row(
                "SELECT status FROM reimbursements WHERE id = ?1",
                params![reimbursement_id],
                |row| row.get(0),
            )
            .ok();
        return match status {
            Some(s) => Err(PennyError::Reimbursement(format!(
                "reimbursement {reimbursement_id} has status '{s}', expected 'flagged'"
            ))),
            None => Err(PennyError::Reimbursement(format!(
                "reimbursement {reimbursement_id} not found"
            ))),
        };
    }
    Ok(())
}

/// Mark a reimbursement as reimbursed (done).
pub fn mark_reimbursed(conn: &Connection, reimbursement_id: i64) -> Result<(), PennyError> {
    let updated = conn.execute(
        "UPDATE reimbursements SET status = 'reimbursed', reimbursed_at = datetime('now') WHERE id = ?1 AND status = 'submitted'",
        params![reimbursement_id],
    )?;
    if updated == 0 {
        let status: Option<String> = conn
            .query_row(
                "SELECT status FROM reimbursements WHERE id = ?1",
                params![reimbursement_id],
                |row| row.get(0),
            )
            .ok();
        return match status {
            Some(s) => Err(PennyError::Reimbursement(format!(
                "reimbursement {reimbursement_id} has status '{s}', expected 'submitted'"
            ))),
            None => Err(PennyError::Reimbursement(format!(
                "reimbursement {reimbursement_id} not found"
            ))),
        };
    }
    Ok(())
}

/// Query reimbursements with transaction details.
pub fn query_reimbursements(
    conn: &Connection,
    status_filter: Option<&str>,
) -> Result<Vec<ReimbursementDetail>, PennyError> {
    let (sql, filter_params): (String, Vec<Box<dyn rusqlite::types::ToSql>>) = match status_filter {
        Some(status) => (
            "SELECT r.id, r.transaction_id, t.date, t.amount, t.description, a.name, \
                 r.receipt_path, r.owed_by, r.status, r.submitted_at, r.reimbursed_at \
                 FROM reimbursements r \
                 JOIN transactions t ON t.id = r.transaction_id \
                 JOIN accounts a ON a.id = t.account_id \
                 WHERE r.status = ?1 \
                 ORDER BY t.date DESC"
                .to_string(),
            vec![Box::new(status.to_string())],
        ),
        None => (
            "SELECT r.id, r.transaction_id, t.date, t.amount, t.description, a.name, \
                 r.receipt_path, r.owed_by, r.status, r.submitted_at, r.reimbursed_at \
                 FROM reimbursements r \
                 JOIN transactions t ON t.id = r.transaction_id \
                 JOIN accounts a ON a.id = t.account_id \
                 ORDER BY t.date DESC"
                .to_string(),
            vec![],
        ),
    };

    let params_refs: Vec<&dyn rusqlite::types::ToSql> =
        filter_params.iter().map(|p| p.as_ref()).collect();
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(params_refs.as_slice(), |row| {
        let date_str: String = row.get(2)?;
        let amount_str: String = row.get(3)?;
        Ok((
            row.get::<_, i64>(0)?,
            row.get::<_, i64>(1)?,
            date_str,
            amount_str,
            row.get::<_, String>(4)?,
            row.get::<_, String>(5)?,
            row.get::<_, Option<String>>(6)?,
            row.get::<_, String>(7)?,
            row.get::<_, String>(8)?,
            row.get::<_, Option<String>>(9)?,
            row.get::<_, Option<String>>(10)?,
        ))
    })?;

    let mut results = Vec::new();
    for row in rows {
        let (
            id,
            transaction_id,
            date_str,
            amount_str,
            description,
            account_name,
            receipt_path,
            owed_by,
            status,
            submitted_at,
            reimbursed_at,
        ) = row?;
        let transaction_date = NaiveDate::parse_from_str(&date_str, "%Y-%m-%d")
            .map_err(|e| PennyError::Reimbursement(format!("bad date '{date_str}': {e}")))?;
        let transaction_amount: Decimal = amount_str
            .parse()
            .map_err(|e| PennyError::Reimbursement(format!("bad amount '{amount_str}': {e}")))?;
        results.push(ReimbursementDetail {
            id,
            transaction_id,
            transaction_date,
            transaction_amount,
            transaction_description: description,
            account_name,
            receipt_path,
            owed_by,
            status,
            submitted_at,
            reimbursed_at,
        });
    }
    Ok(results)
}

/// Aggregate reimbursement totals by status.
pub fn reimbursement_summary(conn: &Connection) -> Result<ReimbursementSummary, PennyError> {
    let mut stmt = conn.prepare(
        "SELECT r.status, COALESCE(SUM(CAST(t.amount AS REAL)), 0), COUNT(*) \
         FROM reimbursements r \
         JOIN transactions t ON t.id = r.transaction_id \
         GROUP BY r.status",
    )?;
    let mut summary = ReimbursementSummary::default();
    let rows = stmt.query_map([], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, f64>(1)?,
            row.get::<_, i64>(2)?,
        ))
    })?;
    for row in rows {
        let (status, total, count) = row?;
        let total_dec = Decimal::from_f64_retain(total).unwrap_or_default();
        match status.as_str() {
            "flagged" => {
                summary.flagged_total = total_dec;
                summary.flagged_count = count;
            }
            "submitted" => {
                summary.submitted_total = total_dec;
                summary.submitted_count = count;
            }
            "reimbursed" => {
                summary.reimbursed_total = total_dec;
                summary.reimbursed_count = count;
            }
            _ => {}
        }
    }
    Ok(summary)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::init_db;
    use std::str::FromStr;

    fn setup_db() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        init_db(&conn).unwrap();
        conn
    }

    fn insert_test_transaction(conn: &Connection, amount: &str, desc: &str) -> i64 {
        conn.execute(
            "INSERT INTO accounts (name, account_type) VALUES ('Test Card', 'credit')",
            [],
        )
        .ok(); // ignore if already exists
        let account_id: i64 = conn
            .query_row(
                "SELECT id FROM accounts WHERE name = 'Test Card'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        conn.execute(
            "INSERT INTO transactions (account_id, date, amount, description, import_hash) \
             VALUES (?1, '2025-01-15', ?2, ?3, ?4)",
            params![account_id, amount, desc, format!("hash_{desc}")],
        )
        .unwrap();
        conn.last_insert_rowid()
    }

    #[test]
    fn flag_transaction_success() {
        let conn = setup_db();
        let txn_id = insert_test_transaction(&conn, "-50.00", "lunch");
        let reimb_id = flag_transaction(&conn, txn_id, "Employer").unwrap();
        assert!(reimb_id > 0);

        // Verify tag was added
        let tag: String = conn
            .query_row(
                "SELECT tag FROM tags WHERE transaction_id = ?1",
                params![txn_id],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(tag, "reimbursable");
    }

    #[test]
    fn flag_transaction_duplicate_error() {
        let conn = setup_db();
        let txn_id = insert_test_transaction(&conn, "-50.00", "lunch_dup");
        flag_transaction(&conn, txn_id, "Employer").unwrap();
        let err = flag_transaction(&conn, txn_id, "Employer").unwrap_err();
        assert!(err.to_string().contains("already flagged"));
    }

    #[test]
    fn flag_transaction_not_found() {
        let conn = setup_db();
        let err = flag_transaction(&conn, 9999, "Employer").unwrap_err();
        assert!(err.to_string().contains("not found"));
    }

    #[test]
    fn attach_receipt_success() {
        let conn = setup_db();
        let txn_id = insert_test_transaction(&conn, "-30.00", "receipt_test");
        let reimb_id = flag_transaction(&conn, txn_id, "Employer").unwrap();
        attach_receipt(&conn, reimb_id, "receipts/2025-01-15_lunch.pdf").unwrap();

        let path: String = conn
            .query_row(
                "SELECT receipt_path FROM reimbursements WHERE id = ?1",
                params![reimb_id],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(path, "receipts/2025-01-15_lunch.pdf");
    }

    #[test]
    fn attach_receipt_not_found() {
        let conn = setup_db();
        let err = attach_receipt(&conn, 9999, "some/path.pdf").unwrap_err();
        assert!(err.to_string().contains("not found"));
    }

    #[test]
    fn lifecycle_flag_submit_reimburse() {
        let conn = setup_db();
        let txn_id = insert_test_transaction(&conn, "-75.00", "lifecycle");
        let reimb_id = flag_transaction(&conn, txn_id, "Employer").unwrap();

        // Can't reimburse before submitting
        let err = mark_reimbursed(&conn, reimb_id).unwrap_err();
        assert!(err.to_string().contains("expected 'submitted'"));

        submit(&conn, reimb_id).unwrap();

        // Can't submit again
        let err = submit(&conn, reimb_id).unwrap_err();
        assert!(err.to_string().contains("expected 'flagged'"));

        mark_reimbursed(&conn, reimb_id).unwrap();

        // Can't reimburse again
        let err = mark_reimbursed(&conn, reimb_id).unwrap_err();
        assert!(err.to_string().contains("expected 'submitted'"));
    }

    #[test]
    fn submit_not_found() {
        let conn = setup_db();
        let err = submit(&conn, 9999).unwrap_err();
        assert!(err.to_string().contains("not found"));
    }

    #[test]
    fn mark_reimbursed_not_found() {
        let conn = setup_db();
        let err = mark_reimbursed(&conn, 9999).unwrap_err();
        assert!(err.to_string().contains("not found"));
    }

    #[test]
    fn query_reimbursements_with_join() {
        let conn = setup_db();
        let txn_id = insert_test_transaction(&conn, "-50.00", "query_test");
        flag_transaction(&conn, txn_id, "Employer").unwrap();

        let results = query_reimbursements(&conn, None).unwrap();
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].transaction_description, "query_test");
        assert_eq!(results[0].account_name, "Test Card");
        assert_eq!(
            results[0].transaction_amount,
            Decimal::from_str("-50.00").unwrap()
        );
        assert_eq!(results[0].status, "flagged");
        assert_eq!(results[0].owed_by, "Employer");
    }

    #[test]
    fn query_reimbursements_filter_by_status() {
        let conn = setup_db();
        let txn1 = insert_test_transaction(&conn, "-50.00", "filter_flagged");
        let txn2 = insert_test_transaction(&conn, "-75.00", "filter_submitted");
        flag_transaction(&conn, txn1, "Employer").unwrap();
        let reimb2 = flag_transaction(&conn, txn2, "Employer").unwrap();
        submit(&conn, reimb2).unwrap();

        let flagged = query_reimbursements(&conn, Some("flagged")).unwrap();
        assert_eq!(flagged.len(), 1);
        assert_eq!(flagged[0].transaction_description, "filter_flagged");

        let submitted = query_reimbursements(&conn, Some("submitted")).unwrap();
        assert_eq!(submitted.len(), 1);
        assert_eq!(submitted[0].transaction_description, "filter_submitted");

        let all = query_reimbursements(&conn, None).unwrap();
        assert_eq!(all.len(), 2);
    }

    #[test]
    fn summary_aggregation() {
        let conn = setup_db();
        let txn1 = insert_test_transaction(&conn, "-50.00", "summary_1");
        let txn2 = insert_test_transaction(&conn, "-75.00", "summary_2");
        let txn3 = insert_test_transaction(&conn, "-100.00", "summary_3");

        flag_transaction(&conn, txn1, "Employer").unwrap();
        let reimb2 = flag_transaction(&conn, txn2, "Employer").unwrap();
        let reimb3 = flag_transaction(&conn, txn3, "Employer").unwrap();

        submit(&conn, reimb2).unwrap();
        submit(&conn, reimb3).unwrap();
        mark_reimbursed(&conn, reimb3).unwrap();

        let summary = reimbursement_summary(&conn).unwrap();
        assert_eq!(summary.flagged_count, 1);
        assert_eq!(summary.submitted_count, 1);
        assert_eq!(summary.reimbursed_count, 1);
        // Amounts are negative (expenses), so totals should be negative
        assert_eq!(summary.flagged_total, Decimal::from_str("-50").unwrap());
        assert_eq!(summary.submitted_total, Decimal::from_str("-75").unwrap());
        assert_eq!(summary.reimbursed_total, Decimal::from_str("-100").unwrap());
    }

    #[test]
    fn summary_empty() {
        let conn = setup_db();
        let summary = reimbursement_summary(&conn).unwrap();
        assert_eq!(summary.flagged_count, 0);
        assert_eq!(summary.submitted_count, 0);
        assert_eq!(summary.reimbursed_count, 0);
        assert_eq!(summary.flagged_total, Decimal::ZERO);
        assert_eq!(summary.submitted_total, Decimal::ZERO);
        assert_eq!(summary.reimbursed_total, Decimal::ZERO);
    }
}
