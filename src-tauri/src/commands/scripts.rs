use tauri::State;

use crate::error::{AppError, AppResult};
use crate::scripts::{self, Script};
use crate::state::AppState;

/// Built-in scripts, including their source for the read-only viewer.
#[tauri::command]
pub fn scripts_list() -> Vec<&'static Script> {
    scripts::SCRIPTS.iter().collect()
}

/// Upload a built-in script to the terminal's server (private temp file) and run it
/// in that terminal's shell, so its output and any `sudo` prompt appear there.
#[tauri::command]
pub async fn script_run(
    window: tauri::WebviewWindow,
    state: State<'_, AppState>,
    terminal_id: String,
    script_id: String,
    options: Vec<String>,
    sudo: bool,
) -> AppResult<()> {
    if window.label() != "main" {
        return Err(AppError::validation(
            "Scripts can only be run from the main window",
        ));
    }
    let script = scripts::find(&script_id)?;
    let args = scripts::args_for(script, &options)?;
    let connection_id = state.ssh.terminal_connection_id(&terminal_id)?;
    let remote_path = scripts::temp_path();
    state
        .ssh
        .create_remote_file(
            &connection_id,
            &remote_path,
            scripts::normalized_content(script).as_bytes(),
            0o600,
        )
        .await?;
    state
        .ssh
        .write(
            &terminal_id,
            scripts::command_line(&remote_path, &args, sudo).as_bytes(),
        )
        .await?;
    tracing::info!(
        script = script.id,
        connection_id,
        sudo,
        "script started in terminal"
    );
    Ok(())
}
