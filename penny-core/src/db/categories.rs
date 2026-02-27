use rusqlite::{Connection, OptionalExtension};

use crate::error::PennyError;

/// Ensures all categories in a " > "-delimited path exist, creating missing ones.
/// Returns the id of the leaf (most specific) category.
///
/// "Food > Restaurants > Bar & Café" creates three rows:
///   Food (parent=NULL), Restaurants (parent=Food), Bar & Café (parent=Restaurants)
pub fn ensure_category(conn: &Connection, full_path: &str) -> Result<i64, PennyError> {
    let trimmed = full_path.trim();
    if trimmed.is_empty() {
        return Err(PennyError::Import("empty category path".to_string()));
    }
    let parts: Vec<&str> = trimmed.split(" > ").collect();
    for part in &parts {
        if part.trim().is_empty() {
            return Err(PennyError::Import(format!(
                "category path has empty segment: '{full_path}'"
            )));
        }
    }
    let mut parent_id: Option<i64> = None;
    let mut current_path = String::new();

    for (i, name) in parts.iter().enumerate() {
        if i > 0 {
            current_path.push_str(" > ");
        }
        current_path.push_str(name);

        let existing: Option<i64> = conn
            .query_row(
                "SELECT id FROM categories WHERE full_path = ?1",
                [&current_path],
                |row| row.get(0),
            )
            .optional()?;

        parent_id = Some(match existing {
            Some(id) => id,
            None => {
                conn.execute(
                    "INSERT INTO categories (name, parent_id, full_path) VALUES (?1, ?2, ?3)",
                    rusqlite::params![name, parent_id, &current_path],
                )?;
                conn.last_insert_rowid()
            }
        });
    }

    parent_id.ok_or_else(|| PennyError::Import("empty category path".to_string()))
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
    fn single_category() {
        let conn = setup();
        let id = ensure_category(&conn, "Food").unwrap();

        let (name, parent_id, full_path): (String, Option<i64>, String) = conn
            .query_row(
                "SELECT name, parent_id, full_path FROM categories WHERE id = ?1",
                [id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .unwrap();

        assert_eq!(name, "Food");
        assert_eq!(parent_id, None);
        assert_eq!(full_path, "Food");
    }

    #[test]
    fn nested_category() {
        let conn = setup();
        let id = ensure_category(&conn, "Food > Restaurants").unwrap();

        let (name, full_path): (String, String) = conn
            .query_row(
                "SELECT name, full_path FROM categories WHERE id = ?1",
                [id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!(name, "Restaurants");
        assert_eq!(full_path, "Food > Restaurants");

        // Parent exists
        let parent_count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM categories WHERE full_path = 'Food'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(parent_count, 1);
    }

    #[test]
    fn idempotent() {
        let conn = setup();
        let id1 = ensure_category(&conn, "Food > Restaurants").unwrap();
        let id2 = ensure_category(&conn, "Food > Restaurants").unwrap();
        assert_eq!(id1, id2);

        let count: i64 = conn
            .query_row("SELECT COUNT(*) FROM categories", [], |row| row.get(0))
            .unwrap();
        assert_eq!(count, 2); // Food + Restaurants
    }

    #[test]
    fn reuses_parent() {
        let conn = setup();
        ensure_category(&conn, "Food > Restaurants").unwrap();
        ensure_category(&conn, "Food > Groceries").unwrap();

        let food_count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM categories WHERE name = 'Food'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(food_count, 1);

        let total: i64 = conn
            .query_row("SELECT COUNT(*) FROM categories", [], |row| row.get(0))
            .unwrap();
        assert_eq!(total, 3); // Food, Restaurants, Groceries
    }

    #[test]
    fn rejects_empty_path() {
        let conn = setup();
        let err = ensure_category(&conn, "").unwrap_err();
        match err {
            crate::error::PennyError::Import(msg) => assert!(msg.contains("empty")),
            other => panic!("expected Import error, got: {other:?}"),
        }
    }

    #[test]
    fn rejects_empty_segment() {
        let conn = setup();
        let err = ensure_category(&conn, "Food >  > Restaurants").unwrap_err();
        match err {
            crate::error::PennyError::Import(msg) => assert!(msg.contains("empty segment")),
            other => panic!("expected Import error, got: {other:?}"),
        }
    }

    #[test]
    fn rejects_whitespace_only() {
        let conn = setup();
        let err = ensure_category(&conn, "   ").unwrap_err();
        match err {
            crate::error::PennyError::Import(msg) => assert!(msg.contains("empty")),
            other => panic!("expected Import error, got: {other:?}"),
        }
    }

    #[test]
    fn three_levels() {
        let conn = setup();
        let id = ensure_category(&conn, "Food > Restaurants > Bar & Café").unwrap();

        let (name, full_path): (String, String) = conn
            .query_row(
                "SELECT name, full_path FROM categories WHERE id = ?1",
                [id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!(name, "Bar & Café");
        assert_eq!(full_path, "Food > Restaurants > Bar & Café");

        let total: i64 = conn
            .query_row("SELECT COUNT(*) FROM categories", [], |row| row.get(0))
            .unwrap();
        assert_eq!(total, 3);
    }
}
