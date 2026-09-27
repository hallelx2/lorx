//! The Lorx API as bit calls it: the sign-in calls, and a JSON client for everything else.

use anyhow::{Context, Result, bail};
use serde::Deserialize;
use serde_json::{Value, json};

fn client() -> Result<reqwest::blocking::Client> {
    Ok(reqwest::blocking::Client::builder()
        .user_agent(concat!("bit/", env!("CARGO_PKG_VERSION")))
        .timeout(std::time::Duration::from_secs(30))
        // A redirect would re-send a form body (a refresh token) somewhere else.
        .redirect(reqwest::redirect::Policy::none())
        .build()?)
}

#[derive(Debug, Deserialize)]
pub struct DeviceCode {
    pub device_code: String,
    pub user_code: String,
    pub verification_uri: String,
    pub verification_uri_complete: String,
    pub expires_in: u64,
    pub interval: u64,
}

#[derive(Debug, Deserialize)]
pub struct Tokens {
    pub access_token: String,
    pub refresh_token: String,
    pub expires_in: i64,
    #[serde(default)]
    pub ssh_key_added: bool,
}

/// The token endpoint's answer: tokens, or an RFC 6749 error code.
pub enum TokenAnswer {
    Tokens(Tokens),
    Error(String),
}

/// This machine's name, for the session list ("bit 0.3.1 on hallelx2-mbp").
pub fn machine_name() -> String {
    std::fs::read_to_string("/etc/hostname")
        .ok()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .or_else(|| std::env::var("COMPUTERNAME").ok())
        .or_else(|| std::env::var("HOSTNAME").ok())
        .or_else(|| {
            std::process::Command::new("hostname")
                .output()
                .ok()
                .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
                .filter(|s| !s.is_empty())
        })
        .unwrap_or_else(|| "this machine".into())
}

pub fn device_code(host: &str, signing_key: Option<&str>) -> Result<DeviceCode> {
    let res = client()?
        .post(format!("{host}/api/v1/oauth/device/code"))
        .json(&json!({
            "client_id": "bit",
            "scope": "repo",
            "client": {
                "name": "bit",
                "version": env!("CARGO_PKG_VERSION"),
                "host": machine_name(),
                "os": std::env::consts::OS,
                "arch": std::env::consts::ARCH,
            },
            "ssh_signing_key": signing_key,
        }))
        .send()
        .with_context(|| format!("could not reach {host}"))?;
    if !res.status().is_success() {
        let body: Value = res.json().unwrap_or_default();
        bail!(
            "{host} refused to start a sign-in: {}",
            body["error_description"]
                .as_str()
                .unwrap_or("unknown error")
        );
    }
    Ok(res.json()?)
}

fn token_request(host: &str, form: &[(&str, &str)]) -> Result<TokenAnswer> {
    let res = client()?
        .post(format!("{host}/api/v1/oauth/token"))
        .form(form)
        .send()
        .with_context(|| format!("could not reach {host}"))?;
    if res.status().is_success() {
        return Ok(TokenAnswer::Tokens(res.json()?));
    }
    let body: Value = res.json().unwrap_or_default();
    Ok(TokenAnswer::Error(
        body["error"].as_str().unwrap_or("server_error").to_owned(),
    ))
}

pub fn poll(host: &str, device_code: &str) -> Result<TokenAnswer> {
    token_request(
        host,
        &[
            ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
            ("device_code", device_code),
            ("client_id", "bit"),
        ],
    )
}

pub fn refresh(host: &str, refresh_token: &str) -> Result<TokenAnswer> {
    token_request(
        host,
        &[
            ("grant_type", "refresh_token"),
            ("refresh_token", refresh_token),
            ("client_id", "bit"),
        ],
    )
}

pub fn revoke(host: &str, token: &str) -> Result<()> {
    client()?
        .post(format!("{host}/api/v1/oauth/revoke"))
        .form(&[("token", token)])
        .send()?;
    Ok(())
}

/// The signed-in account's username, or `None` if the token is not accepted.
pub fn whoami(host: &str, token: &str) -> Result<Option<String>> {
    let res = client()?
        .get(format!("{host}/api/v1/me"))
        .bearer_auth(token)
        .send()
        .with_context(|| format!("could not reach {host}"))?;
    if res.status() == reqwest::StatusCode::UNAUTHORIZED {
        return Ok(None);
    }
    if !res.status().is_success() {
        bail!("{host} answered {}", res.status());
    }
    let me: Value = res.json()?;
    Ok(me["username"].as_str().map(str::to_owned))
}

/// The signed-in account's email addresses that are verified, primary first. Empty for a
/// personal access token, which sees only the public profile.
pub fn verified_emails(host: &str, token: &str) -> Result<Vec<String>> {
    let res = client()?
        .get(format!("{host}/api/v1/me"))
        .bearer_auth(token)
        .send()
        .with_context(|| format!("could not reach {host}"))?;
    if !res.status().is_success() {
        bail!("{host} answered {}", res.status());
    }
    let me: Value = res.json()?;
    let mut emails: Vec<(bool, String)> = me["emails"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|e| e["verified"].as_bool() == Some(true))
        .filter_map(|e| {
            let primary = e["primary"].as_bool() == Some(true);
            e["address"].as_str().map(|a| (!primary, a.to_owned()))
        })
        .collect();
    emails.sort();
    Ok(emails.into_iter().map(|(_, a)| a).collect())
}

/// The server's own words for a refused request: `message (code)`.
fn refusal(res: reqwest::blocking::Response) -> anyhow::Error {
    let status = res.status();
    let body: Value = res.json().unwrap_or(Value::Null);
    let err = &body["error"];
    match (err["message"].as_str(), err["code"].as_str()) {
        (Some(m), Some(c)) => {
            let fields = err["fields"]
                .as_object()
                .map(|f| {
                    f.iter()
                        .map(|(k, v)| format!("\n  {k}: {}", v.as_str().unwrap_or_default()))
                        .collect::<String>()
                })
                .unwrap_or_default();
            anyhow::anyhow!("{m} ({c}){fields}")
        }
        _ => anyhow::anyhow!("the server answered {status}"),
    }
}

/// Creates a repository under the signed-in account; the server's repository object.
pub fn create_repo(
    host: &str,
    token: &str,
    name: &str,
    visibility: &str,
    description: Option<&str>,
) -> Result<Value> {
    let mut body = json!({ "name": name, "visibility": visibility });
    if let Some(d) = description {
        body["description"] = json!(d);
    }
    let res = client()?
        .post(format!("{host}/api/v1/repos"))
        .bearer_auth(token)
        .json(&body)
        .send()
        .with_context(|| format!("could not reach {host}"))?;
    if !res.status().is_success() {
        return Err(refusal(res));
    }
    Ok(res.json()?)
}

/// Every repository of `username` the token may see, following the cursor.
pub fn user_repos(host: &str, token: &str, username: &str) -> Result<Vec<Value>> {
    let mut all = Vec::new();
    let mut cursor: Option<String> = None;
    for _ in 0..100 {
        let mut params = vec![("limit", "100".to_owned())];
        if let Some(c) = &cursor {
            params.push(("cursor", c.clone()));
        }
        let url = reqwest::Url::parse_with_params(
            &format!("{host}/api/v1/users/{username}/repos"),
            &params,
        )?;
        let res = client()?
            .get(url)
            .bearer_auth(token)
            .send()
            .with_context(|| format!("could not reach {host}"))?;
        if !res.status().is_success() {
            return Err(refusal(res));
        }
        let page: Value = res.json()?;
        all.extend(page["items"].as_array().cloned().unwrap_or_default());
        match page["next_cursor"].as_str() {
            Some(c) => cursor = Some(c.to_owned()),
            None => break,
        }
    }
    Ok(all)
}

/// Sends imported pull requests to `owner/repo` (see `bit import github`); the server's report.
pub fn import_change_requests(
    host: &str,
    token: &str,
    owner: &str,
    repo: &str,
    body: &Value,
) -> Result<Value> {
    let res = reqwest::blocking::Client::builder()
        .user_agent(concat!("bit/", env!("CARGO_PKG_VERSION")))
        .timeout(std::time::Duration::from_secs(300))
        .redirect(reqwest::redirect::Policy::none())
        .build()?
        .post(format!(
            "{host}/api/v1/repos/{owner}/{repo}/import/change-requests"
        ))
        .bearer_auth(token)
        .json(body)
        .send()
        .with_context(|| format!("could not reach {host}"))?;
    if !res.status().is_success() {
        return Err(refusal(res));
    }
    Ok(res.json()?)
}

/// A repository on `host`, or `None` if there is none the token can see.
pub fn repo(host: &str, token: &str, owner: &str, name: &str) -> Result<Option<Value>> {
    let res = client()?
        .get(format!("{host}/api/v1/repos/{owner}/{name}"))
        .bearer_auth(token)
        .send()
        .with_context(|| format!("could not reach {host}"))?;
    if res.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok(None);
    }
    if !res.status().is_success() {
        return Err(refusal(res));
    }
    Ok(Some(res.json()?))
}

/// A Lorx API error: the server's `{ error: { code, message, fields } }`, with the HTTP status.
#[derive(Debug)]
pub struct ApiError {
    pub status: u16,
    pub code: String,
    pub message: String,
    pub fields: std::collections::BTreeMap<String, String>,
    /// Advice bit adds for this caller (sign in, sign in again).
    pub hint: Option<String>,
}

impl std::fmt::Display for ApiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{} [{} {}]",
            crate::ui::clean_line(&self.message),
            self.status,
            crate::ui::clean_line(&self.code)
        )?;
        for (field, why) in &self.fields {
            write!(
                f,
                "\n  {}: {}",
                crate::ui::clean_line(field),
                crate::ui::clean_line(why)
            )?;
        }
        if let Some(hint) = &self.hint {
            write!(f, "\n  {hint}")?;
        }
        Ok(())
    }
}

impl std::error::Error for ApiError {}

/// A client for one Lorx host's JSON API, signed in or anonymous.
pub struct Api {
    pub host: String,
    token: Option<String>,
    http: reqwest::blocking::Client,
}

impl Api {
    pub fn new(host: &str, token: Option<String>) -> Result<Self> {
        Ok(Self {
            host: host.to_owned(),
            token,
            http: client()?,
        })
    }

    pub fn get(&self, path: &str, query: &[(&str, String)]) -> Result<Value> {
        self.call(reqwest::Method::GET, path, query, None)
    }

    pub fn post(&self, path: &str, body: Value) -> Result<Value> {
        self.call(reqwest::Method::POST, path, &[], Some(body))
    }

    pub fn put(&self, path: &str, body: Value) -> Result<Value> {
        self.call(reqwest::Method::PUT, path, &[], Some(body))
    }

    pub fn patch(&self, path: &str, body: Value) -> Result<Value> {
        self.call(reqwest::Method::PATCH, path, &[], Some(body))
    }

    pub fn delete(&self, path: &str) -> Result<Value> {
        self.call(reqwest::Method::DELETE, path, &[], None)
    }

    fn call(
        &self,
        method: reqwest::Method,
        path: &str,
        query: &[(&str, String)],
        body: Option<Value>,
    ) -> Result<Value> {
        let host = &self.host;
        let mut req = self
            .http
            .request(method, format!("{host}/api/v1{path}"))
            .query(query);
        if let Some(t) = &self.token {
            req = req.bearer_auth(t);
        }
        if let Some(b) = body {
            req = req.json(&b);
        }
        let res = req
            .send()
            .with_context(|| format!("could not reach {host}"))?;
        let status = res.status();
        let text = res.text().unwrap_or_default();
        if status.is_success() {
            if text.trim().is_empty() {
                return Ok(Value::Null);
            }
            return serde_json::from_str(&text).with_context(|| {
                format!("{host} answered {status} with something that is not JSON")
            });
        }
        let parsed: Value = serde_json::from_str(&text).unwrap_or_default();
        let error = &parsed["error"];
        let fields = error["fields"]
            .as_object()
            .map(|m| {
                m.iter()
                    .map(|(k, v)| (k.clone(), v.as_str().unwrap_or_default().to_owned()))
                    .collect()
            })
            .unwrap_or_default();
        let code = error["code"].as_str().unwrap_or("unknown").to_owned();
        let message = error["message"]
            .as_str()
            .map(str::to_owned)
            .unwrap_or_else(|| {
                let redirect = if status.is_redirection() {
                    " (a redirect: is this the API's address?)"
                } else {
                    ""
                };
                format!("{host} answered {status}{redirect}")
            });
        let hint = match (status.as_u16(), self.token.is_some()) {
            (401, true) => Some(format!(
                "Your sign-in is no longer accepted: run bit auth login {host}"
            )),
            (401, false) | (404, false) => Some(format!(
                "You are not signed in to {host}: run bit auth login {host}"
            )),
            _ => None,
        };
        Err(ApiError {
            status: status.as_u16(),
            code,
            message,
            fields,
            hint,
        }
        .into())
    }
}
