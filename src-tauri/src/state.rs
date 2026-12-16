use std::path::PathBuf;

use crate::database::Db;
use crate::error::{AppError, AppResult};
use crate::ssh::SshManager;
use crate::ssh::prompts::AuthPrompts;
use crate::vault::Vault;

pub struct AppState {
    pub db: Db,
    vault: Result<Vault, AppError>,
    pub ssh: SshManager,
    /// Server questions waiting for the user (one-time codes, ...).
    pub prompts: AuthPrompts,
    pub data_dir: PathBuf,
    pub log_dir: PathBuf,
}

impl AppState {
    pub fn new(
        db: Db,
        vault: Result<Vault, AppError>,
        ssh: SshManager,
        prompts: AuthPrompts,
        data_dir: PathBuf,
        log_dir: PathBuf,
    ) -> Self {
        Self {
            db,
            vault,
            ssh,
            prompts,
            data_dir,
            log_dir,
        }
    }

    /// The vault, or the error that prevented opening it (OS keyring unavailable).
    pub fn vault(&self) -> AppResult<&Vault> {
        self.vault.as_ref().map_err(Clone::clone)
    }

    pub fn vault_status(&self) -> Result<crate::vault::VaultState, String> {
        self.vault
            .as_ref()
            .map(|v| v.state)
            .map_err(|e| e.message.clone())
    }
}
