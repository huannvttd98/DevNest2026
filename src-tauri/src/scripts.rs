//! Built-in scripts: shown read-only in the UI and run in the shell of a connected terminal.
//!
//! Scripts are compiled into the binary, and the UI can only pick a script id plus option
//! ids from this registry, so `script_run` never executes text coming from the webview.

use serde::Serialize;

use crate::error::{AppError, AppResult};

#[derive(Debug, Serialize)]
pub struct ScriptOption {
    pub id: &'static str,
    pub label: &'static str,
    pub description: &'static str,
    /// Command-line argument passed to the script when the option is enabled.
    #[serde(skip)]
    pub arg: &'static str,
}

#[derive(Debug, Serialize)]
pub struct Script {
    pub id: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    pub file_name: &'static str,
    pub language: &'static str,
    /// The script needs root to read the server configuration (UI suggests `sudo`).
    pub needs_root: bool,
    pub options: &'static [ScriptOption],
    /// Columns of the `|`-separated rows the script prints when `DEVNEST_OUTPUT=rows`
    /// (used to merge results of "Run on servers"). Empty: show raw output instead.
    pub columns: &'static [&'static str],
    pub content: &'static str,
}

pub static SCRIPTS: &[Script] = &[Script {
    id: "php-exec-audit",
    name: "PHP execution audit",
    description: "Checks every Nginx / Apache vhost: only index.php may be executed \
                  (Laravel public/, CakePHP webroot/). Read-only by default.",
    file_name: "php-exec-audit.sh",
    language: "bash",
    needs_root: true,
    options: &[ScriptOption {
        id: "live",
        label: "Live test",
        description: "Create a temporary devnest-<random>.php in each document root, request it \
                      via 127.0.0.1, then delete it immediately.",
        arg: "1",
    }],
    columns: &[
        "Hostname",
        "Web",
        "Host",
        "Root",
        "Framework",
        "Config",
        "Live test",
    ],
    content: include_str!("../scripts/php-exec-audit.sh"),
}];

pub fn find(id: &str) -> AppResult<&'static Script> {
    SCRIPTS
        .iter()
        .find(|s| s.id == id)
        .ok_or_else(|| AppError::not_found("Script"))
}

/// Arguments for the enabled options, in the order the script declares them.
pub fn args_for(script: &Script, option_ids: &[String]) -> AppResult<Vec<&'static str>> {
    if let Some(unknown) = option_ids
        .iter()
        .find(|id| !script.options.iter().any(|o| o.id == id.as_str()))
    {
        return Err(AppError::validation(format!(
            "Unknown option \"{unknown}\" for script {}",
            script.id
        )));
    }
    Ok(script
        .options
        .iter()
        .filter(|o| option_ids.iter().any(|id| id == o.id))
        .map(|o| o.arg)
        .collect())
}

/// Script text with LF line endings (bash fails on `\r`).
pub fn normalized_content(script: &Script) -> String {
    script.content.replace("\r\n", "\n")
}

/// Unique, hidden path for the uploaded copy of a script.
pub fn temp_path() -> String {
    format!("/tmp/.devnest-{}.sh", uuid::Uuid::now_v7().simple())
}

/// Line typed into the interactive shell to run an uploaded script.
///
/// * `Ctrl+U` first clears anything already typed at the prompt.
/// * The leading space keeps the line out of the shell history (`HISTCONTROL=ignorespace`).
/// * The file is opened on fd 3 and deleted *before* the script starts, so it never
///   lingers in /tmp even if the run is interrupted; stdin stays the terminal, so
///   interactive prompts in the script keep working.
pub fn command_line(remote_path: &str, args: &[&str], sudo: bool) -> String {
    let mut line = String::from("\x15 ");
    if sudo {
        line.push_str("sudo ");
    }
    line.push_str(r#"bash -c 'exec 3<"$0" && rm -f -- "$0" && exec bash /dev/fd/3 "$@"' "#);
    line.push_str(&shell_quote(remote_path));
    for arg in args {
        line.push(' ');
        line.push_str(&shell_quote(arg));
    }
    line.push('\r');
    line
}

/// Remote command for a non-interactive run: the script is sent on stdin.
/// `sudo -n` never prompts (fails fast when a password would be required).
pub fn exec_command(args: &[&str], sudo: bool) -> String {
    let mut cmd = String::new();
    if sudo {
        cmd.push_str("sudo -n ");
    }
    cmd.push_str("env DEVNEST_OUTPUT=rows bash -s --");
    for arg in args {
        cmd.push(' ');
        cmd.push_str(&shell_quote(arg));
    }
    cmd
}

fn shell_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', r#"'\''"#))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_ids_are_unique_and_content_is_embedded() {
        for (i, s) in SCRIPTS.iter().enumerate() {
            assert!(!s.content.trim().is_empty(), "{} is empty", s.id);
            assert!(SCRIPTS[i + 1..].iter().all(|o| o.id != s.id));
        }
        assert!(find("php-exec-audit").is_ok());
        assert!(find("nope").is_err());
    }

    #[test]
    fn options_map_to_declared_args_only() {
        let s = find("php-exec-audit").unwrap();
        assert_eq!(args_for(s, &[]).unwrap(), Vec::<&str>::new());
        assert_eq!(args_for(s, &["live".into()]).unwrap(), vec!["1"]);
        assert!(args_for(s, &["rm -rf /".into()]).is_err());
    }

    #[test]
    fn builds_command_line() {
        assert_eq!(
            command_line("/tmp/.devnest-x.sh", &["1"], true),
            "\x15 sudo bash -c 'exec 3<\"$0\" && rm -f -- \"$0\" && exec bash /dev/fd/3 \"$@\"' '/tmp/.devnest-x.sh' '1'\r"
        );
        assert!(command_line("/tmp/a.sh", &[], false).starts_with("\x15 bash -c "));
        assert_eq!(shell_quote("it's"), r#"'it'\''s'"#);
    }

    #[test]
    fn builds_exec_command() {
        assert_eq!(
            exec_command(&["1"], true),
            "sudo -n env DEVNEST_OUTPUT=rows bash -s -- '1'"
        );
        assert_eq!(
            exec_command(&[], false),
            "env DEVNEST_OUTPUT=rows bash -s --"
        );
    }

    #[test]
    fn normalizes_crlf() {
        let s = Script {
            content: "a\r\nb\n",
            ..*find("php-exec-audit").unwrap()
        };
        assert_eq!(normalized_content(&s), "a\nb\n");
    }
}
