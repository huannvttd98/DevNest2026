//! Notes: saved commands (pasted into a terminal) and free-text notes.
//!
//! A note is global, or linked to one connection (`connection_id`). There is deliberately
//! no foreign key to `connections`: rebuilding that table in a migration (as v4 did) would
//! fire it. Deleting a connection unlinks its notes instead (`unlink_connection`).

use rusqlite::{Connection, OptionalExtension, Row, params};
use serde::{Deserialize, Serialize};

use super::{new_id, now};
use crate::error::{AppError, AppResult};

pub const MAX_CONTENT_BYTES: usize = 64 * 1024;
const MAX_TITLE_CHARS: usize = 120;
const MAX_FOLDER_CHARS: usize = 60;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NoteKind {
    /// One or more shell lines, pasted into the active terminal.
    Command,
    /// Free text.
    Text,
}

impl NoteKind {
    fn as_str(self) -> &'static str {
        match self {
            NoteKind::Command => "command",
            NoteKind::Text => "text",
        }
    }
    fn parse(s: &str) -> Self {
        if s == "command" {
            NoteKind::Command
        } else {
            NoteKind::Text
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Note {
    pub id: String,
    pub kind: NoteKind,
    pub title: String,
    pub content: String,
    /// Free grouping label ("Docker", "Nginx"…); empty = none.
    pub folder: String,
    /// `None` = available everywhere.
    pub connection_id: Option<String>,
    pub pinned: bool,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Deserialize)]
pub struct SaveNoteInput {
    pub kind: NoteKind,
    #[serde(default)]
    pub title: String,
    pub content: String,
    #[serde(default)]
    pub folder: String,
    #[serde(default)]
    pub connection_id: Option<String>,
    #[serde(default)]
    pub pinned: bool,
}

struct Clean {
    title: String,
    content: String,
    folder: String,
    connection_id: Option<String>,
}

/// A title derived from the content when none is given (first non-empty line).
fn default_title(content: &str) -> String {
    let line = content
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or_default();
    let mut t: String = line.chars().take(60).collect();
    if line.chars().count() > 60 {
        t.push('…');
    }
    t
}

fn validate(conn: &Connection, input: &SaveNoteInput) -> AppResult<Clean> {
    let mut content = input.content.replace("\r\n", "\n");
    if input.kind == NoteKind::Command {
        // Trailing newlines would press Enter when pasted.
        content = content.trim_end().to_string();
    }
    if content.trim().is_empty() {
        return Err(AppError::validation(match input.kind {
            NoteKind::Command => "Command is required",
            NoteKind::Text => "Note text is required",
        }));
    }
    if content.len() > MAX_CONTENT_BYTES {
        return Err(AppError::validation("A note must be at most 64 KB"));
    }
    if content.contains('\0') {
        return Err(AppError::validation("A note must be plain text"));
    }
    let title = match input.title.trim() {
        "" => default_title(&content),
        t => t.to_string(),
    };
    if title.chars().count() > MAX_TITLE_CHARS {
        return Err(AppError::validation(format!(
            "Title must be at most {MAX_TITLE_CHARS} characters"
        )));
    }
    let folder = input.folder.trim().to_string();
    if folder.chars().count() > MAX_FOLDER_CHARS || folder.contains('\n') {
        return Err(AppError::validation(format!(
            "Folder must be one line of at most {MAX_FOLDER_CHARS} characters"
        )));
    }
    let connection_id = match input.connection_id.as_deref().map(str::trim) {
        Some(id) if !id.is_empty() => {
            let exists: Option<i64> = conn
                .query_row("SELECT 1 FROM connections WHERE id = ?1", [id], |r| {
                    r.get(0)
                })
                .optional()?;
            if exists.is_none() {
                return Err(AppError::validation("The linked server no longer exists"));
            }
            Some(id.to_string())
        }
        _ => None,
    };
    Ok(Clean {
        title,
        content,
        folder,
        connection_id,
    })
}

const COLS: &str =
    "id, kind, title, content, folder, connection_id, pinned, created_at, updated_at";

fn from_row(r: &Row) -> rusqlite::Result<Note> {
    let kind: String = r.get(1)?;
    Ok(Note {
        id: r.get(0)?,
        kind: NoteKind::parse(&kind),
        title: r.get(2)?,
        content: r.get(3)?,
        folder: r.get(4)?,
        connection_id: r.get(5)?,
        pinned: r.get(6)?,
        created_at: r.get(7)?,
        updated_at: r.get(8)?,
    })
}

/// Pinned first, then by folder and title.
pub fn list(conn: &Connection) -> AppResult<Vec<Note>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {COLS} FROM notes ORDER BY pinned DESC, folder COLLATE NOCASE, title COLLATE NOCASE"
    ))?;
    let rows = stmt.query_map([], from_row)?;
    Ok(rows.collect::<Result<_, _>>()?)
}

pub fn get(conn: &Connection, id: &str) -> AppResult<Note> {
    conn.query_row(
        &format!("SELECT {COLS} FROM notes WHERE id = ?1"),
        [id],
        from_row,
    )
    .optional()?
    .ok_or_else(|| AppError::not_found("Note"))
}

pub fn create(conn: &Connection, input: &SaveNoteInput) -> AppResult<Note> {
    let c = validate(conn, input)?;
    let id = new_id();
    let ts = now();
    conn.execute(
        "INSERT INTO notes (id, kind, title, content, folder, connection_id, pinned, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?8)",
        params![
            id,
            input.kind.as_str(),
            c.title,
            c.content,
            c.folder,
            c.connection_id,
            input.pinned,
            ts
        ],
    )?;
    get(conn, &id)
}

pub fn update(conn: &Connection, id: &str, input: &SaveNoteInput) -> AppResult<Note> {
    let c = validate(conn, input)?;
    let n = conn.execute(
        "UPDATE notes SET kind = ?2, title = ?3, content = ?4, folder = ?5, connection_id = ?6,
             pinned = ?7, updated_at = ?8
         WHERE id = ?1",
        params![
            id,
            input.kind.as_str(),
            c.title,
            c.content,
            c.folder,
            c.connection_id,
            input.pinned,
            now()
        ],
    )?;
    if n == 0 {
        return Err(AppError::not_found("Note"));
    }
    get(conn, id)
}

/// Pin / unpin without touching `updated_at`.
pub fn set_pinned(conn: &Connection, id: &str, pinned: bool) -> AppResult<Note> {
    let n = conn.execute(
        "UPDATE notes SET pinned = ?2 WHERE id = ?1",
        params![id, pinned],
    )?;
    if n == 0 {
        return Err(AppError::not_found("Note"));
    }
    get(conn, id)
}

pub fn delete(conn: &Connection, id: &str) -> AppResult<()> {
    let n = conn.execute("DELETE FROM notes WHERE id = ?1", [id])?;
    if n == 0 {
        return Err(AppError::not_found("Note"));
    }
    Ok(())
}

/// A deleted connection's notes become global (the user's text is never lost).
pub fn unlink_connection(conn: &Connection, connection_id: &str) -> AppResult<()> {
    conn.execute(
        "UPDATE notes SET connection_id = NULL WHERE connection_id = ?1",
        [connection_id],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::database::Db;

    fn input(kind: NoteKind, content: &str) -> SaveNoteInput {
        SaveNoteInput {
            kind,
            title: String::new(),
            content: content.into(),
            folder: String::new(),
            connection_id: None,
            pinned: false,
        }
    }

    fn add_connection(conn: &Connection, id: &str) {
        conn.execute(
            "INSERT INTO connections (id, name, host, port, username, auth_type, created_at, updated_at)
             VALUES (?1, 'srv', 'h', 22, 'root', 'password', 't', 't')",
            [id],
        )
        .unwrap();
    }

    #[test]
    fn crud_and_defaults() {
        let db = Db::open_in_memory().unwrap();
        let conn = db.conn().unwrap();
        let n = create(&conn, &input(NoteKind::Command, "docker ps -a\r\n\r\n")).unwrap();
        assert_eq!(n.kind, NoteKind::Command);
        // Title from the first line, trailing newline dropped (it would press Enter).
        assert_eq!(n.title, "docker ps -a");
        assert_eq!(n.content, "docker ps -a");
        assert_eq!(n.connection_id, None);

        let mut up = input(NoteKind::Text, "line 1\r\nline 2\n");
        up.title = "  Ghi chú  ".into();
        up.folder = " Docker ".into();
        let n = update(&conn, &n.id, &up).unwrap();
        assert_eq!(n.title, "Ghi chú");
        assert_eq!(n.folder, "Docker");
        // Text keeps its trailing newline.
        assert_eq!(n.content, "line 1\nline 2\n");

        assert!(set_pinned(&conn, &n.id, true).unwrap().pinned);
        assert_eq!(list(&conn).unwrap().len(), 1);
        delete(&conn, &n.id).unwrap();
        assert!(list(&conn).unwrap().is_empty());
        assert_eq!(
            delete(&conn, &n.id).unwrap_err().code,
            crate::error::ErrorCode::NotFound
        );
    }

    #[test]
    fn validation() {
        let db = Db::open_in_memory().unwrap();
        let conn = db.conn().unwrap();
        assert!(create(&conn, &input(NoteKind::Command, "  \n ")).is_err());
        assert!(create(&conn, &input(NoteKind::Text, "a\0b")).is_err());
        assert!(
            create(
                &conn,
                &input(NoteKind::Text, &"x".repeat(MAX_CONTENT_BYTES + 1))
            )
            .is_err()
        );
        let mut i = input(NoteKind::Text, "x");
        i.connection_id = Some("missing".into());
        assert!(create(&conn, &i).is_err());
        let mut i = input(NoteKind::Text, "x");
        i.folder = "a\nb".into();
        assert!(create(&conn, &i).is_err());
        // Long first line: shortened title.
        let n = create(&conn, &input(NoteKind::Text, &"y".repeat(200))).unwrap();
        assert_eq!(n.title.chars().count(), 61);
    }

    #[test]
    fn pinned_first_then_folder_and_title() {
        let db = Db::open_in_memory().unwrap();
        let conn = db.conn().unwrap();
        let mut b = input(NoteKind::Command, "b");
        b.folder = "Nginx".into();
        create(&conn, &b).unwrap();
        let mut a = input(NoteKind::Command, "a");
        a.folder = "docker".into();
        create(&conn, &a).unwrap();
        let mut p = input(NoteKind::Text, "z pinned");
        p.pinned = true;
        create(&conn, &p).unwrap();
        let titles: Vec<String> = list(&conn).unwrap().into_iter().map(|n| n.title).collect();
        assert_eq!(titles, ["z pinned", "a", "b"]);
    }

    #[test]
    fn deleting_a_connection_makes_its_notes_global() {
        let db = Db::open_in_memory().unwrap();
        let conn = db.conn().unwrap();
        add_connection(&conn, "c1");
        let mut i = input(NoteKind::Command, "systemctl status nginx");
        i.connection_id = Some("c1".into());
        let n = create(&conn, &i).unwrap();
        assert_eq!(n.connection_id.as_deref(), Some("c1"));
        unlink_connection(&conn, "c1").unwrap();
        assert_eq!(get(&conn, &n.id).unwrap().connection_id, None);
    }
}
