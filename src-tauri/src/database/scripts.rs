//! User-defined scripts (created in the Scripts view).

use rusqlite::{Connection, OptionalExtension, Row, params};
use serde::{Deserialize, Serialize};

use super::{new_id, now};
use crate::error::{AppError, AppResult};

pub const MAX_CONTENT_BYTES: usize = 256 * 1024;
const MAX_COLUMNS: usize = 20;

#[derive(Debug, Clone, Serialize)]
pub struct UserScript {
    pub id: String,
    pub name: String,
    pub description: String,
    pub content: String,
    pub needs_root: bool,
    /// Columns of `|`-separated result rows (see "Run on servers"); empty = raw output.
    pub columns: Vec<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Deserialize)]
pub struct SaveScriptInput {
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub content: String,
    #[serde(default)]
    pub needs_root: bool,
    #[serde(default)]
    pub columns: Vec<String>,
}

struct Clean {
    name: String,
    description: String,
    content: String,
    needs_root: bool,
    columns: String,
}

fn validate(input: &SaveScriptInput) -> AppResult<Clean> {
    let name = input.name.trim();
    if name.is_empty() {
        return Err(AppError::validation("Script name is required"));
    }
    if name.chars().count() > 100 {
        return Err(AppError::validation(
            "Script name must be at most 100 characters",
        ));
    }
    let description = input.description.trim();
    if description.chars().count() > 500 {
        return Err(AppError::validation(
            "Description must be at most 500 characters",
        ));
    }
    let content = input.content.replace("\r\n", "\n");
    if content.trim().is_empty() {
        return Err(AppError::validation("Script content is required"));
    }
    if content.len() > MAX_CONTENT_BYTES {
        return Err(AppError::validation("Script must be at most 256 KB"));
    }
    if content.contains('\0') {
        return Err(AppError::validation("Script must be plain text"));
    }
    let columns: Vec<&str> = input
        .columns
        .iter()
        .map(|c| c.trim())
        .filter(|c| !c.is_empty())
        .collect();
    if columns.len() > MAX_COLUMNS {
        return Err(AppError::validation(format!(
            "At most {MAX_COLUMNS} result columns"
        )));
    }
    if columns
        .iter()
        .any(|c| c.contains(['|', '\n']) || c.chars().count() > 60)
    {
        return Err(AppError::validation(
            "Column names must be at most 60 characters and must not contain \"|\"",
        ));
    }
    Ok(Clean {
        name: name.to_string(),
        description: description.to_string(),
        content,
        needs_root: input.needs_root,
        columns: columns.join("\n"),
    })
}

const COLS: &str =
    "id, name, description, content, needs_root, result_columns, created_at, updated_at";

fn from_row(r: &Row) -> rusqlite::Result<UserScript> {
    let columns: String = r.get(5)?;
    Ok(UserScript {
        id: r.get(0)?,
        name: r.get(1)?,
        description: r.get(2)?,
        content: r.get(3)?,
        needs_root: r.get(4)?,
        columns: columns
            .lines()
            .filter(|c| !c.is_empty())
            .map(String::from)
            .collect(),
        created_at: r.get(6)?,
        updated_at: r.get(7)?,
    })
}

pub fn list(conn: &Connection) -> AppResult<Vec<UserScript>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {COLS} FROM scripts ORDER BY name COLLATE NOCASE"
    ))?;
    let rows = stmt.query_map([], from_row)?;
    Ok(rows.collect::<Result<_, _>>()?)
}

pub fn get(conn: &Connection, id: &str) -> AppResult<UserScript> {
    conn.query_row(
        &format!("SELECT {COLS} FROM scripts WHERE id = ?1"),
        [id],
        from_row,
    )
    .optional()?
    .ok_or_else(|| AppError::not_found("Script"))
}

pub fn create(conn: &Connection, input: &SaveScriptInput) -> AppResult<UserScript> {
    let c = validate(input)?;
    let id = new_id();
    conn.execute(
        "INSERT INTO scripts (id, name, description, content, needs_root, result_columns, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7)",
        params![id, c.name, c.description, c.content, c.needs_root, c.columns, now()],
    )?;
    get(conn, &id)
}

pub fn update(conn: &Connection, id: &str, input: &SaveScriptInput) -> AppResult<UserScript> {
    let c = validate(input)?;
    let n = conn.execute(
        "UPDATE scripts SET name = ?2, description = ?3, content = ?4, needs_root = ?5,
                result_columns = ?6, updated_at = ?7
         WHERE id = ?1",
        params![
            id,
            c.name,
            c.description,
            c.content,
            c.needs_root,
            c.columns,
            now()
        ],
    )?;
    if n == 0 {
        return Err(AppError::not_found("Script"));
    }
    get(conn, id)
}

pub fn delete(conn: &Connection, id: &str) -> AppResult<()> {
    let n = conn.execute("DELETE FROM scripts WHERE id = ?1", [id])?;
    if n == 0 {
        return Err(AppError::not_found("Script"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::database::Db;

    fn input(name: &str, content: &str) -> SaveScriptInput {
        SaveScriptInput {
            name: name.into(),
            description: " d ".into(),
            content: content.into(),
            needs_root: true,
            columns: vec![" Host ".into(), "".into(), "Status".into()],
        }
    }

    #[test]
    fn crud() {
        let db = Db::open_in_memory().unwrap();
        let conn = db.conn().unwrap();
        let s = create(&conn, &input(" disk ", "df -h\r\n")).unwrap();
        assert_eq!(s.name, "disk");
        assert_eq!(s.description, "d");
        assert_eq!(s.content, "df -h\n");
        assert!(s.needs_root);
        assert_eq!(s.columns, vec!["Host", "Status"]);

        let u = update(&conn, &s.id, &input("b-disk", "df\n")).unwrap();
        assert_eq!(u.name, "b-disk");
        create(&conn, &input("a", "echo")).unwrap();
        let names: Vec<_> = list(&conn).unwrap().into_iter().map(|s| s.name).collect();
        assert_eq!(names, vec!["a", "b-disk"]);

        delete(&conn, &s.id).unwrap();
        assert!(get(&conn, &s.id).is_err());
        assert!(delete(&conn, &s.id).is_err());
    }

    #[test]
    fn validation() {
        let db = Db::open_in_memory().unwrap();
        let conn = db.conn().unwrap();
        assert!(create(&conn, &input(" ", "echo")).is_err());
        assert!(create(&conn, &input("x", "  \n")).is_err());
        assert!(create(&conn, &input("x", &"a".repeat(MAX_CONTENT_BYTES + 1))).is_err());
        let mut bad = input("x", "echo");
        bad.columns = vec!["a|b".into()];
        assert!(create(&conn, &bad).is_err());
    }
}
