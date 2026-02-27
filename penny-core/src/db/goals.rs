use std::str::FromStr;

use chrono::NaiveDate;
use rusqlite::Connection;
use rust_decimal::Decimal;

use crate::error::PennyError;

#[derive(Debug)]
pub struct GoalProgress {
    pub goal_id: i64,
    pub name: String,
    pub target: Decimal,
    pub current: Decimal,
    pub remaining: Decimal,
    pub percent_complete: f64,
    pub deadline: Option<NaiveDate>,
    pub days_left: Option<i64>,
    pub required_per_month: Option<Decimal>,
    pub status: String,
}

/// Create a new savings goal. Returns the goal id.
pub fn create_goal(
    conn: &Connection,
    name: &str,
    target: Decimal,
    deadline: Option<NaiveDate>,
    account_id: Option<i64>,
) -> Result<i64, PennyError> {
    conn.execute(
        "INSERT INTO goals (name, target_amount, deadline, account_id)
         VALUES (?1, ?2, ?3, ?4)",
        rusqlite::params![
            name,
            target.to_string(),
            deadline.map(|d| d.to_string()),
            account_id,
        ],
    )?;
    Ok(conn.last_insert_rowid())
}

/// Add (or subtract) from a goal's current amount.
pub fn update_goal_amount(conn: &Connection, id: i64, amount: Decimal) -> Result<(), PennyError> {
    let current_str: String = conn
        .query_row(
            "SELECT current_amount FROM goals WHERE id = ?1",
            rusqlite::params![id],
            |row| row.get(0),
        )
        .map_err(|_| PennyError::Goal(format!("no goal with id {id}")))?;

    let current = Decimal::from_str(&current_str)
        .map_err(|e| PennyError::Goal(format!("invalid goal amount: {e}")))?;

    let new_amount = current + amount;
    conn.execute(
        "UPDATE goals SET current_amount = ?1 WHERE id = ?2",
        rusqlite::params![new_amount.to_string(), id],
    )?;
    Ok(())
}

/// Mark a goal as completed or cancelled.
pub fn update_goal_status(conn: &Connection, id: i64, status: &str) -> Result<(), PennyError> {
    let affected = conn.execute(
        "UPDATE goals SET status = ?1 WHERE id = ?2",
        rusqlite::params![status, id],
    )?;
    if affected == 0 {
        return Err(PennyError::Goal(format!("no goal with id {id}")));
    }
    Ok(())
}

/// Query all goals, optionally filtered by status. Returns progress info.
pub fn query_goals(
    conn: &Connection,
    status_filter: Option<&str>,
    today: NaiveDate,
) -> Result<Vec<GoalProgress>, PennyError> {
    let sql = match status_filter {
        Some(_) => {
            "SELECT id, name, target_amount, current_amount, deadline, status
             FROM goals WHERE status = ?1 ORDER BY name"
        }
        None => {
            "SELECT id, name, target_amount, current_amount, deadline, status
             FROM goals ORDER BY name"
        }
    };

    let mut stmt = conn.prepare(sql)?;
    let rows: Vec<(i64, String, String, String, Option<String>, String)> = match status_filter {
        Some(s) => stmt
            .query_map(rusqlite::params![s], |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                    row.get(5)?,
                ))
            })?
            .collect::<Result<_, _>>()?,
        None => stmt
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
            .collect::<Result<_, _>>()?,
    };

    let mut results = Vec::new();

    for (goal_id, name, target_str, current_str, deadline_str, status) in rows {
        let target = Decimal::from_str(&target_str)
            .map_err(|e| PennyError::Goal(format!("invalid target amount: {e}")))?;
        let current = Decimal::from_str(&current_str)
            .map_err(|e| PennyError::Goal(format!("invalid current amount: {e}")))?;

        let remaining = target - current;

        use rust_decimal::prelude::ToPrimitive;
        let percent_complete = if target.is_zero() {
            100.0
        } else {
            (current.to_f64().unwrap_or(0.0) / target.to_f64().unwrap_or(1.0)) * 100.0
        };

        let deadline = deadline_str
            .as_deref()
            .and_then(|s| NaiveDate::parse_from_str(s, "%Y-%m-%d").ok());

        let days_left = deadline.map(|d| (d - today).num_days());

        let required_per_month = match (deadline, remaining > Decimal::ZERO) {
            (Some(d), true) => {
                let months_left = months_between(today, d);
                if months_left > 0.0 {
                    let rem_f64 = remaining.to_f64().unwrap_or(0.0);
                    let per_month = rem_f64 / months_left;
                    Some(
                        Decimal::from_str_exact(&format!("{per_month:.2}"))
                            .unwrap_or(Decimal::ZERO),
                    )
                } else {
                    None
                }
            }
            _ => None,
        };

        results.push(GoalProgress {
            goal_id,
            name,
            target,
            current,
            remaining,
            percent_complete,
            deadline,
            days_left,
            required_per_month,
            status,
        });
    }

    Ok(results)
}

fn months_between(from: NaiveDate, to: NaiveDate) -> f64 {
    let days = (to - from).num_days();
    if days <= 0 {
        return 0.0;
    }
    days as f64 / 30.44 // average days per month
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::{self, accounts};

    fn setup() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        db::init_db(&conn).unwrap();
        conn
    }

    fn today() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 2, 27).unwrap()
    }

    #[test]
    fn create_and_query_goal() {
        let conn = setup();
        let id = create_goal(
            &conn,
            "Emergency Fund",
            "10000".parse().unwrap(),
            None,
            None,
        )
        .unwrap();
        assert!(id > 0);

        let goals = query_goals(&conn, Some("active"), today()).unwrap();
        assert_eq!(goals.len(), 1);
        assert_eq!(goals[0].name, "Emergency Fund");
        assert_eq!(goals[0].target, Decimal::new(10000, 0));
        assert_eq!(goals[0].current, Decimal::ZERO);
        assert_eq!(goals[0].percent_complete, 0.0);
    }

    #[test]
    fn update_goal_amount_adds() {
        let conn = setup();
        let id = create_goal(&conn, "Vacation", "5000".parse().unwrap(), None, None).unwrap();

        update_goal_amount(&conn, id, "1000".parse().unwrap()).unwrap();
        update_goal_amount(&conn, id, "500".parse().unwrap()).unwrap();

        let goals = query_goals(&conn, None, today()).unwrap();
        assert_eq!(goals[0].current, Decimal::new(1500, 0));
        assert_eq!(goals[0].remaining, Decimal::new(3500, 0));
    }

    #[test]
    fn goal_percent_complete() {
        let conn = setup();
        let id = create_goal(&conn, "Car", "20000".parse().unwrap(), None, None).unwrap();
        update_goal_amount(&conn, id, "5000".parse().unwrap()).unwrap();

        let goals = query_goals(&conn, None, today()).unwrap();
        assert!((goals[0].percent_complete - 25.0).abs() < 0.01);
    }

    #[test]
    fn goal_with_deadline_computes_days_left() {
        let conn = setup();
        let deadline = NaiveDate::from_ymd_opt(2026, 6, 1).unwrap();
        create_goal(&conn, "Trip", "3000".parse().unwrap(), Some(deadline), None).unwrap();

        let goals = query_goals(&conn, None, today()).unwrap();
        let days = goals[0].days_left.unwrap();
        assert!(days > 0);
        assert!(days < 365);
    }

    #[test]
    fn goal_required_per_month() {
        let conn = setup();
        let deadline = NaiveDate::from_ymd_opt(2026, 8, 27).unwrap();
        let id = create_goal(
            &conn,
            "Laptop",
            "3000".parse().unwrap(),
            Some(deadline),
            None,
        )
        .unwrap();
        update_goal_amount(&conn, id, "600".parse().unwrap()).unwrap();

        let goals = query_goals(&conn, None, today()).unwrap();
        let rpm = goals[0].required_per_month.unwrap();
        use rust_decimal::prelude::ToPrimitive;
        let rpm_f64 = rpm.to_f64().unwrap();
        assert!(rpm_f64 > 350.0 && rpm_f64 < 450.0);
    }

    #[test]
    fn goal_status_filter() {
        let conn = setup();
        create_goal(&conn, "A", "1000".parse().unwrap(), None, None).unwrap();
        let id2 = create_goal(&conn, "B", "2000".parse().unwrap(), None, None).unwrap();
        update_goal_status(&conn, id2, "completed").unwrap();

        let active = query_goals(&conn, Some("active"), today()).unwrap();
        assert_eq!(active.len(), 1);
        assert_eq!(active[0].name, "A");

        let completed = query_goals(&conn, Some("completed"), today()).unwrap();
        assert_eq!(completed.len(), 1);
        assert_eq!(completed[0].name, "B");
    }

    #[test]
    fn update_nonexistent_goal_errors() {
        let conn = setup();
        let result = update_goal_amount(&conn, 999, "100".parse().unwrap());
        assert!(result.is_err());
    }

    #[test]
    fn goal_with_account() {
        let conn = setup();
        let acct = accounts::ensure_account(&conn, "Savings", Some("savings")).unwrap();

        let id = create_goal(
            &conn,
            "Emergency",
            "10000".parse().unwrap(),
            None,
            Some(acct),
        )
        .unwrap();
        assert!(id > 0);
    }
}
