//! Built-in detectors: deterministic checks over the fact diff. Each reads facts only and
//! reports findings with the facts as evidence.

pub mod breaking;
pub mod flow;

/// Splits a parenthesised, bracketed or braced list at its top-level commas:
/// `(a: Vec<(u8, u8)>, b?: X)` gives `["a: Vec<(u8, u8)>", "b?: X"]`. `open` is the index of
/// the opening delimiter in `s`.
pub(crate) fn top_level_list(s: &str, open: usize) -> Option<(Vec<String>, usize)> {
    let bytes = s.as_bytes();
    let close = match bytes.get(open)? {
        b'(' => b')',
        b'{' => b'}',
        b'[' => b']',
        _ => return None,
    };
    let mut depth = 0i32;
    let mut items = Vec::new();
    let mut start = open + 1;
    let mut in_str: Option<u8> = None;
    for (i, &b) in bytes.iter().enumerate().skip(open + 1) {
        if let Some(q) = in_str {
            if b == q && bytes.get(i.wrapping_sub(1)) != Some(&b'\\') {
                in_str = None;
            }
            continue;
        }
        match b {
            b'"' | b'`' => in_str = Some(b),
            b'(' | b'[' | b'{' | b'<' => depth += 1,
            b'>' if bytes.get(i.wrapping_sub(1)) != Some(&b'-')
                && bytes.get(i.wrapping_sub(1)) != Some(&b'=') =>
            {
                depth -= 1
            }
            b')' | b']' | b'}' => {
                if depth == 0 && b == close {
                    let last = s[start..i].trim();
                    if !last.is_empty() {
                        items.push(last.to_string());
                    }
                    return Some((items, i));
                }
                depth -= 1;
            }
            b',' if depth == 0 => {
                items.push(s[start..i].trim().to_string());
                start = i + 1;
            }
            _ => {}
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_split_at_top_level_only() {
        let s = "fn f(a: Vec<(u8, u8)>, b: impl Fn(u8) -> u8, c: [u8; 2]) -> X";
        let (items, end) = top_level_list(s, s.find('(').unwrap()).unwrap();
        assert_eq!(
            items,
            ["a: Vec<(u8, u8)>", "b: impl Fn(u8) -> u8", "c: [u8; 2]"]
        );
        assert_eq!(&s[end..], ") -> X");
        let t = "function f(a: string, b?: Map<string, number>, c = \"x,y\")";
        let (items, _) = top_level_list(t, t.find('(').unwrap()).unwrap();
        assert_eq!(
            items,
            ["a: string", "b?: Map<string, number>", "c = \"x,y\""]
        );
        assert_eq!(top_level_list("f()", 1).unwrap().0, Vec::<String>::new());
    }
}
