//! A job's `if:` (HAL-1505): comparisons of what set the run off, joined by `&&`, `||` and `!`,
//! with parentheses. The names are `branch` (empty for a schedule) and `event` (`push`,
//! `schedule` or `manual`); values are quoted, 'like' or "this".
//!
//! `branch == 'main' && event != 'schedule'`

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Name(String),
    Str(String),
    Eq,
    Ne,
    And,
    Or,
    Not,
    Open,
    Close,
}

fn lex(s: &str) -> Result<Vec<Tok>, String> {
    let mut out = Vec::new();
    let cs: Vec<char> = s.chars().collect();
    let mut i = 0;
    while i < cs.len() {
        let c = cs[i];
        match c {
            ' ' | '\t' => i += 1,
            '(' => {
                out.push(Tok::Open);
                i += 1;
            }
            ')' => {
                out.push(Tok::Close);
                i += 1;
            }
            '=' if cs.get(i + 1) == Some(&'=') => {
                out.push(Tok::Eq);
                i += 2;
            }
            '!' if cs.get(i + 1) == Some(&'=') => {
                out.push(Tok::Ne);
                i += 2;
            }
            '!' => {
                out.push(Tok::Not);
                i += 1;
            }
            '&' if cs.get(i + 1) == Some(&'&') => {
                out.push(Tok::And);
                i += 2;
            }
            '|' if cs.get(i + 1) == Some(&'|') => {
                out.push(Tok::Or);
                i += 2;
            }
            '\'' | '"' => {
                let end = cs[i + 1..]
                    .iter()
                    .position(|&d| d == c)
                    .ok_or_else(|| format!("a quote ({c}) is never closed"))?;
                out.push(Tok::Str(cs[i + 1..i + 1 + end].iter().collect()));
                i += end + 2;
            }
            c if c.is_ascii_alphabetic() || c == '_' => {
                let start = i;
                while i < cs.len() && (cs[i].is_ascii_alphanumeric() || cs[i] == '_') {
                    i += 1;
                }
                out.push(Tok::Name(cs[start..i].iter().collect()));
            }
            other => return Err(format!("“{other}” means nothing here")),
        }
    }
    Ok(out)
}

struct P<'a> {
    toks: Vec<Tok>,
    at: usize,
    event: &'a str,
    branch: &'a str,
}

impl P<'_> {
    fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.at)
    }

    fn next(&mut self) -> Option<Tok> {
        let t = self.toks.get(self.at).cloned();
        self.at += 1;
        t
    }

    fn or(&mut self) -> Result<bool, String> {
        let mut v = self.and()?;
        while self.peek() == Some(&Tok::Or) {
            self.at += 1;
            let r = self.and()?;
            v = v || r;
        }
        Ok(v)
    }

    fn and(&mut self) -> Result<bool, String> {
        let mut v = self.not()?;
        while self.peek() == Some(&Tok::And) {
            self.at += 1;
            let r = self.not()?;
            v = v && r;
        }
        Ok(v)
    }

    fn not(&mut self) -> Result<bool, String> {
        if self.peek() == Some(&Tok::Not) {
            self.at += 1;
            return Ok(!self.not()?);
        }
        self.atom()
    }

    fn value(&mut self) -> Result<String, String> {
        match self.next() {
            Some(Tok::Str(s)) => Ok(s),
            Some(Tok::Name(n)) => match n.as_str() {
                "branch" => Ok(self.branch.to_owned()),
                "event" => Ok(self.event.to_owned()),
                other => Err(format!(
                    "“{other}” is not something a condition knows: use branch or event, and quote values"
                )),
            },
            Some(t) => Err(format!(
                "expected a name or a quoted value, found {}",
                show(&t)
            )),
            None => Err("it ends too soon".into()),
        }
    }

    fn atom(&mut self) -> Result<bool, String> {
        if self.peek() == Some(&Tok::Open) {
            self.at += 1;
            let v = self.or()?;
            return match self.next() {
                Some(Tok::Close) => Ok(v),
                _ => Err("a parenthesis is never closed".into()),
            };
        }
        let left = self.value()?;
        let op = self.next();
        let right = self.value()?;
        match op {
            Some(Tok::Eq) => Ok(left == right),
            Some(Tok::Ne) => Ok(left != right),
            Some(t) => Err(format!("expected == or !=, found {}", show(&t))),
            None => Err("it ends too soon".into()),
        }
    }
}

fn show(t: &Tok) -> String {
    match t {
        Tok::Name(n) => n.clone(),
        Tok::Str(s) => format!("'{s}'"),
        Tok::Eq => "==".into(),
        Tok::Ne => "!=".into(),
        Tok::And => "&&".into(),
        Tok::Or => "||".into(),
        Tok::Not => "!".into(),
        Tok::Open => "(".into(),
        Tok::Close => ")".into(),
    }
}

/// Whether `condition` holds for a run set off by `event` on `branch`.
pub fn eval(condition: &str, event: &str, branch: Option<&str>) -> Result<bool, String> {
    let toks = lex(condition)?;
    let mut p = P {
        toks,
        at: 0,
        event,
        branch: branch.unwrap_or(""),
    };
    let v = p.or()?;
    match p.next() {
        None => Ok(v),
        Some(t) => Err(format!("{} is left over at the end", show(&t))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conditions_hold_or_not() {
        let e = |c: &str| eval(c, "push", Some("main"));
        assert_eq!(e("branch == 'main'"), Ok(true));
        assert_eq!(e("branch != \"main\""), Ok(false));
        assert_eq!(e("event == 'push' && branch == 'dev'"), Ok(false));
        assert_eq!(e("event == 'schedule' || branch == 'main'"), Ok(true));
        assert_eq!(e("!(branch == 'main')"), Ok(false));
        assert_eq!(
            e("(event == 'push' || event == 'manual') && !(branch == 'x')"),
            Ok(true)
        );
        assert_eq!(eval("branch == ''", "schedule", None), Ok(true));
    }

    #[test]
    fn nonsense_is_explained() {
        let e = |c: &str| eval(c, "push", Some("main")).unwrap_err();
        assert!(e("branch ==").contains("ends too soon"));
        assert!(e("branch = 'main'").contains("means nothing"));
        assert!(e("tag == 'v1'").contains("use branch or event"));
        assert!(e("(branch == 'main'").contains("never closed"));
        assert!(e("branch == 'main' branch").contains("left over"));
        assert!(e("branch == 'main").contains("never closed"));
    }

    #[test]
    fn change_request_manual_and_schedule_events() {
        assert_eq!(
            eval("event == 'change_request'", "change_request", Some("feat")),
            Ok(true)
        );
        assert_eq!(
            eval("event == 'manual' && branch == 'x'", "manual", Some("x")),
            Ok(true)
        );
        assert_eq!(eval("event == 'schedule'", "schedule", None), Ok(true));
        assert_eq!(
            eval("event != 'push' || branch == 'main'", "push", Some("dev")),
            Ok(false)
        );
    }

    #[test]
    fn and_binds_tighter_than_or_and_not_nests() {
        let e = |c: &str| eval(c, "push", Some("main"));
        // true || false && false  =>  true || (false && false)  => true
        assert_eq!(
            e("branch == 'main' || branch == 'dev' && event == 'schedule'"),
            Ok(true)
        );
        assert_eq!(e("!!(branch == 'main')"), Ok(true));
        assert_eq!(e("!(branch == 'dev' || event == 'schedule')"), Ok(true));
    }

    #[test]
    fn more_nonsense_is_explained() {
        let e = |c: &str| eval(c, "push", Some("main")).unwrap_err();
        assert!(e("").contains("ends too soon") || e("").contains("expected"));
        assert!(e("branch").contains("ends too soon"));
        assert!(e("branch == main").contains("quote") || e("branch == main").contains("branch"));
        assert!(e("&").contains("means nothing") || e("&").contains("“&”"));
        assert!(e("branch == 'main')").contains("left over"));
        assert!(e("()").contains("expected") || e("()").contains("ends too soon"));
    }

    #[test]
    fn whitespace_and_double_quotes() {
        assert_eq!(
            eval("  branch  ==  \"main\"  ", "push", Some("main")),
            Ok(true)
        );
        assert_eq!(eval("branch == 'MAIN'", "push", Some("main")), Ok(false));
    }
}
