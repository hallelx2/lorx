//! Outgoing email: Resend's API, any SMTP server (a hosted mailbox), or the log (the
//! self-hosting default until a provider is configured). Tests capture mail in memory.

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

    /// Waits up to `timeout` for a message to `to` that satisfies `pred` (mail sent in the
    /// background arrives a moment after the response).
    pub async fn wait_for(
        &self,
        to: &str,
        timeout: std::time::Duration,
        pred: impl Fn(&Email) -> bool,
    ) -> Option<Email> {
        let until = tokio::time::Instant::now() + timeout;
        loop {
            if let Some(m) = self
                .sent
                .lock()
                .expect("mailer lock")
                .iter()
                .rev()
                .find(|e| e.to == to && pred(e))
                .cloned()
            {
                return Some(m);
            }
            if tokio::time::Instant::now() >= until {
                return None;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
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

/// Sends through Resend's HTTP API.
pub struct ResendMailer {
    http: reqwest::Client,
    api_key: String,
    from: String,
}

impl ResendMailer {
    pub fn new(http: reqwest::Client, api_key: String, from: String) -> Self {
        Self {
            http,
            api_key,
            from,
        }
    }
}

#[async_trait]
impl Mailer for ResendMailer {
    async fn send(&self, email: Email) -> anyhow::Result<()> {
        let mut body = serde_json::json!({
            "from": self.from,
            "to": [email.to],
            "subject": email.subject,
            "text": email.text,
        });
        if let Some(html) = email.html {
            body["html"] = serde_json::Value::String(html);
        }
        let res = self
            .http
            .post("https://api.resend.com/emails")
            .bearer_auth(&self.api_key)
            .json(&body)
            .timeout(std::time::Duration::from_secs(10))
            .send()
            .await?;
        if !res.status().is_success() {
            let status = res.status();
            let text = res.text().await.unwrap_or_default();
            anyhow::bail!(
                "resend answered {status}: {}",
                text.chars().take(300).collect::<String>()
            );
        }
        Ok(())
    }
}

/// Sends through an SMTP server: a hosted mailbox, or a relay on this machine.
pub struct SmtpMailer {
    transport: lettre::AsyncSmtpTransport<lettre::Tokio1Executor>,
    from: lettre::message::Mailbox,
}

impl SmtpMailer {
    pub fn new(cfg: &crate::config::SmtpConfig, from: &str) -> anyhow::Result<Self> {
        use crate::config::SmtpSecurity;
        use lettre::{
            AsyncSmtpTransport, Tokio1Executor,
            transport::smtp::{
                authentication::Credentials,
                client::{Tls, TlsParameters},
            },
        };
        let from: lettre::message::Mailbox = from
            .parse()
            .map_err(|e| anyhow::anyhow!("mail.from {from:?} is not an address: {e}"))?;
        let security = cfg.security.unwrap_or(if cfg.port == 465 {
            SmtpSecurity::Tls
        } else {
            SmtpSecurity::Starttls
        });
        let tls = || TlsParameters::new(cfg.host.clone());
        let mut builder = AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(&cfg.host)
            .port(cfg.port)
            .timeout(Some(std::time::Duration::from_secs(20)));
        builder = match security {
            SmtpSecurity::Tls => builder.tls(Tls::Wrapper(tls()?)),
            SmtpSecurity::Starttls => builder.tls(Tls::Required(tls()?)),
            SmtpSecurity::None => builder.tls(Tls::None),
        };
        if !cfg.username.is_empty() {
            builder =
                builder.credentials(Credentials::new(cfg.username.clone(), cfg.password.clone()));
        }
        Ok(Self {
            transport: builder.build(),
            from,
        })
    }

    /// Connects and signs in, without sending anything: whether the settings work.
    pub async fn check(&self) -> anyhow::Result<()> {
        anyhow::ensure!(
            self.transport.test_connection().await?,
            "the SMTP server did not accept the connection"
        );
        Ok(())
    }
}

#[async_trait]
impl Mailer for SmtpMailer {
    async fn send(&self, email: Email) -> anyhow::Result<()> {
        use lettre::{
            AsyncTransport, Message,
            message::{MultiPart, SinglePart, header::ContentType},
        };
        let to: lettre::message::Mailbox = email
            .to
            .parse()
            .map_err(|e| anyhow::anyhow!("{:?} is not an address: {e}", email.to))?;
        let builder = Message::builder()
            .from(self.from.clone())
            .to(to)
            .subject(email.subject);
        let message = match email.html {
            Some(html) => builder.multipart(
                MultiPart::alternative()
                    .singlepart(
                        SinglePart::builder()
                            .header(ContentType::TEXT_PLAIN)
                            .body(email.text),
                    )
                    .singlepart(
                        SinglePart::builder()
                            .header(ContentType::TEXT_HTML)
                            .body(html),
                    ),
            )?,
            None => builder.header(ContentType::TEXT_PLAIN).body(email.text)?,
        };
        self.transport.send(message).await?;
        Ok(())
    }
}

/// The messages Lorx sends. Plain text first (it is what most people read in a notification),
/// with a simple branded HTML part.
pub mod templates {
    use super::Email;

    fn html(title: &str, body: &str) -> String {
        format!(
            r#"<!doctype html><html><body style="margin:0;background:#f6f7f8;font-family:Geist,-apple-system,Segoe UI,Roboto,sans-serif;color:#1d1f21">
<div style="max-width:480px;margin:32px auto;background:#fff;border:1px solid #e6e8ea;border-radius:16px;padding:28px">
<div style="font-weight:700;font-size:18px;color:#1f8a5b;margin-bottom:18px">lorx</div>
<h1 style="font-size:20px;margin:0 0 12px">{title}</h1>{body}
<p style="color:#6b7280;font-size:13px;margin-top:24px">If you didn't expect this email, you can ignore it.</p>
</div></body></html>"#
        )
    }

    fn escape(s: &str) -> String {
        s.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace('"', "&quot;")
    }

    pub fn signup_code(to: &str, name: &str, code: &str, minutes: i64) -> Email {
        Email {
            to: to.into(),
            subject: format!("{code} is your Lorx code"),
            text: format!(
                "Hi {name},\n\nYour code to finish creating your Lorx account is {code}. It works for {minutes} minutes.\n\nIf you didn't sign up, ignore this email.\n"
            ),
            html: Some(html(
                "Finish creating your account",
                &format!(
                    r#"<p>Hi {},</p><p>Your code is</p><p style="font:600 28px ui-monospace,monospace;letter-spacing:6px;margin:8px 0">{code}</p><p>It works for {minutes} minutes.</p>"#,
                    escape(name)
                ),
            )),
        }
    }

    pub fn account_exists(to: &str, web: &str) -> Email {
        Email {
            to: to.into(),
            subject: "Someone tried to sign up with your email".into(),
            text: format!(
                "Someone tried to create a Lorx account with this address, which already has one.\n\nIf it was you, sign in at {web}/signin, or reset your password at {web}/forgot-password.\nIf it wasn't, nothing has changed and you can ignore this email.\n"
            ),
            html: Some(html(
                "You already have an account",
                &format!(
                    r#"<p>Someone tried to create a Lorx account with this address, which already has one.</p><p>If it was you, <a href="{web}/signin">sign in</a> or <a href="{web}/forgot-password">reset your password</a>.</p>"#
                ),
            )),
        }
    }

    pub fn password_reset(to: &str, link: &str, minutes: i64) -> Email {
        Email {
            to: to.into(),
            subject: "Reset your Lorx password".into(),
            text: format!(
                "Use this link to choose a new password. It works once, for {minutes} minutes:\n\n{link}\n\nResetting signs you out everywhere.\n"
            ),
            html: Some(html(
                "Reset your password",
                &format!(
                    r#"<p><a href="{link}" style="display:inline-block;background:#1f8a5b;color:#fff;padding:10px 16px;border-radius:999px;text-decoration:none;font-weight:600">Choose a new password</a></p><p>The link works once, for {minutes} minutes. Resetting signs you out everywhere.</p>"#
                ),
            )),
        }
    }

    /// A new sign-in method was linked to the account (e.g. GitHub).
    pub fn identity_linked(to: &str, provider: &str, login: &str, web: &str) -> Email {
        Email {
            to: to.into(),
            subject: format!("{provider} was linked to your Lorx account"),
            text: format!(
                "The {provider} account {login} can now sign in to your Lorx account.\n\nIf this wasn't you, sign in, unlink it at {web}/settings/account, and change your password.\n"
            ),
            html: Some(html(
                &format!("{provider} was linked"),
                &format!(
                    r#"<p>The {} account <b>{}</b> can now sign in to your Lorx account.</p><p>If this wasn't you, <a href="{web}/settings/account">unlink it</a> and change your password.</p>"#,
                    escape(provider),
                    escape(login)
                ),
            )),
        }
    }

    /// `tokens` are the names of the account's active access tokens: a password reset leaves
    /// them working, so the email lists them in case one was the way in.
    pub fn password_changed(to: &str, web: &str, tokens: &[String]) -> Email {
        let (text_tokens, html_tokens) = if tokens.is_empty() {
            (String::new(), String::new())
        } else {
            let list: Vec<String> = tokens.iter().map(|t| format!("  - {t}")).collect();
            let items: String = tokens
                .iter()
                .map(|t| format!("<li>{}</li>", escape(t)))
                .collect();
            (
                format!(
                    "\nThese access tokens still work, because a new password does not revoke them:\n{}\nRevoke any you don't recognise at {web}/settings/tokens.\n",
                    list.join("\n")
                ),
                format!(
                    r#"<p>These access tokens still work, because a new password does not revoke them:</p><ul>{items}</ul><p><a href="{web}/settings/tokens">Revoke any you don't recognise</a>.</p>"#
                ),
            )
        };
        Email {
            to: to.into(),
            subject: "Your Lorx password was changed".into(),
            text: format!(
                "Your password was just changed and every session was signed out.\n\nIf this wasn't you, reset your password now at {web}/forgot-password.\n{text_tokens}"
            ),
            html: Some(html(
                "Your password was changed",
                &format!(
                    r#"<p>Your password was just changed and every session was signed out.</p><p>If this wasn't you, <a href="{web}/forgot-password">reset it now</a>.</p>{html_tokens}"#
                ),
            )),
        }
    }
}
