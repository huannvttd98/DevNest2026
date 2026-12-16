//! Notes: saved commands and free-text notes (sidebar "Notes" view).

use tauri::State;

use crate::database::notes::{self, Note, SaveNoteInput};
use crate::error::{AppError, AppResult};
use crate::state::AppState;

fn require_main_window(window: &tauri::WebviewWindow) -> AppResult<()> {
    if window.label() == "main" {
        Ok(())
    } else {
        Err(AppError::validation(
            "Notes can only be changed from the main window",
        ))
    }
}

#[tauri::command]
pub async fn notes_list(state: State<'_, AppState>) -> AppResult<Vec<Note>> {
    notes::list(&*state.db.conn()?)
}

#[tauri::command]
pub async fn note_create(
    window: tauri::WebviewWindow,
    state: State<'_, AppState>,
    input: SaveNoteInput,
) -> AppResult<Note> {
    require_main_window(&window)?;
    let note = notes::create(&*state.db.conn()?, &input)?;
    tracing::info!(note = note.id, "note created");
    Ok(note)
}

#[tauri::command]
pub async fn note_update(
    window: tauri::WebviewWindow,
    state: State<'_, AppState>,
    id: String,
    input: SaveNoteInput,
) -> AppResult<Note> {
    require_main_window(&window)?;
    notes::update(&*state.db.conn()?, &id, &input)
}

#[tauri::command]
pub async fn note_set_pinned(
    window: tauri::WebviewWindow,
    state: State<'_, AppState>,
    id: String,
    pinned: bool,
) -> AppResult<Note> {
    require_main_window(&window)?;
    notes::set_pinned(&*state.db.conn()?, &id, pinned)
}

#[tauri::command]
pub async fn note_delete(
    window: tauri::WebviewWindow,
    state: State<'_, AppState>,
    id: String,
) -> AppResult<()> {
    require_main_window(&window)?;
    notes::delete(&*state.db.conn()?, &id)?;
    tracing::info!(note = id, "note deleted");
    Ok(())
}
