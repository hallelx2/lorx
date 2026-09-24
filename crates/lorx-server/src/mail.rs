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

/// The messages Lorx sends: a plain-text part (what most notifications show) and an HTML part
/// built for how Gmail, Apple Mail and Outlook render mail.
///
/// Gmail keeps only inline styles and drops web fonts, SVG and most of CSS, so the HTML is
/// tables with inline styles, system fonts, hex colours taken from the brand tokens
/// (apps/site/design-source/brand-spec.md), and a PNG logo served by the site. Buttons are
/// tables, so they show even with images off, and every button has its link written out below
/// it. Every link points at a page the web app serves.
pub mod templates {
    use super::Email;

    // Brand tokens (light theme), converted from the site's oklch values.
    const INK: &str = "#1e1e1e"; // --fg
    const MUTED: &str = "#606f74"; // --muted
    const BORDER: &str = "#e2ecec"; // --border
    // --accent is #008d51 (4.26:1 on white), under WCAG AA's 4.5:1 for text: mail uses the
    // same green one step darker (5.42:1), for the button label and links alike.
    const ACCENT: &str = "#007a46";
    const TINT: &str = "#eef9f4"; // --tint, mint panels
    const TINT_EDGE: &str = "#cfe9dc";
    const PAGE: &str = "#f3f6f5";
    const WHITE: &str = "#ffffff";
    const SANS: &str =
        "-apple-system,BlinkMacSystemFont,'Segoe UI',Roboto,Helvetica,Arial,sans-serif";
    const MONO: &str = "ui-monospace,SFMono-Regular,Menlo,Consolas,'Liberation Mono',monospace";

    /// Font properties spelled out: Outlook's Word engine drops the `font:` shorthand, and with
    /// it the size and line height.
    fn font(weight: u16, size: u16, line: &str, family: &str) -> String {
        format!(
            "font-family:{family};font-size:{size}px;font-weight:{weight};line-height:{line};mso-line-height-rule:exactly;"
        )
    }

    fn escape(s: &str) -> String {
        s.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace('"', "&quot;")
            .replace('\'', "&#39;")
    }

    /// The web app's address, without a trailing slash.
    fn base(web: &str) -> &str {
        web.trim_end_matches('/')
    }

    fn p(html: &str) -> String {
        let f = font(400, 15, "24px", SANS);
        format!(r#"<p style="margin:0 0 16px;{f}color:{INK};">{html}</p>"#)
    }

    fn small(html: &str) -> String {
        let f = font(400, 13, "20px", SANS);
        format!(r#"<p style="margin:0 0 12px;{f}color:{MUTED};">{html}</p>"#)
    }

    fn link(href: &str, label: &str) -> String {
        format!(
            r#"<a href="{}" style="color:{ACCENT};text-decoration:underline;">{}</a>"#,
            escape(href),
            escape(label)
        )
    }

    /// A button made of a table (it shows with images off), with its link written out below.
    /// The padding sits on the cell, not the link: Outlook ignores padding on links, and the
    /// whole green area should be the button.
    fn button(href: &str, label: &str) -> String {
        let h = escape(href);
        let label_font = font(600, 15, "20px", SANS);
        let note_font = font(400, 12, "18px", SANS);
        format!(
            r#"<table role="presentation" cellpadding="0" cellspacing="0" border="0" style="margin:8px 0 12px;"><tr>
<td bgcolor="{ACCENT}" style="border-radius:999px;background:{ACCENT};padding:12px 24px;">
<a href="{h}" style="display:block;{label_font}color:#ffffff;text-decoration:none;">{}</a>
</td></tr></table>
<p style="margin:0 0 20px;{note_font}color:{MUTED};word-break:break-all;">Or open this link: <a href="{h}" style="color:{MUTED};">{h}</a></p>"#,
            escape(label)
        )
    }

    /// A one-time code in a mint panel, large and spaced so it is easy to read and copy.
    fn code_panel(code: &str) -> String {
        format!(
            r#"<table role="presentation" width="100%" cellpadding="0" cellspacing="0" border="0" style="margin:4px 0 20px;"><tr>
<td align="center" bgcolor="{TINT}" style="background:{TINT};border:1px solid {TINT_EDGE};border-radius:12px;padding:18px 12px;">
<span style="{}letter-spacing:8px;color:{INK};">{}</span>
</td></tr></table>"#,
            font(600, 30, "36px", MONO),
            escape(code)
        )
    }

    /// A short list of names (access tokens) in monospace.
    fn chips(items: &[String]) -> String {
        let rows: String = items
            .iter()
            .enumerate()
            .map(|(i, t)| {
                let line = if i == 0 { "0" } else { "1px solid" };
                format!(
                    r#"<tr><td style="padding:8px 12px;border-top:{line} {BORDER};{}color:{INK};">{}</td></tr>"#,
                    font(500, 13, "18px", MONO),
                    escape(t)
                )
            })
            .collect();
        format!(
            r#"<table role="presentation" width="100%" cellpadding="0" cellspacing="0" border="0" style="margin:0 0 16px;border:1px solid {BORDER};border-radius:10px;border-collapse:separate;">{rows}</table>"#
        )
    }

    /// The whole message: preheader, logo, a card with the title and body, and the footer.
    fn page(web: &str, preheader: &str, title: &str, body: &str, why: &str) -> String {
        let web = base(web);
        let site = escape(web);
        let host = escape(web.split("://").nth(1).unwrap_or(web));
        // Padding after the preheader keeps Gmail from pulling body text into the preview.
        let pad = "&#8199;&#847;".repeat(60);
        format!(
            r#"<!doctype html>
<html lang="en" xmlns="http://www.w3.org/1999/xhtml">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<meta name="color-scheme" content="light">
<meta name="supported-color-schemes" content="light">
<title>{title_e}</title>
</head>
<body style="margin:0;padding:0;background:{PAGE};-webkit-text-size-adjust:100%;">
<div style="display:none;max-height:0;max-width:0;overflow:hidden;opacity:0;mso-hide:all;">{pre}{pad}</div>
<table role="presentation" width="100%" cellpadding="0" cellspacing="0" border="0" bgcolor="{PAGE}" style="background:{PAGE};">
<tr><td align="center" style="padding:32px 16px 40px;">
<!--[if mso]><table role="presentation" width="520" cellpadding="0" cellspacing="0" border="0"><tr><td><![endif]-->
<table role="presentation" width="100%" cellpadding="0" cellspacing="0" border="0" style="max-width:520px;">
<tr><td bgcolor="{WHITE}" style="background:{WHITE};border:1px solid {BORDER};border-radius:16px;padding:28px 32px 20px;">
<a href="{site}" style="text-decoration:none;"><img src="{site}/press/lorx-logo-email.png" width="120" height="32" alt="Lorx" style="display:block;border:0;outline:none;height:32px;width:120px;margin:0 0 24px;{logo_font}color:{INK};"></a>
<h1 style="margin:0 0 18px;{h1_font}color:{INK};">{title_e}</h1>
{body}
</td></tr>
<tr><td style="padding:18px 8px 0;{foot_font}color:{MUTED};">
{why}<br>
<a href="{site}" style="color:{MUTED};text-decoration:underline;">{host}</a> &middot; Lorx, the code forge
</td></tr>
</table>
<!--[if mso]></td></tr></table><![endif]-->
</td></tr>
</table>
</body>
</html>"#,
            title_e = escape(title),
            pre = escape(preheader),
            logo_font = font(600, 22, "32px", SANS),
            h1_font = font(600, 22, "29px", SANS),
            foot_font = font(400, 12, "19px", SANS),
        )
    }

    /// The greeting's name, unless it could pass for a link: anyone can sign up with any
    /// address, and a name like "verify at evil.example" would arrive as a link in the
    /// recipient's own mail.
    fn greeting(name: &str) -> String {
        let looks_like_link = name.contains("://")
            || name.contains("www")
            || name
                .split_whitespace()
                .any(|w| w.contains('.') && w.len() > 3 && !w.ends_with('.'));
        if name.trim().is_empty() || looks_like_link {
            "Hi,".into()
        } else {
            format!("Hi {},", name.trim())
        }
    }

    pub fn signup_code(to: &str, name: &str, code: &str, minutes: i64, web: &str) -> Email {
        let hello = greeting(name);
        let body = [
            p(&escape(&hello)),
            p("Enter this code to finish creating your Lorx account:"),
            code_panel(code),
            small(&format!(
                "It works for {minutes} minutes. If you didn't sign up for Lorx, you can ignore this email: no account is created without the code."
            )),
        ]
        .concat();
        Email {
            to: to.into(),
            subject: format!("{code} is your Lorx code"),
            text: format!(
                "{hello}\n\nYour code to finish creating your Lorx account is {code}. It works for {minutes} minutes.\n\nIf you didn't sign up, ignore this email: no account is created without the code.\n"
            ),
            html: Some(page(
                web,
                &format!("Your code is {code}. It works for {minutes} minutes."),
                "Finish creating your account",
                &body,
                "You're getting this because someone used this address to sign up for Lorx.",
            )),
        }
    }

    pub fn account_exists(to: &str, web: &str) -> Email {
        let w = base(web);
        let signin = format!("{w}/register#signin");
        let body = [
            p("Someone tried to create a Lorx account with this address, which already has one."),
            p("If it was you, sign in instead. You can reset your password from the sign-in page if you've forgotten it."),
            button(&signin, "Sign in to Lorx"),
            small("If it wasn't you, nothing has changed and you can ignore this email."),
        ]
        .concat();
        Email {
            to: to.into(),
            subject: "Someone tried to sign up with your email".into(),
            text: format!(
                "Someone tried to create a Lorx account with this address, which already has one.\n\nIf it was you, sign in here (you can reset your password from the same page):\n{signin}\n\nIf it wasn't, nothing has changed and you can ignore this email.\n"
            ),
            html: Some(page(
                web,
                "Your address already has a Lorx account. Sign in instead.",
                "You already have an account",
                &body,
                "You're getting this because someone used this address to sign up for Lorx.",
            )),
        }
    }

    pub fn password_reset(to: &str, link: &str, minutes: i64, web: &str) -> Email {
        let body = [
            p("Use the button to choose a new password for your Lorx account."),
            button(link, "Choose a new password"),
            small(&format!(
                "The link works once, for {minutes} minutes. Choosing a new password signs you out everywhere. If you didn't ask for this, ignore this email: your password stays as it is."
            )),
        ]
        .concat();
        Email {
            to: to.into(),
            subject: "Reset your Lorx password".into(),
            text: format!(
                "Use this link to choose a new password. It works once, for {minutes} minutes:\n\n{link}\n\nChoosing a new password signs you out everywhere. If you didn't ask for this, ignore this email.\n"
            ),
            html: Some(page(
                web,
                &format!("Choose a new password. The link works for {minutes} minutes."),
                "Reset your password",
                &body,
                "You're getting this because someone asked to reset the password of this Lorx account.",
            )),
        }
    }

    /// A new sign-in method was linked to the account (e.g. GitHub).
    pub fn identity_linked(to: &str, provider: &str, login: &str, web: &str) -> Email {
        let w = base(web);
        let settings = format!("{w}/settings/account");
        let body = [
            p(&format!(
                "The {} account <b>{}</b> can now sign in to your Lorx account.",
                escape(provider),
                escape(login)
            )),
            small("If this was you, there's nothing to do."),
            p(&format!(
                "If it wasn't, sign in, unlink it in {}, and change your password.",
                link(&settings, "account settings")
            )),
        ]
        .concat();
        Email {
            to: to.into(),
            subject: format!("{provider} was linked to your Lorx account"),
            text: format!(
                "The {provider} account {login} can now sign in to your Lorx account.\n\nIf this wasn't you, sign in, unlink it in account settings, and change your password:\n{settings}\n"
            ),
            html: Some(page(
                web,
                &format!("{provider} can now sign in to your Lorx account."),
                &format!("{provider} was linked"),
                &body,
                "You're getting this because the sign-in methods of your Lorx account changed.",
            )),
        }
    }

    /// A key was added to the account: a new way to push as it, or to sign as it.
    pub fn ssh_key_added(
        to: &str,
        title: &str,
        fingerprint: &str,
        usage: &str,
        web: &str,
    ) -> Email {
        let w = base(web);
        let keys = format!("{w}/settings/account#keys");
        let what = match usage {
            "auth" => "push and fetch over SSH",
            "signing" => "sign commits and tags",
            _ => "push and fetch over SSH, and sign commits and tags",
        };
        let body = [
            p(&format!(
                "The SSH key <b>{}</b> was added to your Lorx account. It can {what} as you.",
                escape(title)
            )),
            chips(&[fingerprint.to_owned()]),
            small("If this was you, there's nothing to do."),
            p(&format!(
                "If it wasn't, remove it in {} and change your password.",
                link(&keys, "your SSH keys")
            )),
        ]
        .concat();
        Email {
            to: to.into(),
            subject: "An SSH key was added to your Lorx account".into(),
            text: format!(
                "The SSH key \"{title}\" ({fingerprint}) was added to your Lorx account. It can {what} as you.\n\nIf this wasn't you, remove it and change your password:\n{keys}\n"
            ),
            html: Some(page(
                web,
                &format!("A new key can {what} as you."),
                "An SSH key was added",
                &body,
                "You're getting this because the SSH keys of your Lorx account changed.",
            )),
        }
    }

    /// `tokens` are the names of the account's active access tokens: a password reset leaves
    /// them working, so the email lists them in case one was the way in.
    pub fn password_changed(to: &str, web: &str, tokens: &[String]) -> Email {
        let w = base(web);
        let signin = format!("{w}/register#signin");
        let token_page = format!("{w}/settings/account#tokens");
        let (text_tokens, html_tokens) = if tokens.is_empty() {
            (String::new(), String::new())
        } else {
            let list: Vec<String> = tokens.iter().map(|t| format!("  - {t}")).collect();
            (
                format!(
                    "\nThese access tokens still work, because a new password does not revoke them:\n{}\nRevoke any you don't recognise:\n{token_page}\n",
                    list.join("\n")
                ),
                [
                    p("These access tokens still work, because a new password doesn't revoke them:"),
                    chips(tokens),
                    p(&format!(
                        "{} any you don't recognise.",
                        link(&token_page, "Revoke")
                    )),
                ]
                .concat(),
            )
        };
        let body = [
            p("Your password was just changed, and every session was signed out."),
            p("If this wasn't you, reset it now from the sign-in page:"),
            button(&signin, "Reset my password"),
            html_tokens,
        ]
        .concat();
        Email {
            to: to.into(),
            subject: "Your Lorx password was changed".into(),
            text: format!(
                "Your password was just changed and every session was signed out.\n\nIf this wasn't you, reset your password now from the sign-in page:\n{signin}\n{text_tokens}"
            ),
            html: Some(page(
                web,
                "Every session was signed out. If this wasn't you, reset your password now.",
                "Your password was changed",
                &body,
                "You're getting this because the password of your Lorx account changed.",
            )),
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        const WEB: &str = "https://lorx.example";

        fn all() -> Vec<Email> {
            vec![
                signup_code("a@x.io", "Anna <b>", "123456", 15, WEB),
                account_exists("a@x.io", WEB),
                password_reset(
                    "a@x.io",
                    "https://lorx.example/reset-password?token=abc",
                    30,
                    WEB,
                ),
                identity_linked("a@x.io", "GitHub", "anna", WEB),
                ssh_key_added("a@x.io", "laptop <b>", "SHA256:abc", "both", WEB),
                password_changed("a@x.io", WEB, &["laptop".into(), "ci <deploy>".into()]),
            ]
        }

        /// Every link a message carries, text and HTML.
        fn links(e: &Email) -> Vec<String> {
            let mut out: Vec<String> = e
                .text
                .split_whitespace()
                .filter(|w| w.starts_with("http"))
                .map(str::to_owned)
                .collect();
            let html = e.html.as_deref().unwrap_or("");
            for part in html.split("href=\"").skip(1) {
                out.push(part.split('"').next().unwrap().replace("&amp;", "&"));
            }
            out
        }

        #[test]
        fn every_link_goes_to_a_page_the_web_app_serves() {
            // The routes the site has (apps/site/src/app), plus the reset page.
            let served = [
                "",
                "/register#signin",
                "/settings/account",
                "/settings/account#tokens",
                "/settings/account#keys",
                "/reset-password",
            ];
            for e in all() {
                for l in links(&e) {
                    let path = l
                        .strip_prefix(WEB)
                        .unwrap_or_else(|| panic!("{l} leaves the site"));
                    let page = path.split('?').next().unwrap();
                    // The reset token rides in the fragment; the page is /reset-password.
                    let page = if page.starts_with("/reset-password#token=") {
                        "/reset-password"
                    } else {
                        page
                    };
                    assert!(served.contains(&page), "{:?} links to {l}", e.subject);
                }
            }
        }

        #[test]
        fn the_logo_the_emails_load_is_one_the_site_serves() {
            let logo = concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../apps/site/public/press/lorx-logo-email.png"
            );
            assert!(std::path::Path::new(logo).exists(), "{logo}");
        }

        #[test]
        fn a_name_that_could_pass_for_a_link_is_not_repeated() {
            for name in [
                "verify at evil.example",
                "https://x.io",
                "www bank",
                "go to paypal.com now",
            ] {
                let e = signup_code("a@x.io", name, "111111", 15, WEB);
                assert!(e.text.starts_with("Hi,\n"), "{name}: {}", e.text);
            }
            let e = signup_code("a@x.io", "Anna Okafor", "111111", 15, WEB);
            assert!(e.text.starts_with("Hi Anna Okafor,"));
        }

        #[test]
        fn names_and_tokens_are_escaped() {
            let html = all().into_iter().filter_map(|e| e.html).collect::<String>();
            assert!(!html.contains("Anna <b>"));
            assert!(html.contains("Anna &lt;b&gt;"));
            assert!(html.contains("ci &lt;deploy&gt;"));
        }

        /// Writes every message's HTML to $LORX_EMAIL_PREVIEW_DIR, with the site at
        /// $LORX_EMAIL_PREVIEW_WEB: `cargo test -p lorx-server --lib email_previews -- --ignored`,
        /// then `node apps/site/scripts/email-previews.mjs` screenshots them.
        #[test]
        #[ignore = "writes preview files; run by hand"]
        fn email_previews() {
            let dir = std::env::var("LORX_EMAIL_PREVIEW_DIR").expect("LORX_EMAIL_PREVIEW_DIR");
            let web = std::env::var("LORX_EMAIL_PREVIEW_WEB").unwrap_or_else(|_| WEB.into());
            std::fs::create_dir_all(&dir).unwrap();
            let mail = [
                (
                    "signup-code",
                    signup_code("a@x.io", "Anna", "482916", 15, &web),
                ),
                ("account-exists", account_exists("a@x.io", &web)),
                (
                    "password-reset",
                    password_reset(
                        "a@x.io",
                        &format!("{web}/reset-password#token=Qm9vZ2llLXRva2VuLWV4YW1wbGU"),
                        30,
                        &web,
                    ),
                ),
                (
                    "identity-linked",
                    identity_linked("a@x.io", "GitHub", "anna-okafor", &web),
                ),
                (
                    "password-changed",
                    password_changed(
                        "a@x.io",
                        &web,
                        &["laptop (bit)".into(), "deploy-bot".into()],
                    ),
                ),
            ];
            for (name, e) in mail {
                std::fs::write(format!("{dir}/{name}.html"), e.html.unwrap()).unwrap();
                std::fs::write(
                    format!("{dir}/{name}.txt"),
                    format!("Subject: {}\n\n{}", e.subject, e.text),
                )
                .unwrap();
            }
        }

        #[test]
        fn gmail_safe_markup() {
            for e in all() {
                let html = e.html.unwrap();
                assert!(
                    !html.contains("<style"),
                    "Gmail strips <style> in many views"
                );
                assert!(!html.contains(".svg"), "Gmail shows no SVG");
                assert!(!html.contains("oklch"), "Gmail does not know oklch");
                assert!(!html.contains("font:"), "Outlook drops the font shorthand");
                assert!(html.contains("lorx-logo-email.png"));
                assert!(html.contains(r#"alt="Lorx""#));
                assert!(html.len() < 100_000, "Gmail clips messages over 102 KB");
            }
        }
    }
}
