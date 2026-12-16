use std::time::Duration;

use tauri::State;

use crate::database::connections as repo;
use crate::database::scripts::{self as user_scripts, SaveScriptInput};
use crate::error::{AppError, AppResult, ErrorCode};
use crate::scripts::{self, ScriptInfo};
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
            "Scripts can only be used from the main window",
        ))
    }
}

/// Built-in scripts followed by the user's scripts, including their source.
#[tauri::command]
pub async fn scripts_list(state: State<'_, AppState>) -> AppResult<Vec<ScriptInfo>> {
    scripts::list_all(&*state.db.conn()?)
}

#[tauri::command]
pub async fn script_create(
    window: tauri::WebviewWindow,
    state: State<'_, AppState>,
    input: SaveScriptInput,
) -> AppResult<ScriptInfo> {
    require_main_window(&window)?;
    let script = user_scripts::create(&*state.db.conn()?, &input)?;
    tracing::info!(script = script.id, "user script created");
    Ok(script.into())
}

#[tauri::command]
pub async fn script_update(
    window: tauri::WebviewWindow,
    state: State<'_, AppState>,
    id: String,
    input: SaveScriptInput,
) -> AppResult<ScriptInfo> {
    require_main_window(&window)?;
    Ok(user_scripts::update(&*state.db.conn()?, &id, &input)?.into())
}

#[tauri::command]
pub async fn script_delete(
    window: tauri::WebviewWindow,
    state: State<'_, AppState>,
    id: String,
) -> AppResult<()> {
    require_main_window(&window)?;
    user_scripts::delete(&*state.db.conn()?, &id)?;
    tracing::info!(script = id, "user script deleted");
    Ok(())
}

/// Upload a script to the terminal's server (private temp file) and run it in that
/// terminal's shell, so its output and any `sudo` prompt appear there.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn script_run(
    window: tauri::WebviewWindow,
    state: State<'_, AppState>,
    terminal_id: String,
    script_id: String,
    options: Vec<String>,
    args: Option<Vec<String>>,
    sudo: bool,
) -> AppResult<()> {
    require_main_window(&window)?;
    let script = scripts::resolve(
        &*state.db.conn()?,
        &script_id,
        &options,
        &args.unwrap_or_default(),
    )?;
    let connection_id = state.ssh.terminal_connection_id(&terminal_id)?;
    let remote_path = scripts::temp_path();
    state
        .ssh
        .create_remote_file(
            &connection_id,
            &remote_path,
            script.content.as_bytes(),
            0o600,
        )
        .await?;
    state
        .ssh
        .write(
            &terminal_id,
            scripts::command_line(&remote_path, &script.args, sudo).as_bytes(),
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

/// Run a script non-interactively on one saved connection ("Run on servers").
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
    args: Option<Vec<String>>,
    sudo: bool,
    overrides: Option<CredentialOverrides>,
    save_overrides: Option<bool>,
    run_id: Option<String>,
) -> AppResult<ExecOutput> {
    require_main_window(&window)?;
    // Registered first so "Stop" also interrupts connecting.
    let run = run_id
        .as_deref()
        .map(|id| state.ssh.register_exec(id))
        .transpose()?;
    let cancel = run.as_ref().map(|r| r.cancel_signal());
    let script = scripts::resolve(
        &*state.db.conn()?,
        &script_id,
        &options,
        &args.unwrap_or_default(),
    )?;
    let overrides = overrides.unwrap_or_default();
    let rec = repo::get(&*state.db.conn()?, &connection_id)?;
    let target = service::target_of(&rec)?;
    let known = service::known_hosts_for(&state.db, &rec)?;
    let vault = state.vault()?;
    let prompter = state.prompts.prompter(rec.name.clone());

    let connect = state.ssh.ensure_connected(
        &connection_id,
        &target,
        known,
        || service::credentials_for(&state.db, vault, &rec, &overrides),
        Some(&prompter),
    );
    let (live, fresh) = match cancel {
        Some(c) => tokio::select! {
            r = connect => r?,
            _ = c.notified() => return Err(AppError::new(ErrorCode::Cancelled, "Stopped")),
        },
        None => connect.await?,
    };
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
            &scripts::exec_command(&script.args, sudo),
            script.content.as_bytes(),
            EXEC_TIMEOUT,
            cancel,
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

/// Stop a running `script_exec` started with this `run_id` (no-op if it already ended).
#[tauri::command]
pub async fn script_exec_cancel(state: State<'_, AppState>, run_id: String) -> AppResult<bool> {
    state.ssh.cancel_exec(&run_id)
}
