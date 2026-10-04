//! What the language packs need to see where data goes (HAL-2094): which names are sensitive,
//! which literals look like real secrets, which calls are database or network round trips, and
//! how to redact a value on one line of code (the fix a data-leak finding offers).

use serde::{Deserialize, Serialize};
use sha1::{Digest, Sha1};

/// How sensitive a name is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Sensitivity {
    /// Personal data: emails, phone numbers, addresses.
    Personal,
    /// Credentials: tokens, passwords, keys, cookies, card numbers.
    Secret,
}

/// Words that make a name a credential.
const SECRET_WORDS: &[&str] = &[
    "token",
    "password",
    "passwd",
    "secret",
    "apikey",
    "credential",
    "credentials",
    "cookie",
    "authorization",
    "bearer",
    "otp",
    "cvv",
    "ssn",
    "privatekey",
    "accesskey",
    "jwt",
    "pin",
];
/// Word pairs that make a name a credential (`api_key`, `private_key`, `card_number`).
const SECRET_PAIRS: &[(&str, &str)] = &[
    ("api", "key"),
    ("private", "key"),
    ("access", "key"),
    ("secret", "key"),
    ("signing", "key"),
    ("card", "number"),
    ("session", "id"),
    ("auth", "header"),
];
const PERSONAL_WORDS: &[&str] = &["email", "phone", "address", "dob", "birthdate", "passport"];
/// A last word that makes the name about the secret rather than the secret itself:
/// `token_count`, `password_hash`, `api_key_id`, `cookie_name`.
const ABOUT: &[&str] = &[
    "len",
    "length",
    "count",
    "kind",
    "type",
    "id",
    "ids",
    "hash",
    "hashed",
    "hint",
    "expires",
    "expiry",
    "expiration",
    "at",
    "name",
    "names",
    "prefix",
    "suffix",
    "url",
    "path",
    "file",
    "field",
    "header",
    "policy",
    "rule",
    "rules",
    "valid",
    "required",
    "set",
    "verified",
    "domain",
    "label",
    "max",
    "min",
    "limit",
    "ttl",
    "age",
    "version",
    "format",
];

/// A `PascalCase` name: a type, class, enum variant or error kind, never a value.
/// (`API_KEY`, all capitals, is a constant and may well hold one.)
pub fn is_type_name(name: &str) -> bool {
    name.chars().next().is_some_and(|c| c.is_uppercase()) && name.chars().any(|c| c.is_lowercase())
}

/// Methods that only measure or test a value, so logging their result does not log it.
pub const MEASURES: &[&str] = &[
    "len",
    "is_empty",
    "is_some",
    "is_none",
    "is_ok",
    "is_err",
    "count",
    "id",
    "kind",
    "length",
    "size",
    "has",
    "starts_with",
    "ends_with",
    "contains",
    "expires_at",
    "expired",
    "is_expired",
];

/// The words of an identifier: `apiKey`, `api_key` and `API_KEY` all give `["api", "key"]`.
pub fn words(name: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let chars: Vec<char> = name.chars().collect();
    for (i, &c) in chars.iter().enumerate() {
        if !c.is_alphanumeric() {
            if !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
            }
            continue;
        }
        let boundary = c.is_uppercase()
            && !cur.is_empty()
            && (chars[i - 1].is_lowercase()
                || chars.get(i + 1).is_some_and(|n| n.is_lowercase())
                    && chars[i - 1].is_uppercase());
        if boundary {
            out.push(std::mem::take(&mut cur));
        }
        cur.extend(c.to_lowercase());
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// Whether a name (a variable, a field) holds sensitive data.
pub fn sensitivity(name: &str) -> Option<Sensitivity> {
    let w = words(name);
    let last = w.last()?;
    // `header` is a credential only as `auth_header`; elsewhere it is about one.
    let pair = |a: &str, b: &str| w.windows(2).any(|p| p[0] == a && p[1] == b);
    if SECRET_PAIRS.iter().any(|(a, b)| pair(a, b))
        && !(w.len() > 2 && ABOUT.contains(&last.as_str()))
    {
        return Some(Sensitivity::Secret);
    }
    if ABOUT.contains(&last.as_str()) && w.len() > 1 {
        return None;
    }
    let joined: String = w.concat();
    if w.iter().any(|x| SECRET_WORDS.contains(&x.as_str()))
        || SECRET_WORDS
            .iter()
            .any(|s| s.len() > 6 && joined.contains(s))
    {
        return Some(Sensitivity::Secret);
    }
    if w.iter().any(|x| PERSONAL_WORDS.contains(&x.as_str())) {
        return Some(Sensitivity::Personal);
    }
    None
}

/// What kind of credential a string literal is, when it is one: provider key formats that are
/// never placeholders.
pub fn secret_kind(s: &str) -> Option<&'static str> {
    let t = s.trim();
    let alnum = |c: char| c.is_ascii_alphanumeric();
    let run = |prefix: &str, min: usize, ok: &dyn Fn(char) -> bool| {
        t.strip_prefix(prefix)
            .is_some_and(|rest| rest.len() >= min && rest.chars().take(min).all(ok))
    };
    if t.contains("-----BEGIN") && t.contains("PRIVATE KEY") {
        // A real key has a body hundreds of characters long; a stub to test that private keys
        // are refused (`b3BlbnNzaC1rZXktdjEAAAAA`) does not.
        let body: usize = t
            .lines()
            .filter(|l| !l.contains("-----"))
            .flat_map(|l| l.split("\\n"))
            .filter(|l| !l.contains("-----"))
            .map(|l| l.trim().len())
            .sum();
        return (body >= 100).then_some("private key");
    }
    if run("AKIA", 16, &|c| {
        c.is_ascii_uppercase() || c.is_ascii_digit()
    }) {
        return Some("AWS access key");
    }
    if run("ghp_", 36, &alnum)
        || run("gho_", 36, &alnum)
        || run("github_pat_", 40, &|c| alnum(c) || c == '_')
    {
        return Some("GitHub token");
    }
    if ["xoxb-", "xoxp-", "xoxa-", "xoxr-", "xoxs-"]
        .iter()
        .any(|p| run(p, 20, &|c| alnum(c) || c == '-'))
    {
        return Some("Slack token");
    }
    if run("sk_live_", 20, &alnum) || run("rk_live_", 20, &alnum) {
        return Some("Stripe live key");
    }
    if run("sk-ant-", 30, &|c| alnum(c) || c == '-' || c == '_') {
        return Some("Anthropic API key");
    }
    if run("sk-proj-", 30, &|c| alnum(c) || c == '-' || c == '_') || run("sk-", 40, &alnum) {
        return Some("OpenAI API key");
    }
    if run("AIza", 35, &|c| alnum(c) || c == '-' || c == '_') {
        return Some("Google API key");
    }
    None
}

/// A literal assigned to a sensitive name that looks like a real value, not a placeholder:
/// long, varied, and not an obvious example.
pub fn looks_like_real_value(s: &str) -> bool {
    let t = s.trim();
    if t.len() < 16 || t.contains(' ') || t.contains("${") || t.contains('{') {
        return false;
    }
    let lower = t.to_ascii_lowercase();
    if [
        "example",
        "changeme",
        "placeholder",
        "dummy",
        "test",
        "fake",
        "xxxx",
        "your",
        "redacted",
        "<",
        "localhost",
    ]
    .iter()
    .any(|p| lower.contains(p))
    {
        return false;
    }
    let distinct: std::collections::BTreeSet<char> = t.chars().collect();
    let classes = [
        t.chars().any(|c| c.is_ascii_lowercase()),
        t.chars().any(|c| c.is_ascii_uppercase()),
        t.chars().any(|c| c.is_ascii_digit()),
    ]
    .iter()
    .filter(|x| **x)
    .count();
    distinct.len() >= 10 && classes >= 2
}

/// A short fingerprint of a secret, so facts can say a secret changed without holding it.
pub fn fingerprint(s: &str) -> String {
    let mut h = Sha1::new();
    h.update(s.as_bytes());
    hex::encode(&h.finalize()[..4])
}

/// The last segment of a call's name, lowercased: `self.db.fetch_one` gives `fetch_one`.
pub fn call_leaf(callee: &str) -> String {
    callee
        .trim_end_matches('!')
        .rsplit(['.', ':'])
        .next()
        .unwrap_or(callee)
        .to_ascii_lowercase()
}

/// Calls that are a round trip to a database or another service.
pub fn is_round_trip(callee: &str) -> bool {
    let leaf = call_leaf(callee);
    const DB: &[&str] = &[
        "query",
        "query_as",
        "query_scalar",
        "execute",
        "fetch_one",
        "fetch_all",
        "fetch_optional",
        "fetch",
        "find",
        "find_one",
        "find_by_id",
        "findunique",
        "findfirst",
        "findmany",
        "findone",
        "findbyid",
        "findall",
        "insert",
        "insert_one",
        "upsert",
        "send",
        "request",
        "get_object",
        "put_object",
        "one",
        "all",
    ];
    if callee == "fetch" || leaf == "fetch" {
        return true;
    }
    if !DB.contains(&leaf.as_str()) || !(callee.contains('.') || callee.contains("::")) {
        return false;
    }
    let lower = callee.to_ascii_lowercase();
    let mentions = |words: &[&str]| words.iter().any(|w| lower.contains(w));
    match leaf.as_str() {
        // `iter().find(...)`, `rows.all(...)` search memory, and `seen.insert(x)` fills a set:
        // a database only when the receiver is one.
        "find" | "all" | "one" | "insert" | "insert_one" | "upsert" => mentions(&[
            "db",
            "repo",
            "store",
            "model",
            "collection",
            "prisma",
            "conn",
            "pool",
            "entity",
            "table",
            "txn",
            "client",
        ]),
        // A channel's `tx.send(x)` is not a request.
        "send" | "request" => mentions(&[
            "client", "http", "reqwest", "request", ".get(", ".post(", ".put(", ".delete(", "api",
        ]),
        _ => true,
    }
}

/// `line` with every use of `name` replaced by a redaction: `{name}` and `${name}` inside
/// string literals become `[redacted]`, and the name (or `x.name`) outside them becomes the
/// string `"[redacted]"`. Names that are not the value are left alone: a structured-logging
/// field (`token = %token`), a path segment (`AuthError::MissingApiKey`), a field or
/// parameter being declared (`token: &str`). An object shorthand `{ token }` becomes
/// `{ token: "[redacted]" }`. `None` when the line does not use it.
pub fn redact_line(line: &str, name: &str) -> Option<String> {
    let b: Vec<char> = line.chars().collect();
    let n: Vec<char> = name.chars().collect();
    // Characters, not bytes: a receiver like `usuário.password` must not split a character.
    let mut out: Vec<char> = Vec::with_capacity(b.len());
    let mut i = 0;
    let mut quote: Option<char> = None;
    let mut brackets: Vec<char> = Vec::new();
    let mut changed = false;
    let ident = |c: char| c.is_alphanumeric() || c == '_' || c == '$';
    let at = |i: usize| b.get(i..i + n.len()).is_some_and(|s| s == n.as_slice());
    let next_at = |k: usize| {
        b[k.min(b.len())..]
            .iter()
            .copied()
            .find(|c| !c.is_whitespace())
    };
    let prev_at = |k: usize| b[..k].iter().rev().copied().find(|c| !c.is_whitespace());
    while i < b.len() {
        let c = b[i];
        if let Some(q) = quote {
            if c == '\\' {
                out.push(c);
                if let Some(&d) = b.get(i + 1) {
                    out.push(d);
                }
                i += 2;
                continue;
            }
            if c == q {
                quote = None;
                out.push(c);
                i += 1;
                continue;
            }
            // `{name}`, `{name:?}`, `${name}`, `${x.name}` inside the literal.
            let open = if c == '{' {
                Some(i + 1)
            } else if c == '$' && b.get(i + 1) == Some(&'{') {
                Some(i + 2)
            } else {
                None
            };
            if let Some(start) = open
                && let Some(close) = (start..b.len()).find(|&k| b[k] == '}')
            {
                let inner: String = b[start..close].iter().collect();
                let expr = inner.split(':').next().unwrap_or("").trim();
                if expr == name || expr.ends_with(&format!(".{name}")) {
                    out.extend("[redacted]".chars());
                    i = close + 1;
                    changed = true;
                    continue;
                }
            }
            out.push(c);
            i += 1;
            continue;
        }
        match c {
            '"' | '\'' | '`' => {
                quote = Some(c);
                out.push(c);
                i += 1;
                continue;
            }
            '(' | '[' | '{' => brackets.push(c),
            ')' | ']' | '}' => {
                brackets.pop();
            }
            _ => {}
        }
        let end = i + n.len();
        let whole = at(i) && (i == 0 || !ident(b[i - 1])) && !b.get(end).is_some_and(|&c| ident(c));
        if !whole {
            out.push(c);
            i += 1;
            continue;
        }
        let rest: String = b[end..].iter().collect();
        let rest = rest.trim_start();
        let before: String = b[..i].iter().collect();
        // A path segment (`Error::MissingApiKey`, `config::token()`): not the value.
        let path = before.ends_with("::") || rest.starts_with("::");
        let in_object = brackets.last() == Some(&'{');
        // A field being named (`token = %x`) or declared (`token: &str`); `==` and `=>` are
        // not names. In an object, `token: x` sends `x`, which is judged on its own.
        let named = (rest.starts_with('=') && !rest.starts_with("==") && !rest.starts_with("=>"))
            || (rest.starts_with(':') && !rest.starts_with("::"));
        if path || named {
            out.push(c);
            i += 1;
            continue;
        }
        let shorthand = in_object
            && matches!(prev_at(i), Some('{' | ','))
            && matches!(next_at(end), Some('}' | ','));
        if shorthand {
            out.extend(format!("{name}: \"[redacted]\"").chars());
            i = end;
            changed = true;
            continue;
        }
        // Take the receiver too: `self.token`, `req.headers.authorization`.
        let mut j = i;
        while j > 0 && b[j - 1] == '.' {
            let mut k = j - 1;
            while k > 0 && ident(b[k - 1]) {
                k -= 1;
            }
            if k == j - 1 {
                break;
            }
            j = k;
        }
        out.truncate(out.len() - (i - j));
        out.extend("\"[redacted]\"".chars());
        i = end;
        changed = true;
    }
    changed.then(|| out.into_iter().collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert_eq!(words("apiKey"), ["api", "key"]);
        assert_eq!(words("API_KEY"), ["api", "key"]);
        assert_eq!(words("HTTPRequest"), ["http", "request"]);
        assert_eq!(sensitivity("token"), Some(Sensitivity::Secret));
        assert_eq!(sensitivity("accessToken"), Some(Sensitivity::Secret));
        assert_eq!(sensitivity("api_key"), Some(Sensitivity::Secret));
        assert_eq!(sensitivity("refresh_token"), Some(Sensitivity::Secret));
        assert_eq!(sensitivity("userEmail"), Some(Sensitivity::Personal));
        assert_eq!(sensitivity("token_count"), None);
        assert_eq!(sensitivity("password_hash"), None);
        assert_eq!(sensitivity("max_tokens"), None);
        assert_eq!(sensitivity("cookie_name"), None);
        assert_eq!(sensitivity("api_key_id"), None);
        assert_eq!(sensitivity("tokenizer"), None);
        assert_eq!(sensitivity("pinned"), None);
    }

    #[test]
    fn secrets() {
        // Key-shaped values are built from parts, so the source holds none whole.
        assert_eq!(
            secret_kind(&["AK", "IAIOSFODNN7", "EXAMPL3"].concat()),
            Some("AWS access key")
        );
        assert_eq!(
            secret_kind(&format!("ghp_{}", "a1B2".repeat(9))),
            Some("GitHub token")
        );
        let body = "MIIEowIBAAKCAQEA".repeat(8);
        assert_eq!(
            secret_kind(&format!(
                "-----BEGIN RSA PRIVATE KEY-----\n{body}\n-----END RSA PRIVATE KEY-----"
            )),
            Some("private key")
        );
        // A stub for testing that private keys are refused is not one.
        assert_eq!(
            secret_kind(
                "-----BEGIN OPENSSH PRIVATE KEY-----\\nb3BlbnNzaC1rZXktdjEAAAAA\\n-----END OPENSSH PRIVATE KEY-----"
            ),
            None
        );
        assert_eq!(
            secret_kind(&["sk-", "ant-api03-", "abcdefghijklmnopqrstuvwxyz0123"].concat()),
            Some("Anthropic API key")
        );
        assert_eq!(secret_kind("hello"), None);
        assert!(looks_like_real_value(
            &["q8Zr4TfW1m", "Xn0pLk9sYb"].concat()
        ));
        assert!(!looks_like_real_value("changeme"));
        assert!(!looks_like_real_value("your-api-key-here-please"));
        assert!(!looks_like_real_value("aaaaaaaaaaaaaaaaaaaa"));
        assert_eq!(fingerprint("x").len(), 8);
    }

    #[test]
    fn round_trips() {
        assert!(is_round_trip("sqlx::query"));
        assert!(is_round_trip("self.db.fetch_one"));
        assert!(is_round_trip("prisma.user.findUnique"));
        assert!(is_round_trip("fetch"));
        assert!(is_round_trip("client.get(url).send"));
        assert!(!is_round_trip("items.iter().find"));
        assert!(!is_round_trip("v.push"));
        assert!(!is_round_trip("tx.send"));
        assert!(is_round_trip("self.db.find"));
        // Sets and maps fill memory (found on Lorx's own history).
        assert!(!is_round_trip("seen.insert"));
        assert!(!is_round_trip("j.env.insert"));
        assert!(is_round_trip("self.store.insert"));
        assert!(is_round_trip("crate::entity::runners::Entity::find_by_id"));
    }

    #[test]
    fn redaction() {
        assert_eq!(
            redact_line(
                r#"    tracing::info!("leased {token} to {runner}");"#,
                "token"
            )
            .unwrap(),
            r#"    tracing::info!("leased [redacted] to {runner}");"#
        );
        assert_eq!(
            redact_line(
                r#"    println!("token {} for {}", self.token, job);"#,
                "token"
            )
            .unwrap(),
            r#"    println!("token {} for {}", "[redacted]", job);"#
        );
        assert_eq!(
            redact_line("  console.log(`user ${user.password} in`);", "password").unwrap(),
            "  console.log(`user [redacted] in`);"
        );
        assert_eq!(
            redact_line("  logger.info('login', password, id);", "password").unwrap(),
            "  logger.info('login', \"[redacted]\", id);"
        );
        // The word in prose is left alone.
        assert_eq!(redact_line(r#"info!("token refreshed");"#, "token"), None);
        // A structured-logging field keeps its name; only the value goes.
        assert_eq!(
            redact_line(r#"    tracing::info!(token = %token, "leased");"#, "token").unwrap(),
            r#"    tracing::info!(token = %"[redacted]", "leased");"#
        );
        // An object shorthand keeps its key.
        assert_eq!(
            redact_line("  logger.info({ token, id });", "token").unwrap(),
            "  logger.info({ token: \"[redacted]\", id });"
        );
        // A path segment is a name, not the value.
        assert_eq!(redact_line("    bail!(AuthError::token);", "token"), None);
        // Non-ASCII receivers are handled by character, not byte.
        assert_eq!(
            redact_line("  console.log(usuário.password);", "password").unwrap(),
            "  console.log(\"[redacted]\");"
        );
    }
}
