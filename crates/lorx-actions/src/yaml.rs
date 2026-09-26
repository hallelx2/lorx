//! A YAML document as a tree whose every node knows where it is (line and column, 1-based), so
//! a problem in a workflow points at the exact key or value. Built from `yaml-rust2`'s event
//! stream; anchors and aliases are refused (a workflow reads top to bottom).

use yaml_rust2::{
    parser::{Event, MarkedEventReceiver, Parser},
    scanner::{Marker, TScalarStyle},
};

/// Where something is in the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default, serde::Serialize)]
pub struct Pos {
    pub line: usize,
    pub column: usize,
}

impl From<Marker> for Pos {
    /// yaml-rust2's columns count from 0 (its documentation says 1; its markers do not), lines
    /// from 1: both from 1 here, as editors count.
    fn from(m: Marker) -> Self {
        Pos {
            line: m.line(),
            column: m.col() + 1,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Node {
    /// A string, number or boolean, as written. `quoted` when it was in quotes.
    Scalar {
        value: String,
        quoted: bool,
        pos: Pos,
    },
    Seq {
        items: Vec<Node>,
        pos: Pos,
    },
    Map {
        entries: Vec<(Key, Node)>,
        pos: Pos,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Key {
    pub name: String,
    pub pos: Pos,
}

impl Node {
    pub fn pos(&self) -> Pos {
        match self {
            Node::Scalar { pos, .. } | Node::Seq { pos, .. } | Node::Map { pos, .. } => *pos,
        }
    }

    /// A plain (unquoted) empty scalar, or `~`/`null`: nothing was written.
    pub fn is_null(&self) -> bool {
        matches!(self, Node::Scalar { value, quoted: false, .. } if value.is_empty() || value == "~" || value == "null")
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Node::Scalar { value, .. } => Some(value),
            _ => None,
        }
    }

    /// What kind of thing this is, for messages: "a list", "a mapping", "text".
    pub fn kind(&self) -> &'static str {
        match self {
            Node::Scalar { .. } => "text",
            Node::Seq { .. } => "a list",
            Node::Map { .. } => "a set of keys",
        }
    }
}

/// A document that is not YAML at all: where, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyntaxError {
    pub pos: Pos,
    pub message: String,
}

enum Frame {
    Seq(Vec<Node>, Pos),
    /// Entries so far, and a key waiting for its value.
    Map(Vec<(Key, Node)>, Option<Key>, Pos),
}

#[derive(Default)]
struct Builder {
    stack: Vec<Frame>,
    root: Option<Node>,
    error: Option<SyntaxError>,
}

impl Builder {
    fn push(&mut self, node: Node) {
        match self.stack.last_mut() {
            None => {
                if self.root.is_none() {
                    self.root = Some(node);
                }
            }
            Some(Frame::Seq(items, _)) => items.push(node),
            Some(Frame::Map(entries, pending, _)) => match pending.take() {
                Some(key) => entries.push((key, node)),
                None => match node {
                    Node::Scalar { value, pos, .. } => *pending = Some(Key { name: value, pos }),
                    other => {
                        if self.error.is_none() {
                            self.error = Some(SyntaxError {
                                pos: other.pos(),
                                message: "A key must be a plain name, not a list or a set of keys."
                                    .into(),
                            });
                        }
                        // Keep the shape: a placeholder key.
                        *pending = Some(Key {
                            name: String::new(),
                            pos: other.pos(),
                        });
                    }
                },
            },
        }
    }
}

impl MarkedEventReceiver for Builder {
    fn on_event(&mut self, ev: Event, mark: Marker) {
        let pos = Pos::from(mark);
        match ev {
            Event::Scalar(value, style, _, _) => self.push(Node::Scalar {
                value,
                quoted: !matches!(style, TScalarStyle::Plain),
                pos,
            }),
            Event::SequenceStart(..) => self.stack.push(Frame::Seq(Vec::new(), pos)),
            Event::MappingStart(..) => self.stack.push(Frame::Map(Vec::new(), None, pos)),
            Event::SequenceEnd => {
                if let Some(Frame::Seq(items, pos)) = self.stack.pop() {
                    self.push(Node::Seq { items, pos });
                }
            }
            Event::MappingEnd => {
                if let Some(Frame::Map(entries, _, pos)) = self.stack.pop() {
                    self.push(Node::Map { entries, pos });
                }
            }
            Event::Alias(_) => {
                if self.error.is_none() {
                    self.error = Some(SyntaxError {
                        pos,
                        message:
                            "Anchors and aliases (*name) are not supported: write the value out."
                                .into(),
                    });
                }
                self.push(Node::Scalar {
                    value: String::new(),
                    quoted: false,
                    pos,
                });
            }
            _ => {}
        }
    }
}

/// Parses the first document of `text`. An empty file is `Ok(None)`.
pub fn parse(text: &str) -> Result<Option<Node>, SyntaxError> {
    let mut b = Builder::default();
    let mut parser = Parser::new_from_str(text);
    if let Err(e) = parser.load(&mut b, false) {
        let m = e.marker();
        return Err(SyntaxError {
            pos: Pos {
                line: m.line(),
                column: m.col() + 1,
            },
            message: tidy(e.info()),
        });
    }
    if let Some(e) = b.error {
        return Err(e);
    }
    Ok(b.root)
}

/// The scanner's wording, as a sentence.
fn tidy(info: &str) -> String {
    let mut s = info.trim().to_owned();
    if let Some(first) = s.get(..1) {
        s.replace_range(..1, &first.to_uppercase());
    }
    if !s.ends_with('.') {
        s.push('.');
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nodes_know_where_they_are() {
        let doc = parse("fmt: cargo fmt\ntest:\n  needs: [fmt]\n  run: cargo test\n")
            .unwrap()
            .unwrap();
        let Node::Map { entries, .. } = doc else {
            panic!()
        };
        assert_eq!(entries[0].0.name, "fmt");
        assert_eq!(entries[0].0.pos, Pos { line: 1, column: 1 });
        assert_eq!(entries[1].0.pos, Pos { line: 2, column: 1 });
        let Node::Map { entries: test, .. } = &entries[1].1 else {
            panic!()
        };
        assert_eq!(test[0].0.name, "needs");
        assert_eq!(test[0].0.pos, Pos { line: 3, column: 3 });
        let Node::Seq { items, .. } = &test[0].1 else {
            panic!()
        };
        assert_eq!(items[0].as_str(), Some("fmt"));
        assert_eq!(
            items[0].pos(),
            Pos {
                line: 3,
                column: 11
            }
        );
    }

    #[test]
    fn broken_yaml_says_where() {
        let e = parse("a: [1, 2\nb: 3\n").unwrap_err();
        assert!(e.pos.line >= 1, "{e:?}");
        assert!(!e.message.is_empty());
        let e = parse("a: &x 1\nb: *x\n").unwrap_err();
        assert_eq!(e.pos.line, 2);
        assert!(e.message.contains("aliases"));
    }

    #[test]
    fn an_empty_file_is_nothing() {
        assert_eq!(parse("").unwrap(), None);
        assert_eq!(parse("# only a comment\n").unwrap(), None);
    }
}
