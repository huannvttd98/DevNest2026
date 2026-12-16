//! Questions from the server during authentication (one-time codes, ...), routed to the UI.
//!
//! `connect` awaits the [`AuthPrompter`]; the UI receives an [`PromptEvent::Open`] event and
//! answers with the `ssh_auth_respond` command. When the connect attempt ends first
//! (cancelled, timed out, server closed) the request is dropped and a
//! [`PromptEvent::Closed`] event tells the UI to close its dialog.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use serde::Serialize;
use tokio::sync::oneshot;

use super::auth::{AuthPrompt, AuthPrompter};
use crate::secret::Secret;

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum PromptEvent {
    Open {
        request_id: String,
        /// Connection name shown in the dialog.
        label: String,
        #[serde(flatten)]
        prompt: AuthPrompt,
    },
    Closed {
        request_id: String,
    },
}

pub type PromptEmitter = Arc<dyn Fn(PromptEvent) + Send + Sync>;

type Answer = Option<Vec<Secret>>;

#[derive(Clone)]
pub struct AuthPrompts {
    inner: Arc<Inner>,
}

struct Inner {
    pending: Mutex<HashMap<String, oneshot::Sender<Answer>>>,
    emit: PromptEmitter,
}

/// Removes the request when the waiting side goes away, answered or not.
struct PendingGuard {
    prompts: AuthPrompts,
    id: String,
}

impl Drop for PendingGuard {
    fn drop(&mut self) {
        if let Ok(mut p) = self.prompts.inner.pending.lock() {
            p.remove(&self.id);
        }
        (self.prompts.inner.emit)(PromptEvent::Closed {
            request_id: self.id.clone(),
        });
    }
}

impl AuthPrompts {
    pub fn new(emit: PromptEmitter) -> Self {
        Self {
            inner: Arc::new(Inner {
                pending: Mutex::new(HashMap::new()),
                emit,
            }),
        }
    }

    /// A prompter for one connect attempt; `label` names the connection in the dialog.
    pub fn prompter(&self, label: impl Into<String>) -> AuthPrompter {
        let this = self.clone();
        let label = label.into();
        Arc::new(move |prompt| {
            let this = this.clone();
            let label = label.clone();
            Box::pin(async move { this.ask(label, prompt).await })
        })
    }

    async fn ask(&self, label: String, prompt: AuthPrompt) -> Answer {
        let id = crate::database::new_id();
        let (tx, rx) = oneshot::channel();
        self.inner.pending.lock().ok()?.insert(id.clone(), tx);
        let _guard = PendingGuard {
            prompts: self.clone(),
            id: id.clone(),
        };
        tracing::info!(host = %prompt.host, questions = prompt.fields.len(), "server asks for verification");
        (self.inner.emit)(PromptEvent::Open {
            request_id: id,
            label,
            prompt,
        });
        rx.await.ok().flatten()
    }

    /// Deliver the user's answers (`None` = cancelled). `false` if the request is gone.
    pub fn respond(&self, request_id: &str, answers: Answer) -> bool {
        let tx = match self.inner.pending.lock() {
            Ok(mut p) => p.remove(request_id),
            Err(_) => None,
        };
        tx.is_some_and(|tx| tx.send(answers).is_ok())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ssh::auth::PromptField;

    fn prompt() -> AuthPrompt {
        AuthPrompt {
            host: "h".into(),
            port: 22,
            username: "u".into(),
            name: String::new(),
            instructions: String::new(),
            fields: vec![PromptField {
                prompt: "Verification code: ".into(),
                echo: false,
            }],
        }
    }

    fn recorder() -> (AuthPrompts, Arc<Mutex<Vec<PromptEvent>>>) {
        let events = Arc::new(Mutex::new(Vec::new()));
        let sink = events.clone();
        let prompts = AuthPrompts::new(Arc::new(move |e| sink.lock().unwrap().push(e)));
        (prompts, events)
    }

    fn open_id(events: &Mutex<Vec<PromptEvent>>) -> Option<String> {
        events.lock().unwrap().iter().find_map(|e| match e {
            PromptEvent::Open { request_id, .. } => Some(request_id.clone()),
            _ => None,
        })
    }

    #[tokio::test]
    async fn answer_reaches_the_waiting_connect() {
        let (prompts, events) = recorder();
        let ask = prompts.prompter("srv");
        let waiting = tokio::spawn(ask(prompt()));
        let id = loop {
            if let Some(id) = open_id(&events) {
                break id;
            }
            tokio::task::yield_now().await;
        };
        assert!(prompts.respond(&id, Some(vec![Secret::new("123456")])));
        let answers = waiting.await.unwrap().unwrap();
        assert_eq!(answers[0].expose(), "123456");
        // Answered requests are gone, and the UI was told to close the dialog.
        assert!(!prompts.respond(&id, None));
        assert!(
            events
                .lock()
                .unwrap()
                .iter()
                .any(|e| matches!(e, PromptEvent::Closed { request_id } if *request_id == id))
        );
    }

    #[tokio::test]
    async fn dropped_connect_closes_the_dialog() {
        let (prompts, events) = recorder();
        let ask = prompts.prompter("srv");
        let fut = ask(prompt());
        // Poll once so the request is registered, then abandon it (e.g. "Stop").
        let _ = tokio::time::timeout(std::time::Duration::from_millis(10), fut).await;
        let id = open_id(&events).expect("request was opened");
        assert!(!prompts.respond(&id, Some(vec![])));
        assert!(matches!(
            events.lock().unwrap().last(),
            Some(PromptEvent::Closed { .. })
        ));
    }

    #[tokio::test]
    async fn cancel_is_none() {
        let (prompts, events) = recorder();
        let ask = prompts.prompter("srv");
        let waiting = tokio::spawn(ask(prompt()));
        let id = loop {
            if let Some(id) = open_id(&events) {
                break id;
            }
            tokio::task::yield_now().await;
        };
        assert!(prompts.respond(&id, None));
        assert!(waiting.await.unwrap().is_none());
    }
}
