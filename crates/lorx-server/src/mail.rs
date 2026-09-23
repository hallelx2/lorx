//! Outgoing email. Step 1a adds the Resend sender for production; the log sender is the
//! self-hosting default until a provider is configured, and tests capture mail in memory.

use std::sync::{Arc, Mutex};

use async_trait::async_trait;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Email {
    pub to: String,
    pub subject: String,
    pub text: String,
    pub html: Option<String>,
}

#[async_trait]
pub trait Mailer: Send + Sync {
    async fn send(&self, email: Email) -> anyhow::Result<()>;
}

/// Writes mail to the log instead of sending it.
pub struct LogMailer;

#[async_trait]
impl Mailer for LogMailer {
    async fn send(&self, email: Email) -> anyhow::Result<()> {
        tracing::info!(to = %email.to, subject = %email.subject, body = %email.text, "mail (log only, no provider configured)");
        Ok(())
    }
}

/// Keeps every message in memory, for tests to read (e.g. a sign-up code).
#[derive(Clone, Default)]
pub struct MemoryMailer {
    sent: Arc<Mutex<Vec<Email>>>,
}

impl MemoryMailer {
    pub fn sent(&self) -> Vec<Email> {
        self.sent.lock().expect("mailer lock").clone()
    }

    /// The most recent message to `to`, if any.
    pub fn last_to(&self, to: &str) -> Option<Email> {
        self.sent
            .lock()
            .expect("mailer lock")
            .iter()
            .rev()
            .find(|e| e.to == to)
            .cloned()
    }
}

#[async_trait]
impl Mailer for MemoryMailer {
    async fn send(&self, email: Email) -> anyhow::Result<()> {
        self.sent.lock().expect("mailer lock").push(email);
        Ok(())
    }
}
