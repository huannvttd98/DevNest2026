pub mod auth;
pub mod client;
pub mod manager;
pub mod options;
pub mod prompts;
pub mod terminal;

#[cfg(test)]
mod auth_tests;
#[cfg(test)]
mod integration_tests;

pub use manager::SshManager;
