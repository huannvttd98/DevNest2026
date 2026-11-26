use std::time::Duration;

use tauri::State;

use crate::database::connections as repo;
use crate::error::{AppError, AppResult};
use crate::scripts::{self, Script};
use crate::services::connections::{self as service, CredentialOverrides};
use crate::ssh::manager::ExecOutput;
use crate::state::AppState;

/// Upper bound for one server in "Run on servers".
const EXEC_TIMEOUT: Duration = Duration::from_secs(300);

fn require_main_window(window: &tauri::WebviewWindow) -> AppResult<()> {
    if window.label() == "main" {
        Ok(())
    } else {
        Err(AppError::validation(
            "Scripts can only be run from the main window",
        ))
    }
}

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
    require_main_window(&window)?;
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

/// Run a built-in script non-interactively on one saved connection ("Run on servers").
/// Connects first when needed (prompts are resolved by the UI like for terminals) and
/// disconnects again afterwards if no terminal uses the connection.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn script_exec(
    window: tauri::WebviewWindow,
    state: State<'_, AppState>,
    connection_id: String,
    script_id: String,
    options: Vec<String>,
    sudo: bool,
    overrides: Option<CredentialOverrides>,
    save_overrides: Option<bool>,
) -> AppResult<ExecOutput> {
    require_main_window(&window)?;
    let script = scripts::find(&script_id)?;
    let args = scripts::args_for(script, &options)?;
    let overrides = overrides.unwrap_or_default();
    let rec = repo::get(&*state.db.conn()?, &connection_id)?;
    let target = service::target_of(&rec)?;
    let known = service::known_hosts_for(&state.db, &rec)?;
    let vault = state.vault()?;

    let (live, fresh) = state
        .ssh
        .ensure_connected(&connection_id, &target, known, || {
            service::credentials_for(&state.db, vault, &rec, &overrides)
        })
        .await?;
    if fresh {
        let _ = repo::touch_connected(&*state.db.conn()?, &connection_id);
        if save_overrides.unwrap_or(false) {
            service::store_prompted(&state.db, vault, &connection_id, &overrides)?;
        }
    }

    let result = state
        .ssh
        .exec(
            &live,
            &scripts::exec_command(&args, sudo),
            scripts::normalized_content(script).as_bytes(),
            EXEC_TIMEOUT,
        )
        .await;
    drop(live);
    if fresh {
        state.ssh.release_if_idle(&connection_id).await;
    }
    let output = result?;
    tracing::info!(
        script = script.id,
        connection_id,
        exit_code = output.exit_code,
        "script executed"
    );
    Ok(output)
}
