pub mod app;
pub mod connections;
pub mod notes;
pub mod scripts;
pub mod ssh;

/// File-browser commands (local folders, SFTP list/download/read) are only served to the main
/// window, which hosts the "Files" tabs.
pub fn require_main_window(window: &tauri::WebviewWindow) -> crate::error::AppResult<()> {
    if window.label() == "main" {
        Ok(())
    } else {
        Err(crate::error::AppError::validation(
            "This command is only available in the main window",
        ))
    }
}
