//! The filter language. The query text is the only state: checkboxes and the AND/OR switch edit it.
//!
//! `module:CS3230 and (role:question or role:solution) and not status:old`

use std::fmt;

use crate::model::{AXES, Kind, Tags, axis};

#[derive(Clone, Debug, PartialEq)]
pub enum Expr {
    And(Vec<Expr>),
    Or(Vec<Expr>),
    Not(Box<Expr>),
    Tag { key: String, value: String },
    Text(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    And,
    Or,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tick {
    Off,
    /// Used somewhere inside brackets or after `not`.
    Partial,
    On,
}

/// Keys that are not categories: what the item is, its file type, and its state.
pub const EXTRA_KEYS: [&str; 3] = ["kind", "type", "is"];
pub const STATES: [(&str, &str); 3] = [
    ("untagged", "No tags yet"),
    ("incomplete", "Lacks a required tag"),
    ("missing", "Tagged, but not in the folder"),
];
/// `role:none` finds items without any role.
pub const NONE: &str = "none";

/// What a query is tested against.
pub struct Subject<'a> {
    pub name: &'a str,
    pub kind: Kind,
    pub tags: &'a Tags,
    pub states: &'a [&'static str],
}

pub fn extension(name: &str) -> String {
    match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => ext.to_lowercase(),
        _ => String::new(),
    }
}

impl Expr {
    pub fn tag(key: &str, value: &str) -> Expr {
        Expr::Tag { key: key.to_owned(), value: value.to_owned() }
    }

    pub fn matches(&self, s: &Subject) -> bool {
        match self {
            Expr::And(xs) => xs.iter().all(|x| x.matches(s)),
            Expr::Or(xs) => xs.iter().any(|x| x.matches(s)),
            Expr::Not(x) => !x.matches(s),
            Expr::Text(t) => s.name.to_lowercase().contains(&t.to_lowercase()),
            Expr::Tag { key, value } => match key.as_str() {
                "kind" => s.kind.key().eq_ignore_ascii_case(value),
                "type" => s.kind == Kind::File && extension(s.name).eq_ignore_ascii_case(value),
                "is" => s.states.iter().any(|x| x.eq_ignore_ascii_case(value)),
                _ => {
                    let held = s.tags.get(key);
                    if value.eq_ignore_ascii_case(NONE) {
                        held.is_none_or(|v| v.is_empty())
                    } else {
                        held.is_some_and(|v| v.iter().any(|x| x.to_lowercase() == value.to_lowercase()))
                    }
                }
            },
        }
    }

    fn is_tag(&self, k: &str, v: &str) -> bool {
        matches!(self, Expr::Tag { key, value } if key == k && value.to_lowercase() == v.to_lowercase())
    }

    fn mentions(&self, k: &str, v: &str) -> bool {
        match self {
            Expr::And(xs) | Expr::Or(xs) => xs.iter().any(|x| x.mentions(k, v)),
            Expr::Not(x) => x.mentions(k, v),
            _ => self.is_tag(k, v),
        }
    }

    fn write(&self, f: &mut fmt::Formatter, outermost: bool) -> fmt::Result {
        let (items, word) = match self {
            Expr::And(xs) => (xs, " and "),
            Expr::Or(xs) => (xs, " or "),
            Expr::Not(x) => {
                f.write_str("not ")?;
                return x.write(f, false);
            }
            Expr::Tag { key, value } => return write!(f, "{key}:{}", quote(value)),
            Expr::Text(t) => return f.write_str(&quote(t)),
        };
        if !outermost {
            f.write_str("(")?;
        }
        for (i, x) in items.iter().enumerate() {
            if i > 0 {
                f.write_str(word)?;
            }
            x.write(f, false)?;
        }
        if !outermost {
            f.write_str(")")?;
        }
        Ok(())
    }
}

impl fmt::Display for Expr {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        self.write(f, true)
    }
}

pub fn print(query: &Option<Expr>) -> String {
    query.as_ref().map(Expr::to_string).unwrap_or_default()
}

fn quote(text: &str) -> String {
    let plain = !text.is_empty()
        && !text.chars().any(|c| c.is_whitespace() || matches!(c, '(' | ')' | '"' | ':'))
        && !["and", "or", "not"].contains(&text.to_lowercase().as_str());
    if plain { text.to_owned() } else { format!("\"{}\"", text.replace('"', "")) }
}

// ---- Checkbox and switch edits ----

/// The outermost connector, if there is one.
pub fn mode(query: &Option<Expr>) -> Option<Mode> {
    match query {
        Some(Expr::And(_)) => Some(Mode::And),
        Some(Expr::Or(_)) => Some(Mode::Or),
        _ => None,
    }
}

pub fn tick(query: &Option<Expr>, key: &str, value: &str) -> Tick {
    let Some(q) = query else { return Tick::Off };
    let on = match q {
        Expr::And(xs) | Expr::Or(xs) => xs.iter().any(|x| x.is_tag(key, value)),
        _ => q.is_tag(key, value),
    };
    match (on, q.mentions(key, value)) {
        (true, _) => Tick::On,
        (false, true) => Tick::Partial,
        _ => Tick::Off,
    }
}

/// Adds or removes a tag at the outermost level. `switch` is used when there is no connector yet.
pub fn set_tick(query: Option<Expr>, key: &str, value: &str, on: bool, switch: Mode) -> Option<Expr> {
    if on {
        let tag = Expr::tag(key, value);
        return Some(match query {
            None => tag,
            Some(q) if tick(&Some(q.clone()), key, value) == Tick::On => q,
            Some(Expr::And(mut xs)) => {
                xs.push(tag);
                Expr::And(xs)
            }
            Some(Expr::Or(mut xs)) => {
                xs.push(tag);
                Expr::Or(xs)
            }
            Some(q) => match switch {
                Mode::And => Expr::And(vec![q, tag]),
                Mode::Or => Expr::Or(vec![q, tag]),
            },
        });
    }
    let shrink = |mut xs: Vec<Expr>, wrap: fn(Vec<Expr>) -> Expr| {
        xs.retain(|x| !x.is_tag(key, value));
        match xs.len() {
            0 => None,
            1 => xs.pop(),
            _ => Some(wrap(xs)),
        }
    };
    match query? {
        Expr::And(xs) => shrink(xs, Expr::And),
        Expr::Or(xs) => shrink(xs, Expr::Or),
        q if q.is_tag(key, value) => None,
        q => Some(q),
    }
}

/// Changes the outermost connector. A query without brackets has only that one.
pub fn set_mode(query: Option<Expr>, to: Mode) -> Option<Expr> {
    query.map(|q| match (q, to) {
        (Expr::And(xs) | Expr::Or(xs), Mode::And) => Expr::And(xs),
        (Expr::And(xs) | Expr::Or(xs), Mode::Or) => Expr::Or(xs),
        (q, _) => q,
    })
}

// ---- Parsing ----

#[derive(Clone, Debug, PartialEq)]
enum Token {
    Open,
    Close,
    And,
    Or,
    Not,
    Term(Expr),
}

fn tokens(text: &str) -> Result<Vec<Token>, String> {
    let mut out = Vec::new();
    let mut it = text.chars().peekable();
    while let Some(&c) = it.peek() {
        match c {
            c if c.is_whitespace() => {
                it.next();
            }
            '(' => {
                it.next();
                out.push(Token::Open);
            }
            ')' => {
                it.next();
                out.push(Token::Close);
            }
            _ => {
                // A term is a run of plain text and quoted parts: role:question, "week 5", topic:"dynamic programming"
                let (mut key, mut word, mut quoted) = (None::<String>, String::new(), false);
                while let Some(&c) = it.peek() {
                    match c {
                        '"' => {
                            it.next();
                            quoted = true;
                            loop {
                                match it.next() {
                                    Some('"') => break,
                                    Some(c) => word.push(c),
                                    None => return Err("A quotation mark is not closed".into()),
                                }
                            }
                        }
                        ':' if key.is_none() && !quoted => {
                            it.next();
                            key = Some(std::mem::take(&mut word));
                        }
                        c if c.is_whitespace() || c == '(' || c == ')' => break,
                        c => {
                            it.next();
                            word.push(c);
                        }
                    }
                }
                out.push(term(key, word, quoted)?);
            }
        }
    }
    Ok(out)
}

fn term(key: Option<String>, word: String, quoted: bool) -> Result<Token, String> {
    let Some(key) = key else {
        return Ok(match word.to_lowercase().as_str() {
            "and" if !quoted => Token::And,
            "or" if !quoted => Token::Or,
            "not" if !quoted => Token::Not,
            "" => return Err("Empty quotation marks".into()),
            _ => Token::Term(Expr::Text(word)),
        });
    };
    let key = key.to_lowercase();
    if axis(&key).is_none() && !EXTRA_KEYS.contains(&key.as_str()) {
        let known: Vec<_> = AXES.iter().map(|a| a.key).chain(EXTRA_KEYS).collect();
        return Err(format!("There is no category \"{key}\". Use {}", known.join(", ")));
    }
    if word.is_empty() {
        return Err(format!("\"{key}:\" needs a value"));
    }
    Ok(Token::Term(Expr::Tag { key, value: word }))
}

struct Parser {
    tokens: Vec<Token>,
    at: usize,
}

impl Parser {
    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.at)
    }

    fn take(&mut self, t: &Token) -> bool {
        let hit = self.peek() == Some(t);
        self.at += usize::from(hit);
        hit
    }

    fn or(&mut self) -> Result<Expr, String> {
        let mut xs = vec![self.and()?];
        while self.take(&Token::Or) {
            xs.push(self.and()?);
        }
        Ok(if xs.len() == 1 { xs.remove(0) } else { Expr::Or(xs) })
    }

    fn and(&mut self) -> Result<Expr, String> {
        let mut xs = vec![self.not()?];
        loop {
            // Two terms side by side mean "and".
            let explicit = self.take(&Token::And);
            if explicit || matches!(self.peek(), Some(Token::Open | Token::Not | Token::Term(_))) {
                xs.push(self.not()?);
            } else {
                break;
            }
        }
        Ok(if xs.len() == 1 { xs.remove(0) } else { Expr::And(xs) })
    }

    fn not(&mut self) -> Result<Expr, String> {
        let token = self.peek().cloned();
        self.at += 1;
        match token {
            Some(Token::Not) => Ok(Expr::Not(Box::new(self.not()?))),
            Some(Token::Term(e)) => Ok(e),
            Some(Token::Open) => {
                let inner = self.or()?;
                if self.take(&Token::Close) { Ok(inner) } else { Err("A bracket is not closed".into()) }
            }
            Some(Token::Close) => Err("There is an extra closing bracket".into()),
            Some(Token::And) => Err("\"and\" needs something on both sides".into()),
            Some(Token::Or) => Err("\"or\" needs something on both sides".into()),
            None => Err("The query is not finished".into()),
        }
    }
}

pub fn parse(text: &str) -> Result<Option<Expr>, String> {
    let tokens = tokens(text)?;
    if tokens.is_empty() {
        return Ok(None);
    }
    let mut p = Parser { tokens, at: 0 };
    let e = p.or()?;
    match p.peek() {
        None => Ok(Some(e)),
        Some(Token::Close) => Err("There is an extra closing bracket".into()),
        Some(_) => Err("The query could not be read".into()),
    }
}

/// Points out a value that a fixed category does not have, which is usually a typing mistake.
pub fn hint(query: &Option<Expr>) -> Option<String> {
    fn walk(e: &Expr) -> Option<String> {
        match e {
            Expr::And(xs) | Expr::Or(xs) => xs.iter().find_map(walk),
            Expr::Not(x) => walk(x),
            Expr::Text(_) => None,
            Expr::Tag { key, value } => {
                let known: Vec<&str> = match key.as_str() {
                    "type" => return None,
                    "kind" => Kind::ALL.map(Kind::key).to_vec(),
                    "is" => STATES.map(|s| s.0).to_vec(),
                    k => {
                        let a = axis(k)?;
                        if !a.is_fixed() {
                            return None;
                        }
                        a.values.iter().map(|v| v.0).chain([NONE]).collect()
                    }
                };
                let v = value.to_lowercase();
                (!known.contains(&v.as_str()))
                    .then(|| format!("{key} has no value \"{value}\". Use {}", known.join(", ")))
            }
        }
    }
    query.as_ref().and_then(walk)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::tags;

    fn hit(q: &str, name: &str, t: &[(&str, &str)]) -> bool {
        let tags = tags(t);
        let s = Subject { name, kind: Kind::File, tags: &tags, states: &[] };
        parse(q).unwrap().is_none_or(|e| e.matches(&s))
    }

    fn edit(q: &str, k: &str, v: &str, on: bool, m: Mode) -> String {
        print(&set_tick(parse(q).unwrap(), k, v, on, m))
    }

    #[test]
    fn mixed_and_or_not() {
        let q = "module:CS3230 and (role:question or role:solution) and not status:old";
        assert!(hit(q, "a.pdf", &[("module", "CS3230"), ("role", "solution")]));
        assert!(!hit(q, "a.pdf", &[("module", "CS3230"), ("role", "notes")]));
        assert!(!hit(q, "a.pdf", &[("module", "CS3230"), ("role", "solution"), ("status", "old")]));
        assert_eq!(print(&parse(q).unwrap()), q);
    }

    #[test]
    fn and_binds_tighter_than_or() {
        assert_eq!(
            parse("role:notes or role:question and module:X").unwrap(),
            parse("role:notes or (role:question and module:X)").unwrap()
        );
        assert_eq!(parse("a b").unwrap(), parse("a and b").unwrap());
    }

    #[test]
    fn several_values_in_one_category() {
        let both = [("role", "question"), ("role", "solution")];
        assert!(hit("role:question and role:solution", "a", &both));
        assert!(!hit("role:question and role:solution", "a", &both[..1]));
        assert!(hit("role:question or role:solution", "a", &both[..1]));
    }

    #[test]
    fn names_types_and_missing_tags() {
        assert!(hit("midterm", "CS3230_Midterm2526S1.pdf", &[]));
        assert!(hit("type:PDF role:none", "a.pdf", &[]));
        assert!(!hit("role:none", "a.pdf", &[("role", "notes")]));
        assert!(hit("topic:\"dynamic programming\"", "a", &[("topic", "Dynamic Programming")]));
        assert!(hit("", "anything", &[]));
    }

    #[test]
    fn printing_reads_back_the_same() {
        for q in [
            "not (a or b)",
            "(a or b) and (c or d)",
            "topic:\"dynamic programming\" or \"and\"",
            "not not a",
            "a and (b and c)",
            "\"x:y\"",
        ] {
            let e = parse(q).unwrap();
            assert_eq!(parse(&print(&e)).unwrap(), e, "{q}");
        }
    }

    #[test]
    fn mistakes_are_explained() {
        for q in ["(a", "a)", "a and", "or a", "role:", "colour:red", "\"open", "()", "not"] {
            assert!(parse(q).is_err(), "{q}");
        }
        assert!(hint(&parse("role:qestion").unwrap()).is_some());
        assert!(hint(&parse("role:question topic:anything").unwrap()).is_none());
    }

    #[test]
    fn ticking_follows_the_switch() {
        assert_eq!(edit("", "role", "notes", true, Mode::And), "role:notes");
        assert_eq!(edit("role:notes", "module", "CS3230", true, Mode::And), "role:notes and module:CS3230");
        assert_eq!(edit("role:notes", "module", "CS3230", true, Mode::Or), "role:notes or module:CS3230");
        assert_eq!(edit("a or b", "role", "notes", true, Mode::And), "a or b or role:notes");
        assert_eq!(edit("role:notes and a", "role", "notes", false, Mode::And), "a");
        assert_eq!(edit("role:notes", "role", "notes", false, Mode::And), "");
        assert_eq!(edit("role:notes and a", "role", "notes", true, Mode::And), "role:notes and a");
    }

    #[test]
    fn hand_edited_brackets_survive() {
        let q = "module:CS3230 and (role:question or role:solution)";
        assert_eq!(edit(q, "status", "current", true, Mode::And), format!("{q} and status:current"));
        assert_eq!(edit(q, "role", "question", false, Mode::And), q);
        let e = parse(q).unwrap();
        assert_eq!(tick(&e, "module", "CS3230"), Tick::On);
        assert_eq!(tick(&e, "role", "question"), Tick::Partial);
        assert_eq!(tick(&e, "role", "notes"), Tick::Off);
        assert_eq!(print(&set_mode(e, Mode::Or)), "module:CS3230 or (role:question or role:solution)");
    }

    #[test]
    fn the_switch_flips_every_connector() {
        let e = parse("role:notes and module:X and type:pdf").unwrap();
        let e = set_mode(e, Mode::Or);
        assert_eq!(print(&e), "role:notes or module:X or type:pdf");
        assert_eq!(print(&set_mode(e, Mode::And)), "role:notes and module:X and type:pdf");
    }
}
