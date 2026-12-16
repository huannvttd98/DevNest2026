//! SSH user authentication (RFC 4252) on an already established transport.
//!
//! 1. The connection's own method: password, private key (with its OpenSSH certificate
//!    `<key>-cert.pub` when one sits next to the key file) or the keys of an SSH agent.
//! 2. Whatever the server still requires afterwards, e.g. `AuthenticationMethods
//!    publickey,keyboard-interactive` (key + one-time code) or a password that is only
//!    accepted through `keyboard-interactive` (PAM). Questions the stored credentials
//!    cannot answer are asked through an [`AuthPrompter`] while the session waits.
//!
//! Not supported: `hostbased` and `gssapi-with-mic` (Kerberos).

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use russh::client::{AuthResult, Handle, KeyboardInteractiveAuthResponse};
use russh::keys::agent::AgentIdentity;
use russh::keys::agent::client::AgentClient;
use russh::keys::{Algorithm, Certificate, HashAlg, PrivateKey, PrivateKeyWithHashAlg};
use russh::{MethodKind, MethodSet};
use serde::Serialize;
use serde_json::json;

use super::client::{CONNECT_TIMEOUT, ClientHandler, Credentials, KeyMaterial, Target};
use crate::error::{AppError, AppResult, ErrorCode};
use crate::secret::Secret;

/// How long the user may take to answer a prompt (sshd's `LoginGraceTime` is usually 120 s,
/// the server may close the connection earlier).
const PROMPT_TIMEOUT: Duration = Duration::from_secs(300);
/// After an answer the server may wait for something else (e.g. a push notification on
/// the phone), so this is longer than a network round trip.
const VERIFY_TIMEOUT: Duration = Duration::from_secs(120);
/// Rounds of keyboard-interactive questions in one attempt.
const MAX_ROUNDS: usize = 8;
/// Methods tried after the first one (key → code → password ...).
const MAX_STEPS: usize = 4;
/// Like OpenSSH: offering more keys than this trips the server's `MaxAuthTries` (6).
const MAX_AGENT_KEYS: usize = 5;

/// A question from the server, shown to the user.
#[derive(Debug, Clone, Serialize)]
pub struct AuthPrompt {
    pub host: String,
    pub port: u16,
    pub username: String,
    /// Title chosen by the server (often empty).
    pub name: String,
    /// Free text from the server, e.g. "Approve the push on your phone".
    pub instructions: String,
    pub fields: Vec<PromptField>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PromptField {
    pub prompt: String,
    /// `false` for secrets (codes, passwords): the input must be masked.
    pub echo: bool,
}

/// Answers in the order of `fields`, or `None` when the user cancelled.
pub type PromptFuture = Pin<Box<dyn Future<Output = Option<Vec<Secret>>> + Send>>;
pub type AuthPrompter = Arc<dyn Fn(AuthPrompt) -> PromptFuture + Send + Sync>;

/// The private key decoded by `client::connect` (so passphrase errors come first).
pub struct DecodedKey {
    pub key: Arc<PrivateKey>,
    pub cert: Option<Certificate>,
}

/// Authenticate `handle` or fail with a user-facing error.
pub async fn authenticate(
    handle: &mut Handle<ClientHandler>,
    target: &Target,
    creds: &Credentials,
    key: Option<DecodedKey>,
    prompter: Option<&AuthPrompter>,
) -> AppResult<()> {
    let mut auth = Auth {
        handle,
        target,
        prompter,
        password: match creds {
            Credentials::Password(p) => Some(p),
            _ => None,
        },
        kbd_password_sent: false,
        asked_user: false,
    };

    let mut result = match (creds, key) {
        (Credentials::Password(p), _) => auth.password(p).await?,
        (Credentials::Key { .. }, Some(key)) => auth.private_key(key).await?,
        (Credentials::Key { .. }, None) => unreachable!("key decoded by the caller"),
        (Credentials::Agent, _) => auth.agent().await?,
    };

    let mut tried_kbd = false;
    let mut tried_password = matches!(creds, Credentials::Password(_));
    for _ in 0..MAX_STEPS {
        let AuthResult::Failure {
            remaining_methods,
            partial_success,
        } = &result
        else {
            return Ok(());
        };
        let offers = |m: MethodKind| remaining_methods.contains(&m);
        tracing::debug!(
            host = %target.host,
            partial_success,
            remaining = ?remaining_methods.iter().map(<&str>::from).collect::<Vec<_>>(),
            "further authentication"
        );
        // Keyboard-interactive is the second factor (`partial_success`), or how the server
        // takes the password (PAM with `PasswordAuthentication no`). Not as a fallback for a
        // rejected key: that would silently turn a key connection into a password prompt.
        if offers(MethodKind::KeyboardInteractive)
            && !tried_kbd
            && (*partial_success || auth.password.is_some())
        {
            tried_kbd = true;
            result = auth.keyboard_interactive().await?;
        } else if offers(MethodKind::Password) && *partial_success && !tried_password {
            tried_password = true;
            result = auth.second_password().await?;
        } else {
            break;
        }
    }

    match result {
        AuthResult::Success => Ok(()),
        AuthResult::Failure {
            remaining_methods,
            partial_success,
        } => Err(auth.failure(creds, &remaining_methods, partial_success)),
    }
}

struct Auth<'a> {
    handle: &'a mut Handle<ClientHandler>,
    target: &'a Target,
    prompter: Option<&'a AuthPrompter>,
    /// The connection's password, used to answer a `Password:` prompt once.
    password: Option<&'a Secret>,
    /// The password was already given to a keyboard-interactive `Password:` question.
    kbd_password_sent: bool,
    /// The user answered a question: a failure is a rejected code, not a wrong password.
    asked_user: bool,
}

/// One network step, bounded by `limit`.
async fn net<T>(
    target: &Target,
    limit: Duration,
    fut: impl Future<Output = Result<T, russh::Error>>,
) -> AppResult<T> {
    match tokio::time::timeout(limit, fut).await {
        Ok(r) => r.map_err(|e| super::client::map_russh_error(e, target)),
        Err(_) => Err(AppError::new(
            ErrorCode::SshTimeout,
            format!(
                "Authentication on {}:{} timed out",
                target.host, target.port
            ),
        )),
    }
}

impl Auth<'_> {
    fn user(&self) -> String {
        self.target.username.clone()
    }

    async fn password(&mut self, p: &Secret) -> AppResult<AuthResult> {
        let user = self.user();
        let pw = p.expose().to_string();
        net(
            self.target,
            CONNECT_TIMEOUT,
            self.handle.authenticate_password(user, pw),
        )
        .await
    }

    async fn rsa_hash(&self, algorithm: Algorithm) -> AppResult<Option<HashAlg>> {
        if !matches!(algorithm, Algorithm::Rsa { .. }) {
            return Ok(None);
        }
        Ok(net(
            self.target,
            CONNECT_TIMEOUT,
            self.handle.best_supported_rsa_hash(),
        )
        .await?
        .flatten())
    }

    async fn private_key(&mut self, decoded: DecodedKey) -> AppResult<AuthResult> {
        let user = self.user();
        // OpenSSH order: the certificate first, then the plain key.
        if let Some(cert) = decoded.cert {
            let r = net(
                self.target,
                CONNECT_TIMEOUT,
                self.handle
                    .authenticate_openssh_cert(user.clone(), decoded.key.clone(), cert),
            )
            .await?;
            if accepted(&r) {
                return Ok(r);
            }
            tracing::info!(host = %self.target.host, "certificate rejected, trying the plain key");
        }
        let hash = self.rsa_hash(decoded.key.algorithm()).await?;
        net(
            self.target,
            CONNECT_TIMEOUT,
            self.handle
                .authenticate_publickey(user, PrivateKeyWithHashAlg::new(decoded.key, hash)),
        )
        .await
    }

    async fn agent(&mut self) -> AppResult<AuthResult> {
        let mut agent = connect_agent().await?;
        let identities = tokio::time::timeout(CONNECT_TIMEOUT, agent.request_identities())
            .await
            .map_err(|_| agent_error("the SSH agent did not answer"))?
            .map_err(|e| agent_error(&format!("cannot list the agent's keys: {e}")))?;
        if identities.is_empty() {
            return Err(AppError::new(
                ErrorCode::SshAuthFailed,
                "The SSH agent has no keys. Add one (ssh-add, or load it in Pageant) and try again.",
            ));
        }

        let mut last = AuthResult::Failure {
            remaining_methods: MethodSet::empty(),
            partial_success: false,
        };
        for identity in identities.into_iter().take(MAX_AGENT_KEYS) {
            let user = self.user();
            let attempt = match identity {
                AgentIdentity::PublicKey { key, .. } => {
                    let hash = self.rsa_hash(key.algorithm()).await?;
                    tokio::time::timeout(
                        // The agent may ask for confirmation or a hardware touch.
                        VERIFY_TIMEOUT,
                        self.handle
                            .authenticate_publickey_with(user, key, hash, &mut agent),
                    )
                    .await
                }
                AgentIdentity::Certificate { certificate, .. } => {
                    let hash = self.rsa_hash(certificate.algorithm()).await?;
                    tokio::time::timeout(
                        VERIFY_TIMEOUT,
                        self.handle.authenticate_certificate_with(
                            user,
                            certificate,
                            hash,
                            &mut agent,
                        ),
                    )
                    .await
                }
            };
            match attempt {
                Err(_) => return Err(agent_error("the SSH agent did not sign in time")),
                Ok(Err(_)) if self.handle.is_closed() => {
                    return Err(agent_error(
                        "the connection closed while using the SSH agent",
                    ));
                }
                // The agent refused this key (locked, confirmation declined): try the next.
                Ok(Err(e)) => {
                    tracing::info!(error = %e, "agent could not sign with a key");
                }
                Ok(Ok(r)) if accepted(&r) => return Ok(r),
                Ok(Ok(r)) => last = r,
            }
        }
        Ok(last)
    }

    async fn ask(
        &mut self,
        name: String,
        instructions: String,
        fields: Vec<PromptField>,
    ) -> AppResult<Vec<String>> {
        let Some(prompter) = self.prompter else {
            return Err(AppError::new(
                ErrorCode::SshAuthFailed,
                "The server asks for additional verification (e.g. a one-time code), which cannot be answered here",
            )
            .with_details(json!({ "second_factor": true })));
        };
        let expected = fields.len();
        let request = AuthPrompt {
            host: self.target.host.clone(),
            port: self.target.port,
            username: self.target.username.clone(),
            name,
            instructions,
            fields,
        };
        let answers = tokio::time::timeout(PROMPT_TIMEOUT, prompter(request))
            .await
            .map_err(|_| {
                AppError::new(
                    ErrorCode::SshTimeout,
                    "No answer to the server's question in time",
                )
            })?
            .ok_or_else(|| {
                AppError::new(ErrorCode::Cancelled, "Verification cancelled")
                    .with_details(json!({ "prompt": true }))
            })?;
        if answers.len() != expected {
            return Err(AppError::validation("Every question must be answered"));
        }
        self.asked_user = true;
        Ok(answers.iter().map(|a| a.expose().to_string()).collect())
    }

    async fn keyboard_interactive(&mut self) -> AppResult<AuthResult> {
        let user = self.user();
        let mut reply = net(
            self.target,
            CONNECT_TIMEOUT,
            self.handle
                .authenticate_keyboard_interactive_start(user, None),
        )
        .await?;
        for _ in 0..MAX_ROUNDS {
            let (name, instructions, prompts) = match reply {
                KeyboardInteractiveAuthResponse::Success => return Ok(AuthResult::Success),
                KeyboardInteractiveAuthResponse::Failure {
                    remaining_methods,
                    partial_success,
                } => {
                    return Ok(AuthResult::Failure {
                        remaining_methods,
                        partial_success,
                    });
                }
                KeyboardInteractiveAuthResponse::InfoRequest {
                    name,
                    instructions,
                    prompts,
                } => (name, instructions, prompts),
            };
            let fields: Vec<PromptField> = prompts
                .into_iter()
                .map(|p| PromptField {
                    prompt: p.prompt,
                    echo: p.echo,
                })
                .collect();

            let answers = if fields.is_empty() {
                // Informational round (OpenSSH sends one at the end): just acknowledge.
                Vec::new()
            } else if is_password_prompt(&fields) && self.password.is_some() {
                if self.kbd_password_sent {
                    // Asked again: the stored / typed password was wrong.
                    return Err(self.password_rejected());
                }
                self.kbd_password_sent = true;
                vec![
                    self.password
                        .map(|p| p.expose().to_string())
                        .unwrap_or_default(),
                ]
            } else {
                self.ask(name, instructions, fields).await?
            };
            reply = net(
                self.target,
                VERIFY_TIMEOUT,
                self.handle
                    .authenticate_keyboard_interactive_respond(answers),
            )
            .await
            .map_err(|e| self.closed_during_verification(e))?;
        }
        Err(AppError::new(
            ErrorCode::SshAuthFailed,
            "The server kept asking questions; authentication aborted",
        ))
    }

    /// `AuthenticationMethods publickey,password`: the server wants a password as well.
    async fn second_password(&mut self) -> AppResult<AuthResult> {
        let answers = self
            .ask(
                String::new(),
                "The server also requires the account password.".into(),
                vec![PromptField {
                    prompt: "Password:".into(),
                    echo: false,
                }],
            )
            .await?;
        let user = self.user();
        let pw = answers.into_iter().next().unwrap_or_default();
        net(
            self.target,
            CONNECT_TIMEOUT,
            self.handle.authenticate_password(user, pw),
        )
        .await
    }

    fn closed_during_verification(&self, e: AppError) -> AppError {
        if e.code == ErrorCode::SshDisconnected {
            AppError::new(
                ErrorCode::SshAuthFailed,
                "The server closed the connection during verification (the code may have expired or the login took too long). Try again.",
            )
            .with_details(json!({ "second_factor": true }))
        } else {
            e
        }
    }

    fn password_rejected(&self) -> AppError {
        AppError::new(
            ErrorCode::SshAuthFailed,
            format!(
                "Authentication failed for user '{}' (password)",
                self.target.username
            ),
        )
    }

    fn failure(&self, creds: &Credentials, remaining: &MethodSet, partial: bool) -> AppError {
        let allowed: Vec<&str> = remaining.iter().map(<&str>::from).collect();
        if self.asked_user {
            return AppError::new(
                ErrorCode::SshAuthFailed,
                format!(
                    "Verification failed for user '{}' – the answer was rejected or the code has expired",
                    self.target.username
                ),
            )
            .with_details(json!({ "second_factor": true }));
        }
        if partial {
            // First step accepted, but the next one is a method DevNest cannot do.
            return AppError::new(
                ErrorCode::SshAuthFailed,
                format!(
                    "The server requires another authentication step that DevNest does not support ({})",
                    allowed.join(", ")
                ),
            )
            .with_details(json!({ "second_factor": true }));
        }
        let what = match creds {
            Credentials::Password(_) => "password",
            Credentials::Key { .. } => "private key",
            Credentials::Agent => "SSH agent keys",
        };
        let hint = if allowed.is_empty() {
            String::new()
        } else {
            format!(". The server accepts: {}", allowed.join(", "))
        };
        AppError::new(
            ErrorCode::SshAuthFailed,
            format!(
                "Authentication failed for user '{}' ({what}){hint}",
                self.target.username
            ),
        )
    }
}

fn accepted(r: &AuthResult) -> bool {
    match r {
        AuthResult::Success => true,
        AuthResult::Failure {
            partial_success, ..
        } => *partial_success,
    }
}

/// A single masked question that asks for a password (PAM: "Password: ",
/// "(user@host) Password: ", localized variants).
pub fn is_password_prompt(fields: &[PromptField]) -> bool {
    let [field] = fields else { return false };
    if field.echo {
        return false;
    }
    let p = field.prompt.to_lowercase();
    [
        "password",
        "passwort",
        "mot de passe",
        "contraseña",
        "mật khẩu",
        "パスワード",
        "密码",
    ]
    .iter()
    .any(|w| p.contains(w))
}

fn agent_error(message: &str) -> AppError {
    AppError::new(ErrorCode::SshAuthFailed, format!("SSH agent: {message}"))
}

type DynAgent = AgentClient<Box<dyn russh::keys::agent::client::AgentStream + Send + Unpin>>;

/// Windows: `SSH_AUTH_SOCK` (if it names a pipe), the OpenSSH agent service, then Pageant.
/// macOS / Linux: `SSH_AUTH_SOCK`.
async fn connect_agent() -> AppResult<DynAgent> {
    #[cfg(windows)]
    {
        const OPENSSH_PIPE: &str = r"\\.\pipe\openssh-ssh-agent";
        let mut pipes = Vec::new();
        if let Ok(sock) = std::env::var("SSH_AUTH_SOCK")
            && sock.starts_with(r"\\.\pipe\")
        {
            pipes.push(sock);
        }
        pipes.push(OPENSSH_PIPE.to_string());
        for pipe in pipes {
            if let Ok(a) = AgentClient::connect_named_pipe(&pipe).await {
                return Ok(a.dynamic());
            }
        }
        match AgentClient::connect_pageant().await {
            Ok(a) => Ok(a.dynamic()),
            Err(_) => Err(agent_error(
                "no running agent found. Start the \"OpenSSH Authentication Agent\" service (or Pageant) and add your key.",
            )),
        }
    }
    #[cfg(unix)]
    {
        match AgentClient::connect_env().await {
            Ok(a) => Ok(a.dynamic()),
            Err(russh::keys::Error::EnvVar(_)) => Err(agent_error(
                "SSH_AUTH_SOCK is not set – no agent is available to DevNest",
            )),
            Err(e) => Err(agent_error(&format!("cannot connect: {e}"))),
        }
    }
}

/// `<key path>-cert.pub` next to a key file, like OpenSSH.
pub fn certificate_for(material: &KeyMaterial) -> Option<Certificate> {
    let KeyMaterial::Path(path) = material else {
        return None;
    };
    let cert_path = super::client::expand_home(&format!("{path}-cert.pub"));
    let text = std::fs::read_to_string(&cert_path).ok()?;
    match Certificate::from_openssh(text.trim()) {
        Ok(c) => Some(c),
        Err(e) => {
            tracing::warn!(error = %e, "ignoring unreadable SSH certificate");
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn field(prompt: &str, echo: bool) -> PromptField {
        PromptField {
            prompt: prompt.into(),
            echo,
        }
    }

    #[test]
    fn recognises_password_prompts() {
        assert!(is_password_prompt(&[field("Password: ", false)]));
        assert!(is_password_prompt(&[field("(root@host) Password:", false)]));
        assert!(is_password_prompt(&[field("パスワード:", false)]));
        assert!(!is_password_prompt(&[field("Verification code: ", false)]));
        assert!(!is_password_prompt(&[field("Password: ", true)]));
        assert!(!is_password_prompt(&[
            field("Password: ", false),
            field("Code: ", false)
        ]));
        assert!(!is_password_prompt(&[]));
    }

    #[test]
    fn partial_success_counts_as_accepted() {
        assert!(accepted(&AuthResult::Success));
        assert!(accepted(&AuthResult::Failure {
            remaining_methods: MethodSet::empty(),
            partial_success: true
        }));
        assert!(!accepted(&AuthResult::Failure {
            remaining_methods: MethodSet::empty(),
            partial_success: false
        }));
    }
}
