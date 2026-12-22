//! The closed regular-expression dialect of docs/21 §0.4 and its translator
//! (§0.4.1).
//!
//! The rulepack's pattern text never reaches a regex engine as it is: the
//! three implementations (this transformer, Auditor 2 and `verifier-py`) parse
//! it with their own parser for the dialect, which **rejects anything outside
//! the subset**, and generate the native form with a translator. Here the
//! native engine is the `regex` crate.
//!
//! | Dialect element | Native form |
//! | --- | --- |
//! | `\d`, `\w`, `\s` | explicit ASCII class |
//! | `.` | `[^\n]` |
//! | a literal | escaped |
//! | anchoring | `^(?:…)` + `\z`, against the whole value |
//! | flags | none: always case-sensitive |
//!
//! **Extension (IMPLEMENTATION_NOTES.md Q-51).** The regenerated rulepacks
//! write code points as `\x{H…}` (B_poor's `ascii-hyphen` rule); docs/21 §0.4
//! does not list that escape, so the parser accepts it and nothing else that is
//! not listed.

use std::fmt;

/// Why a pattern is not in the dialect. The message carries the position and
/// the construct, never a cell value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DialectError {
    /// Byte position in the pattern.
    pub position: usize,
    /// What is not allowed.
    pub what: &'static str,
}

impl fmt::Display for DialectError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} at byte {}", self.what, self.position)
    }
}

impl std::error::Error for DialectError {}

/// One node of the parsed pattern.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Node {
    Literal(char),
    AnyExceptNewline,
    Class {
        negated: bool,
        items: Vec<ClassItem>,
    },
    Group {
        capturing: bool,
        node: Box<Node>,
    },
    Concat(Vec<Node>),
    Alt(Vec<Node>),
    Repeat {
        node: Box<Node>,
        min: u32,
        max: Option<u32>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum ClassItem {
    Char(char),
    Range(char, char),
    /// `\d`, `\w` or `\s` inside a class.
    AsciiClass(AsciiClass),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AsciiClass {
    Digit,
    Word,
    Space,
}

impl AsciiClass {
    fn native(self) -> &'static str {
        match self {
            AsciiClass::Digit => "0-9",
            AsciiClass::Word => "A-Za-z0-9_",
            AsciiClass::Space => "\\t\\n\\x0B\\x0C\\r ",
        }
    }
}

/// A pattern of the dialect, parsed and translated.
#[derive(Debug, Clone)]
pub struct Pattern {
    /// The dialect text, as the rulepack wrote it.
    pub source: String,
    /// The native pattern handed to the engine.
    pub native: String,
    /// Number of capture groups, numbered from 1 in order of opening.
    pub groups: usize,
    /// `true` when the pattern is matched against the whole value.
    pub whole_value: bool,
    regex: regex::Regex,
}

/// The captures of a match: `None` for a group that did not participate.
pub type Captures = Vec<Option<String>>;

impl Pattern {
    /// Parses and compiles a pattern that is matched against the **whole**
    /// value (docs/21 §0.4: `regex_extract` and every anchored rule).
    pub fn compile(source: &str) -> Result<Pattern, DialectError> {
        build(source, true)
    }

    /// Parses and compiles a rulepack `detect` pattern.
    ///
    /// A pattern anchored at both edges is matched against the whole value; a
    /// pattern that is not anchored is a **containment** test, which is what
    /// the text rules of the regenerated rulepacks need (B_poor's
    /// `ascii-hyphen`). See IMPLEMENTATION_NOTES.md Q-52 and D-66.
    pub fn compile_detect(source: &str) -> Result<Pattern, DialectError> {
        let anchored = source.starts_with('^') && source.ends_with('$');
        build(source, anchored)
    }

    /// Matches the **whole** value (docs/21 §0.4: always anchored).
    pub fn full_match(&self, input: &str) -> Option<Captures> {
        let captures = self.regex.captures(input)?;
        let whole = captures.get(0)?;
        if whole.start() != 0 || whole.end() != input.len() {
            return None;
        }
        let mut out = Vec::with_capacity(self.groups);
        for index in 1..=self.groups {
            out.push(captures.get(index).map(|m| m.as_str().to_string()));
        }
        Some(out)
    }

    /// `true` when the value matches: the whole value in whole-value mode, any
    /// part of it in containment mode.
    pub fn is_match(&self, input: &str) -> bool {
        if self.whole_value {
            self.full_match(input).is_some()
        } else {
            self.regex.is_match(input)
        }
    }

    /// The first match **inside** the value, as `(start, end)` in bytes.
    pub fn find(&self, input: &str) -> Option<(usize, usize)> {
        self.regex.find(input).map(|m| (m.start(), m.end()))
    }
}

fn build(source: &str, whole_value: bool) -> Result<Pattern, DialectError> {
    let (node, groups) = parse(source)?;
    let body = translate_node(&node);
    // `\z` is the end of the haystack: the whole value must match, and a final
    // `\n` does not make the match succeed (docs/21 §0.4.1).
    let native = if whole_value {
        format!("^(?:{body})\\z")
    } else {
        body
    };
    let regex = regex::Regex::new(&native).map_err(|_| DialectError {
        position: 0,
        what: "the translated pattern is not accepted by the native engine",
    })?;
    Ok(Pattern {
        source: source.to_string(),
        native,
        groups,
        whole_value,
        regex,
    })
}

/// Parses a dialect pattern; the anchors at the edges are accepted and dropped
/// because matching is always against the whole value.
fn parse(source: &str) -> Result<(Node, usize), DialectError> {
    let chars: Vec<char> = source.chars().collect();
    let mut parser = Parser {
        chars: &chars,
        position: 0,
        groups: 0,
    };
    let body = parser.alternation()?;
    if parser.position < chars.len() {
        return Err(parser.error("a token that cannot follow the pattern"));
    }
    Ok((body, parser.groups))
}

struct Parser<'a> {
    chars: &'a [char],
    position: usize,
    groups: usize,
}

impl Parser<'_> {
    fn error(&self, what: &'static str) -> DialectError {
        DialectError {
            position: self.position,
            what,
        }
    }

    fn peek(&self) -> Option<char> {
        self.chars.get(self.position).copied()
    }

    fn next(&mut self) -> Option<char> {
        let ch = self.peek();
        if ch.is_some() {
            self.position += 1;
        }
        ch
    }

    fn alternation(&mut self) -> Result<Node, DialectError> {
        let mut branches = vec![self.concat()?];
        while self.peek() == Some('|') {
            self.position += 1;
            branches.push(self.concat()?);
        }
        if branches.len() == 1 {
            Ok(branches.pop().expect("one branch"))
        } else {
            Ok(Node::Alt(branches))
        }
    }

    fn concat(&mut self) -> Result<Node, DialectError> {
        let mut items = Vec::new();
        while let Some(ch) = self.peek() {
            if ch == '|' || ch == ')' {
                break;
            }
            items.push(self.repeat()?);
        }
        if items.is_empty() {
            return Err(self.error("an empty branch or group"));
        }
        if items.len() == 1 {
            Ok(items.pop().expect("one item"))
        } else {
            Ok(Node::Concat(items))
        }
    }

    fn repeat(&mut self) -> Result<Node, DialectError> {
        let atom = self.atom()?;
        let (min, max) = match self.peek() {
            Some('?') => {
                self.position += 1;
                (0, Some(1))
            }
            Some('*') => {
                self.position += 1;
                (0, None)
            }
            Some('+') => {
                self.position += 1;
                (1, None)
            }
            Some('{') => self.braced_quantifier()?,
            _ => return Ok(atom),
        };
        // Lazy and possessive quantifiers are forbidden.
        if matches!(self.peek(), Some('?') | Some('+')) {
            return Err(self.error("a lazy or possessive quantifier"));
        }
        Ok(Node::Repeat {
            node: Box::new(atom),
            min,
            max,
        })
    }

    fn braced_quantifier(&mut self) -> Result<(u32, Option<u32>), DialectError> {
        let start = self.position;
        self.position += 1; // '{'
        let min = self.number().ok_or(DialectError {
            position: start,
            what: "a quantifier that is not {n} or {n,m}",
        })?;
        match self.next() {
            Some('}') => Ok((min, Some(min))),
            Some(',') => {
                let max = self.number().ok_or(DialectError {
                    position: start,
                    what: "a quantifier that is not {n} or {n,m}",
                })?;
                if self.next() != Some('}') {
                    return Err(DialectError {
                        position: start,
                        what: "a quantifier that is not {n} or {n,m}",
                    });
                }
                if max < min {
                    return Err(DialectError {
                        position: start,
                        what: "a quantifier whose maximum is below its minimum",
                    });
                }
                Ok((min, Some(max)))
            }
            _ => Err(DialectError {
                position: start,
                what: "a quantifier that is not {n} or {n,m}",
            }),
        }
    }

    fn number(&mut self) -> Option<u32> {
        let start = self.position;
        let mut value: u64 = 0;
        while let Some(ch) = self.peek() {
            if !ch.is_ascii_digit() {
                break;
            }
            value = value * 10 + u64::from(ch as u32 - '0' as u32);
            if value > 100_000 {
                return None;
            }
            self.position += 1;
        }
        if self.position == start {
            None
        } else {
            Some(value as u32)
        }
    }

    fn atom(&mut self) -> Result<Node, DialectError> {
        let position = self.position;
        match self.next() {
            None => Err(self.error("the pattern ends where an atom was expected")),
            Some('(') => {
                let capturing = if self.peek() == Some('?') {
                    match self.chars.get(self.position + 1) {
                        Some(':') => {
                            self.position += 2;
                            false
                        }
                        _ => {
                            return Err(DialectError {
                                position,
                                what: "lookaround, inline flags or a named group",
                            })
                        }
                    }
                } else {
                    self.groups += 1;
                    true
                };
                let inner = self.alternation()?;
                if self.next() != Some(')') {
                    return Err(DialectError {
                        position,
                        what: "a group that is not closed",
                    });
                }
                Ok(Node::Group {
                    capturing,
                    node: Box::new(inner),
                })
            }
            Some('[') => self.class(position),
            Some('.') => Ok(Node::AnyExceptNewline),
            Some('^') => {
                if position != 0 {
                    return Err(DialectError {
                        position,
                        what: "an anchor that is not at the start of the whole value",
                    });
                }
                // Anchoring is implicit; the edge anchor is dropped.
                self.concat()
            }
            Some('$') => {
                if position != self.chars.len() - 1 {
                    return Err(DialectError {
                        position,
                        what: "an anchor that is not at the end of the whole value",
                    });
                }
                // The trailing anchor is consumed and nothing follows it.
                Ok(Node::Concat(Vec::new()))
            }
            Some('\\') => self.escape(position).map(|item| match item {
                Escaped::Char(ch) => Node::Literal(ch),
                Escaped::Class(class) => Node::Class {
                    negated: false,
                    items: vec![ClassItem::AsciiClass(class)],
                },
            }),
            Some('*') | Some('+') | Some('?') | Some('{') => Err(DialectError {
                position,
                what: "a quantifier without an atom",
            }),
            Some(')') | Some('|') => Err(self.error("an unbalanced parenthesis or alternation")),
            Some(ch) => Ok(Node::Literal(ch)),
        }
    }

    fn escape(&mut self, position: usize) -> Result<Escaped, DialectError> {
        let forbidden = DialectError {
            position,
            what: "an escape that is not in the dialect",
        };
        match self.next() {
            None => Err(self.error("a backslash at the end of the pattern")),
            Some('d') => Ok(Escaped::Class(AsciiClass::Digit)),
            Some('w') => Ok(Escaped::Class(AsciiClass::Word)),
            Some('s') => Ok(Escaped::Class(AsciiClass::Space)),
            Some('n') => Ok(Escaped::Char('\n')),
            Some('r') => Ok(Escaped::Char('\r')),
            Some('t') => Ok(Escaped::Char('\t')),
            Some('f') => Ok(Escaped::Char('\u{000C}')),
            Some('v') => Ok(Escaped::Char('\u{000B}')),
            Some('x') => {
                if self.next() != Some('{') {
                    return Err(forbidden);
                }
                let mut value: u32 = 0;
                let mut digits = 0;
                loop {
                    match self.next() {
                        Some('}') => break,
                        Some(ch) if ch.is_ascii_hexdigit() && digits < 6 => {
                            value = value * 16 + ch.to_digit(16).expect("a hex digit");
                            digits += 1;
                        }
                        _ => return Err(forbidden),
                    }
                }
                if digits == 0 {
                    return Err(forbidden);
                }
                char::from_u32(value).map(Escaped::Char).ok_or(forbidden)
            }
            // `\uXXXX`: exactly four hex digits, the spelling the generated
            // rulepacks use for the same code point as `\x{XXXX}`
            // (IMPLEMENTATION_NOTES.md D-88). It is a literal code point, not a
            // property escape, so it stays inside the closed subset.
            Some('u') => {
                let mut value: u32 = 0;
                for _ in 0..4 {
                    let Some(ch) = self.next() else {
                        return Err(forbidden);
                    };
                    if !ch.is_ascii_hexdigit() {
                        return Err(forbidden);
                    }
                    value = value * 16 + ch.to_digit(16).expect("a hex digit");
                }
                char::from_u32(value).map(Escaped::Char).ok_or(forbidden)
            }
            Some(ch) if ch.is_ascii_digit() => Err(DialectError {
                position,
                what: "a backreference",
            }),
            Some(ch) if ch.is_ascii_alphabetic() => Err(forbidden),
            Some(ch) => Ok(Escaped::Char(ch)),
        }
    }

    fn class(&mut self, position: usize) -> Result<Node, DialectError> {
        let negated = if self.peek() == Some('^') {
            self.position += 1;
            true
        } else {
            false
        };
        let mut items = Vec::new();
        loop {
            match self.peek() {
                None => {
                    return Err(DialectError {
                        position,
                        what: "a class that is not closed",
                    })
                }
                Some(']') if !items.is_empty() => {
                    self.position += 1;
                    break;
                }
                Some(_) => {}
            }
            let item = self.class_item()?;
            // A range `a-b`, unless the dash is the last character of the class.
            if self.peek() == Some('-')
                && self.chars.get(self.position + 1) != Some(&']')
                && self.chars.get(self.position + 1).is_some()
            {
                self.position += 1;
                let end = self.class_item()?;
                match (item, end) {
                    (ClassItem::Char(start), ClassItem::Char(end)) => {
                        if start > end {
                            return Err(DialectError {
                                position,
                                what: "a class range whose start is above its end",
                            });
                        }
                        items.push(ClassItem::Range(start, end));
                    }
                    _ => {
                        return Err(DialectError {
                            position,
                            what: "a class range that is not two literal code points",
                        })
                    }
                }
            } else {
                items.push(item);
            }
        }
        if items.is_empty() {
            return Err(DialectError {
                position,
                what: "an empty class",
            });
        }
        Ok(Node::Class { negated, items })
    }

    fn class_item(&mut self) -> Result<ClassItem, DialectError> {
        let position = self.position;
        match self.next() {
            None => Err(self.error("a class that is not closed")),
            Some('\\') => match self.escape(position)? {
                Escaped::Char(ch) => Ok(ClassItem::Char(ch)),
                Escaped::Class(class) => Ok(ClassItem::AsciiClass(class)),
            },
            Some(ch) => Ok(ClassItem::Char(ch)),
        }
    }
}

enum Escaped {
    Char(char),
    Class(AsciiClass),
}

/// The native form of a node, for the `regex` crate.
fn translate_node(node: &Node) -> String {
    match node {
        Node::Literal(ch) => escape_literal(*ch),
        Node::AnyExceptNewline => "[^\\n]".to_string(),
        Node::Class { negated, items } => {
            let mut out = String::from("[");
            if *negated {
                out.push('^');
            }
            for item in items {
                match item {
                    ClassItem::Char(ch) => out.push_str(&escape_class_char(*ch)),
                    ClassItem::Range(start, end) => {
                        out.push_str(&escape_class_char(*start));
                        out.push('-');
                        out.push_str(&escape_class_char(*end));
                    }
                    ClassItem::AsciiClass(class) => out.push_str(class.native()),
                }
            }
            out.push(']');
            out
        }
        Node::Group { capturing, node } => {
            if *capturing {
                format!("({})", translate_node(node))
            } else {
                format!("(?:{})", translate_node(node))
            }
        }
        Node::Concat(items) => {
            if items.is_empty() {
                // An edge anchor was dropped: the branch matches the empty value.
                String::new()
            } else {
                items.iter().map(translate_node).collect()
            }
        }
        Node::Alt(branches) => branches
            .iter()
            .map(translate_node)
            .collect::<Vec<String>>()
            .join("|"),
        Node::Repeat { node, min, max } => {
            let inner = match node.as_ref() {
                Node::Literal(_) | Node::AnyExceptNewline | Node::Class { .. } => {
                    translate_node(node)
                }
                Node::Group { capturing, .. } if *capturing => translate_node(node),
                other => format!("(?:{})", translate_node(other)),
            };
            match (min, max) {
                (0, Some(1)) => format!("{inner}?"),
                (0, None) => format!("{inner}*"),
                (1, None) => format!("{inner}+"),
                (min, Some(max)) if min == max => format!("{inner}{{{min}}}"),
                (min, Some(max)) => format!("{inner}{{{min},{max}}}"),
                (min, None) => format!("{inner}{{{min},}}"),
            }
        }
    }
}

fn escape_literal(ch: char) -> String {
    match ch {
        '\n' => "\\n".to_string(),
        '\r' => "\\r".to_string(),
        '\t' => "\\t".to_string(),
        '\u{000B}' => "\\x0B".to_string(),
        '\u{000C}' => "\\x0C".to_string(),
        ch if (ch as u32) < 0x20 => format!("\\x{:02X}", ch as u32),
        ch if "\\.+*?()|[]{}^$#&-~".contains(ch) => format!("\\{ch}"),
        ch => ch.to_string(),
    }
}

fn escape_class_char(ch: char) -> String {
    match ch {
        ']' | '\\' | '^' | '-' | '[' => format!("\\{ch}"),
        '\n' => "\\n".to_string(),
        '\r' => "\\r".to_string(),
        '\t' => "\\t".to_string(),
        ch if (ch as u32) < 0x20 => format!("\\x{:02X}", ch as u32),
        ch => ch.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_documented_translations_are_the_native_ones() {
        let pattern = Pattern::compile("\\d+").unwrap();
        assert_eq!(pattern.native, "^(?:[0-9]+)\\z");
        let pattern = Pattern::compile(".").unwrap();
        assert_eq!(pattern.native, "^(?:[^\\n])\\z");
        let pattern = Pattern::compile("a.b").unwrap();
        assert_eq!(pattern.native, "^(?:a[^\\n]b)\\z");
        let pattern = Pattern::compile("\\w\\s").unwrap();
        assert_eq!(pattern.native, "^(?:[A-Za-z0-9_][\\t\\n\\x0B\\x0C\\r ])\\z");
    }

    #[test]
    fn ascii_classes_do_not_match_non_ascii_digits() {
        let pattern = Pattern::compile("\\d+").unwrap();
        assert!(pattern.is_match("4471"));
        assert!(
            !pattern.is_match("\u{0663}"),
            "an Arabic-Indic digit is not \\d"
        );
        let pattern = Pattern::compile("\\w+").unwrap();
        assert!(pattern.is_match("abc_123"));
        assert!(
            !pattern.is_match("é"),
            "a letter with a diacritic is not \\w"
        );
    }

    #[test]
    fn matching_is_against_the_whole_value() {
        let pattern = Pattern::compile("abc").unwrap();
        assert!(pattern.is_match("abc"));
        assert!(!pattern.is_match("xabc"));
        assert!(!pattern.is_match("abcx"));
        // A final newline does not make the match succeed.
        assert!(!pattern.is_match("abc\n"));
        // `.` is any code point except `\n`; `\r` is matched.
        let pattern = Pattern::compile("a.b").unwrap();
        assert!(pattern.is_match("axb"));
        assert!(pattern.is_match("a\rb"));
        assert!(!pattern.is_match("a\nb"));
    }

    #[test]
    fn the_edge_anchors_of_the_rulepack_are_accepted() {
        let pattern = Pattern::compile("^(0[1-9]|[12][0-9]|3[01]) (JAN|FEB) (\\d{4})$").unwrap();
        assert!(pattern.is_match("03 JAN 2024"));
        assert!(!pattern.is_match("3 JAN 2024"));
        assert_eq!(pattern.groups, 3);
        let captures = pattern.full_match("03 JAN 2024").unwrap();
        assert_eq!(captures[0].as_deref(), Some("03"));
        assert_eq!(captures[1].as_deref(), Some("JAN"));
        assert_eq!(captures[2].as_deref(), Some("2024"));
    }

    #[test]
    fn a_group_that_does_not_participate_is_none() {
        let pattern = Pattern::compile("(a)|(b)").unwrap();
        let captures = pattern.full_match("b").unwrap();
        assert_eq!(captures, vec![None, Some("b".to_string())]);
    }

    #[test]
    fn the_hyphen_rule_of_b_poor_is_in_the_dialect() {
        // The rule's `detect` pattern is not anchored: it is a containment
        // test, which is what a text rule that replaces occurrences needs.
        let pattern = Pattern::compile_detect(
            "[\\x{2010}\\x{2011}\\x{2012}\\x{2013}\\x{2014}\\x{2015}\\x{2212}\\x{FE58}\\x{FE63}\\x{FF0D}]",
        )
        .unwrap();
        assert!(!pattern.whole_value);
        assert_eq!(pattern.find("a\u{2013}b"), Some((1, 4)));
        assert_eq!(pattern.find("a-b"), None);
        // An anchored `detect` is matched against the whole value.
        let anchored = Pattern::compile_detect("^(a|b)$").unwrap();
        assert!(anchored.whole_value);
        assert!(anchored.is_match("a"));
        assert!(!anchored.is_match("ab"));
    }

    #[test]
    fn anything_outside_the_subset_is_refused() {
        for (pattern, what) in [
            ("a(?=b)", "lookaround, inline flags or a named group"),
            ("a(?!b)", "lookaround, inline flags or a named group"),
            ("(?<=a)b", "lookaround, inline flags or a named group"),
            ("(?i)abc", "lookaround, inline flags or a named group"),
            ("(a)\\1", "a backreference"),
            ("a*?b", "a lazy or possessive quantifier"),
            ("a++b", "a lazy or possessive quantifier"),
            ("\\p{L}", "an escape that is not in the dialect"),
            ("\\bword\\b", "an escape that is not in the dialect"),
            ("a{2,}", "a quantifier that is not {n} or {n,m}"),
            ("a{2,1}", "a quantifier whose maximum is below its minimum"),
            ("*a", "a quantifier without an atom"),
            ("a$b", "an anchor that is not at the end of the whole value"),
            (
                "a^b",
                "an anchor that is not at the start of the whole value",
            ),
            ("[a-", "a class that is not closed"),
            ("[z-a]", "a class range whose start is above its end"),
            ("a||b", "an empty branch or group"),
            ("(a", "a group that is not closed"),
        ] {
            let error = Pattern::compile(pattern).expect_err(pattern);
            assert_eq!(error.what, what, "{pattern}");
        }
    }

    #[test]
    fn alternation_quantifiers_and_classes_work() {
        let pattern = Pattern::compile("(?:ab|cd){2,3}[^a-c]+").unwrap();
        assert!(pattern.is_match("abcdx"));
        assert!(pattern.is_match("cdabcdxy"));
        assert!(!pattern.is_match("ab"));
        assert!(!pattern.is_match("abcd"));
        let pattern = Pattern::compile("a{3}").unwrap();
        assert!(pattern.is_match("aaa"));
        assert!(!pattern.is_match("aa"));
        assert!(!pattern.is_match("aaaa"));
    }

    #[test]
    fn a_pattern_of_the_dialect_never_reaches_the_engine_as_it_is() {
        // `\d` in the native engine would be Unicode; the translator makes the
        // ASCII class explicit, and `find` (used by detection rules) works on
        // the same compiled pattern.
        let pattern = Pattern::compile("\\d").unwrap();
        assert_eq!(pattern.native, "^(?:[0-9])\\z");
        let pattern = Pattern::compile("[\\d-]").unwrap();
        assert!(pattern.is_match("-"));
        assert!(pattern.is_match("7"));
    }
}
