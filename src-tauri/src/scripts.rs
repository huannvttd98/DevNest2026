//! Scripts shown in the Scripts view and run in a terminal or on many servers.
//!
//! * Built-in scripts are compiled into the binary (read-only); the UI picks one by id
//!   plus option ids from this registry.
//! * User scripts are created in the app and stored in SQLite (`database::scripts`);
//!   they accept free-form arguments instead of options.

use rusqlite::Connection;
use serde::Serialize;

use crate::database::scripts::{self as repo, UserScript};
use crate::error::{AppError, AppResult};

const MAX_ARGS: usize = 50;
const MAX_ARG_CHARS: usize = 1000;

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

pub static SCRIPTS: &[Script] = &[
    Script {
        id: "php-exec-audit",
        name: "PHP execution – check",
        description: "Checks every Nginx / Apache vhost: is only index.php executable \
                  (Laravel public/, CakePHP webroot/)? Read-only by default.",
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
    },
    Script {
        id: "php-exec-fix",
        name: "PHP execution – fix (Apache)",
        description: "Adds one server-wide Apache rule: only index.php in public/ or webroot/ \
                  may be executed. Preview by default; Apply / Rollback run configtest \
                  (reverted automatically on failure) and reload Apache.",
        file_name: "php-exec-fix.sh",
        language: "bash",
        needs_root: true,
        options: &[
            ScriptOption {
                id: "apply",
                label: "Apply",
                description: "Write the rule, run configtest (reverted automatically if it fails) \
                          and reload Apache.",
                arg: "apply",
            },
            ScriptOption {
                id: "rollback",
                label: "Rollback",
                description: "Remove the rule added by DevNest, run configtest and reload Apache.",
                arg: "rollback",
            },
        ],
        columns: &[
            "Hostname",
            "Web",
            "Document root / config",
            "Covered",
            "Other PHP files",
            "Result",
        ],
        content: include_str!("../scripts/php-exec-fix.sh"),
    },
];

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

#[derive(Debug, Serialize)]
pub struct OptionInfo {
    pub id: String,
    pub label: String,
    pub description: String,
}

/// A built-in or user script as listed in the UI.
#[derive(Debug, Serialize)]
pub struct ScriptInfo {
    pub id: String,
    pub builtin: bool,
    pub name: String,
    pub description: String,
    pub file_name: String,
    pub language: String,
    pub needs_root: bool,
    pub options: Vec<OptionInfo>,
    pub columns: Vec<String>,
    pub content: String,
    pub updated_at: Option<String>,
}

impl From<&Script> for ScriptInfo {
    fn from(s: &Script) -> Self {
        Self {
            id: s.id.into(),
            builtin: true,
            name: s.name.into(),
            description: s.description.into(),
            file_name: s.file_name.into(),
            language: s.language.into(),
            needs_root: s.needs_root,
            options: s
                .options
                .iter()
                .map(|o| OptionInfo {
                    id: o.id.into(),
                    label: o.label.into(),
                    description: o.description.into(),
                })
                .collect(),
            columns: s.columns.iter().map(|c| c.to_string()).collect(),
            content: s.content.into(),
            updated_at: None,
        }
    }
}

/// `"Disk usage!"` -> `"disk-usage.sh"`.
fn file_name_for(name: &str) -> String {
    let slug = name
        .to_lowercase()
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join("-");
    format!("{}.sh", if slug.is_empty() { "script" } else { &slug })
}

impl From<UserScript> for ScriptInfo {
    fn from(s: UserScript) -> Self {
        Self {
            file_name: file_name_for(&s.name),
            id: s.id,
            builtin: false,
            name: s.name,
            description: s.description,
            language: "bash".into(),
            needs_root: s.needs_root,
            options: Vec::new(),
            columns: s.columns,
            content: s.content,
            updated_at: Some(s.updated_at),
        }
    }
}

/// Built-in scripts first, then the user's scripts.
pub fn list_all(conn: &Connection) -> AppResult<Vec<ScriptInfo>> {
    let mut all: Vec<ScriptInfo> = SCRIPTS.iter().map(ScriptInfo::from).collect();
    all.extend(repo::list(conn)?.into_iter().map(ScriptInfo::from));
    Ok(all)
}

/// What to send to the server for one run.
#[derive(Debug)]
pub struct Runnable {
    pub id: String,
    pub content: String,
    pub args: Vec<String>,
}

/// Resolve a script id (built-in or user) with the chosen options / arguments.
pub fn resolve(
    conn: &Connection,
    id: &str,
    option_ids: &[String],
    args: &[String],
) -> AppResult<Runnable> {
    if let Ok(script) = find(id) {
        if !args.is_empty() {
            return Err(AppError::validation(
                "Built-in scripts take options, not free arguments",
            ));
        }
        return Ok(Runnable {
            id: script.id.into(),
            content: normalized_content(script),
            args: args_for(script, option_ids)?
                .into_iter()
                .map(String::from)
                .collect(),
        });
    }
    let script = repo::get(conn, id)?;
    if !option_ids.is_empty() {
        return Err(AppError::validation("User scripts have no options"));
    }
    if args.len() > MAX_ARGS
        || args
            .iter()
            .any(|a| a.contains('\0') || a.chars().count() > MAX_ARG_CHARS)
    {
        return Err(AppError::validation("Invalid script arguments"));
    }
    Ok(Runnable {
        id: script.id,
        content: script.content.replace("\r\n", "\n"),
        args: args.to_vec(),
    })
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
pub fn command_line<S: AsRef<str>>(remote_path: &str, args: &[S], sudo: bool) -> String {
    let mut line = String::from("\x15 ");
    if sudo {
        line.push_str("sudo ");
    }
    line.push_str(r#"bash -c 'exec 3<"$0" && rm -f -- "$0" && exec bash /dev/fd/3 "$@"' "#);
    line.push_str(&shell_quote(remote_path));
    for arg in args {
        line.push(' ');
        line.push_str(&shell_quote(arg.as_ref()));
    }
    line.push('\r');
    line
}

/// Remote command for a non-interactive run: the script is sent on stdin.
/// `sudo -n` never prompts (fails fast when a password would be required).
pub fn exec_command<S: AsRef<str>>(args: &[S], sudo: bool) -> String {
    let mut cmd = String::new();
    if sudo {
        cmd.push_str("sudo -n ");
    }
    cmd.push_str("env DEVNEST_OUTPUT=rows bash -s --");
    for arg in args {
        cmd.push(' ');
        cmd.push_str(&shell_quote(arg.as_ref()));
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
        assert!(command_line::<&str>("/tmp/a.sh", &[], false).starts_with("\x15 bash -c "));
        assert_eq!(shell_quote("it's"), r#"'it'\''s'"#);
    }

    #[test]
    fn builds_exec_command() {
        assert_eq!(
            exec_command(&["1"], true),
            "sudo -n env DEVNEST_OUTPUT=rows bash -s -- '1'"
        );
        assert_eq!(
            exec_command::<&str>(&[], false),
            "env DEVNEST_OUTPUT=rows bash -s --"
        );
    }

    #[test]
    fn resolves_builtin_and_user_scripts() {
        let db = crate::database::Db::open_in_memory().unwrap();
        let conn = db.conn().unwrap();
        let r = resolve(&conn, "php-exec-audit", &["live".into()], &[]).unwrap();
        assert_eq!(r.args, vec!["1"]);
        assert!(resolve(&conn, "php-exec-audit", &[], &["x".into()]).is_err());

        let u = repo::create(
            &conn,
            &repo::SaveScriptInput {
                name: "Disk usage!".into(),
                description: String::new(),
                content: "df -h \"$1\"\r\n".into(),
                needs_root: false,
                columns: vec![],
            },
        )
        .unwrap();
        let r = resolve(&conn, &u.id, &[], &["/data".into()]).unwrap();
        assert_eq!(r.content, "df -h \"$1\"\n");
        assert_eq!(r.args, vec!["/data"]);
        assert!(resolve(&conn, &u.id, &["live".into()], &[]).is_err());
        assert!(resolve(&conn, "missing", &[], &[]).is_err());

        let all = list_all(&conn).unwrap();
        assert!(all[0].builtin);
        let mine = all.iter().find(|s| s.id == u.id).unwrap();
        assert_eq!(mine.file_name, "disk-usage.sh");
        assert!(!mine.builtin);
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
