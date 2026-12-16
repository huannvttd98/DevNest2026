//! End-to-end authentication tests against an in-process `russh` server that behaves like
//! sshd with `AuthenticationMethods publickey,keyboard-interactive` (key + one-time code),
//! PAM password + code over keyboard-interactive, and `publickey,password`.

use std::borrow::Cow;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use russh::keys::ssh_key::LineEnding;
use russh::keys::ssh_key::private::Ed25519Keypair;
use russh::keys::{HashAlg, PrivateKey};
use russh::server::{self, Auth, Response, VerifiedPublicKey};
use russh::{MethodKind, MethodSet};

use super::auth::{AuthPrompt, AuthPrompter};
use super::client::{self, Credentials, KeyMaterial, Target};
use super::options::SshOptions;
use crate::database::known_hosts::KnownHost;
use crate::error::ErrorCode;
use crate::secret::Secret;

const CODE: &str = "424242";
const PASSWORD: &str = "pam-pass";

#[derive(Clone, Copy)]
enum Policy {
    /// publickey (partial) → keyboard-interactive "Verification code:"
    KeyThenCode,
    /// keyboard-interactive only: "Password:" then "Verification code:" (PAM)
    PamPasswordThenCode,
    /// publickey (partial) → password
    KeyThenPassword,
    /// Only a user certificate signed by the CA (seed 3) is accepted, not the plain key.
    CertificateOnly,
}

fn keypair(seed: u8) -> PrivateKey {
    PrivateKey::from(Ed25519Keypair::from_seed(&[seed; 32]))
}

#[derive(Clone)]
struct Server {
    policy: Policy,
    client_key: russh::keys::PublicKey,
    /// keyboard-interactive round within the current attempt.
    round: Arc<Mutex<u8>>,
}

fn only(m: MethodKind) -> Option<MethodSet> {
    Some(MethodSet::from(&[m][..]))
}

fn prompt(text: &'static str) -> Auth {
    Auth::Partial {
        name: Cow::Borrowed(""),
        instructions: Cow::Borrowed(""),
        prompts: Cow::Owned(vec![(Cow::Borrowed(text), false)]),
    }
}

impl server::Handler for Server {
    type Error = russh::Error;

    async fn auth_password(&mut self, _user: &str, password: &str) -> Result<Auth, Self::Error> {
        Ok(match self.policy {
            Policy::KeyThenPassword if password == PASSWORD => Auth::Accept,
            Policy::KeyThenPassword => Auth::Reject {
                proceed_with_methods: only(MethodKind::Password),
                partial_success: false,
            },
            // sshd with `PasswordAuthentication no`.
            _ => Auth::Reject {
                proceed_with_methods: only(MethodKind::KeyboardInteractive),
                partial_success: false,
            },
        })
    }

    async fn auth_publickey(
        &mut self,
        _user: &str,
        key: VerifiedPublicKey<'_>,
    ) -> Result<Auth, Self::Error> {
        if key.public_key.key_data() != self.client_key.key_data() {
            return Ok(Auth::reject());
        }
        Ok(match self.policy {
            Policy::KeyThenCode => Auth::Reject {
                proceed_with_methods: only(MethodKind::KeyboardInteractive),
                partial_success: true,
            },
            Policy::KeyThenPassword => Auth::Reject {
                proceed_with_methods: only(MethodKind::Password),
                partial_success: true,
            },
            Policy::PamPasswordThenCode | Policy::CertificateOnly => Auth::reject(),
        })
    }

    async fn auth_openssh_certificate(
        &mut self,
        user: &str,
        certificate: &russh::keys::Certificate,
    ) -> Result<Auth, Self::Error> {
        let ca = keypair(3);
        let ok = matches!(self.policy, Policy::CertificateOnly)
            && certificate.signature_key() == ca.public_key().key_data()
            && certificate.valid_principals().iter().any(|p| p == user)
            && certificate.public_key() == self.client_key.key_data();
        Ok(if ok { Auth::Accept } else { Auth::reject() })
    }

    async fn auth_keyboard_interactive<'a>(
        &'a mut self,
        _user: &str,
        _submethods: &str,
        response: Option<Response<'a>>,
    ) -> Result<Auth, Self::Error> {
        let answers: Vec<String> = response
            .map(|r| {
                r.map(|b| String::from_utf8_lossy(&b).into_owned())
                    .collect()
            })
            .unwrap_or_default();
        let mut round = self.round.lock().unwrap();
        let fail = Auth::Reject {
            proceed_with_methods: only(MethodKind::KeyboardInteractive),
            partial_success: false,
        };
        let next = match (self.policy, *round) {
            (Policy::KeyThenCode, 0) => prompt("(root@test) Verification code: "),
            (Policy::KeyThenCode, _) if answers == [CODE] => Auth::Accept,
            (Policy::PamPasswordThenCode, 0) => prompt("Password: "),
            (Policy::PamPasswordThenCode, 1) if answers == [PASSWORD] => {
                prompt("Verification code: ")
            }
            (Policy::PamPasswordThenCode, 2) if answers == [CODE] => Auth::Accept,
            _ => fail,
        };
        *round = if matches!(next, Auth::Partial { .. }) {
            *round + 1
        } else {
            0
        };
        Ok(next)
    }
}

struct Env {
    target: Target,
    known: Vec<KnownHost>,
    client_key: PrivateKey,
}

async fn start(policy: Policy) -> Env {
    let host_key = keypair(1);
    let client_key = keypair(2);
    let config = Arc::new(server::Config {
        keys: vec![host_key.clone()],
        methods: MethodSet::from(
            &[
                MethodKind::Password,
                MethodKind::PublicKey,
                MethodKind::KeyboardInteractive,
            ][..],
        ),
        auth_rejection_time: Duration::ZERO,
        auth_rejection_time_initial: Some(Duration::ZERO),
        ..Default::default()
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let handler = Server {
        policy,
        client_key: client_key.public_key().clone(),
        round: Arc::new(Mutex::new(0)),
    };
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            let (config, handler) = (config.clone(), handler.clone());
            tokio::spawn(async move {
                if let Ok(session) = server::run_stream(config, stream, handler).await {
                    let _ = session.await;
                }
            });
        }
    });
    let pk = host_key.public_key();
    Env {
        target: Target {
            host: "127.0.0.1".into(),
            port,
            username: "root".into(),
            options: SshOptions::default(),
        },
        known: vec![KnownHost {
            host: "127.0.0.1".into(),
            port,
            key_type: pk.algorithm().as_str().to_string(),
            fingerprint: pk.fingerprint(HashAlg::Sha256).to_string(),
        }],
        client_key,
    }
}

fn key_creds(env: &Env) -> Credentials {
    Credentials::Key {
        key: KeyMaterial::Content(Secret::new(
            env.client_key
                .to_openssh(LineEnding::LF)
                .unwrap()
                .to_string(),
        )),
        passphrase: None,
    }
}

/// Answers every question with `answer` (`None` = cancel) and records the questions.
fn prompter(answer: Option<&'static str>) -> (AuthPrompter, Arc<Mutex<Vec<AuthPrompt>>>) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    let p: AuthPrompter = Arc::new(move |req: AuthPrompt| {
        let n = req.fields.len();
        log.lock().unwrap().push(req);
        Box::pin(async move { answer.map(|a| vec![Secret::new(a); n]) })
    });
    (p, seen)
}

#[tokio::test]
async fn key_then_one_time_code() {
    let env = start(Policy::KeyThenCode).await;
    let (p, seen) = prompter(Some(CODE));
    let c = client::connect(
        &env.target,
        &key_creds(&env),
        env.known.clone(),
        None,
        Some(&p),
    )
    .await
    .expect("key + code must log in");
    assert!(c.host_key.is_some());
    let seen = seen.lock().unwrap();
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0].fields[0].prompt, "(root@test) Verification code: ");
    assert!(!seen[0].fields[0].echo);
}

#[tokio::test]
async fn wrong_code_is_a_second_factor_failure() {
    let env = start(Policy::KeyThenCode).await;
    let (p, _) = prompter(Some("000000"));
    let err = client::connect(
        &env.target,
        &key_creds(&env),
        env.known.clone(),
        None,
        Some(&p),
    )
    .await
    .err()
    .unwrap();
    assert_eq!(err.code, ErrorCode::SshAuthFailed);
    assert_eq!(err.details.unwrap()["second_factor"], true);
}

#[tokio::test]
async fn cancelling_the_code_cancels_the_login() {
    let env = start(Policy::KeyThenCode).await;
    let (p, _) = prompter(None);
    let err = client::connect(
        &env.target,
        &key_creds(&env),
        env.known.clone(),
        None,
        Some(&p),
    )
    .await
    .err()
    .unwrap();
    assert_eq!(err.code, ErrorCode::Cancelled);
    assert_eq!(err.details.unwrap()["prompt"], true);
}

#[tokio::test]
async fn without_a_prompter_the_code_cannot_be_answered() {
    let env = start(Policy::KeyThenCode).await;
    let err = client::connect(&env.target, &key_creds(&env), env.known.clone(), None, None)
        .await
        .err()
        .unwrap();
    assert_eq!(err.code, ErrorCode::SshAuthFailed);
}

#[tokio::test]
async fn pam_password_is_answered_from_the_connection_and_code_is_asked() {
    let env = start(Policy::PamPasswordThenCode).await;
    let (p, seen) = prompter(Some(CODE));
    let creds = Credentials::Password(Secret::new(PASSWORD));
    client::connect(&env.target, &creds, env.known.clone(), None, Some(&p))
        .await
        .expect("password (via keyboard-interactive) + code must log in");
    let seen = seen.lock().unwrap();
    // Only the code reached the user; the password prompt was answered automatically.
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0].fields[0].prompt, "Verification code: ");
}

#[tokio::test]
async fn wrong_pam_password_is_a_password_failure_and_asks_nothing() {
    let env = start(Policy::PamPasswordThenCode).await;
    let (p, seen) = prompter(Some(CODE));
    let creds = Credentials::Password(Secret::new("wrong"));
    let err = client::connect(&env.target, &creds, env.known.clone(), None, Some(&p))
        .await
        .err()
        .unwrap();
    assert_eq!(err.code, ErrorCode::SshAuthFailed);
    // Not a second-factor failure: the UI may ask for the password again.
    assert!(err.details.is_none());
    assert!(seen.lock().unwrap().is_empty());
}

#[tokio::test]
async fn key_then_password_asks_for_the_password() {
    let env = start(Policy::KeyThenPassword).await;
    let (p, seen) = prompter(Some(PASSWORD));
    client::connect(
        &env.target,
        &key_creds(&env),
        env.known.clone(),
        None,
        Some(&p),
    )
    .await
    .expect("key + password must log in");
    let seen = seen.lock().unwrap();
    assert_eq!(seen.len(), 1);
    assert!(!seen[0].fields[0].echo);
}

#[tokio::test]
async fn a_key_the_server_rejects_is_not_turned_into_a_prompt() {
    let env = start(Policy::PamPasswordThenCode).await;
    let (p, seen) = prompter(Some(CODE));
    let err = client::connect(
        &env.target,
        &key_creds(&env),
        env.known.clone(),
        None,
        Some(&p),
    )
    .await
    .err()
    .unwrap();
    assert_eq!(err.code, ErrorCode::SshAuthFailed);
    assert!(err.message.contains("private key"));
    assert!(seen.lock().unwrap().is_empty());
}

#[tokio::test]
async fn certificate_next_to_the_key_file_is_used() {
    use russh::keys::ssh_key::certificate::{Builder, CertType};

    let env = start(Policy::CertificateOnly).await;
    let dir = tempfile::tempdir().unwrap();
    let key_path = dir.path().join("id_ed25519");
    let key_path_str = key_path.to_string_lossy().to_string();

    // Without a certificate the plain key is rejected.
    std::fs::write(
        &key_path,
        env.client_key
            .to_openssh(LineEnding::LF)
            .unwrap()
            .as_bytes(),
    )
    .unwrap();
    let creds = Credentials::Key {
        key: KeyMaterial::Path(key_path_str.clone()),
        passphrase: None,
    };
    let err = client::connect(&env.target, &creds, env.known.clone(), None, None)
        .await
        .err()
        .unwrap();
    assert_eq!(err.code, ErrorCode::SshAuthFailed);

    // `<key>-cert.pub`, signed by the CA the server trusts.
    let mut builder = Builder::new(
        [9u8; 16],
        env.client_key.public_key().key_data().clone(),
        0,
        u64::MAX,
    )
    .unwrap();
    builder.cert_type(CertType::User).unwrap();
    builder.key_id("devnest-test").unwrap();
    builder.valid_principal("root").unwrap();
    let cert = builder.sign(&keypair(3)).unwrap();
    std::fs::write(
        format!("{key_path_str}-cert.pub"),
        cert.to_openssh().unwrap(),
    )
    .unwrap();
    client::connect(&env.target, &creds, env.known.clone(), None, None)
        .await
        .expect("certificate login");
}
