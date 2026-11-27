//! Text KeyValues (VDF) reader/writer for Steam files such as `localconfig.vdf`.
//!
//! Output follows Steam's own formatting (tab indentation, quoted keys and
//! values), so an unchanged file written by Steam round-trips byte-identically.

/// A VDF value: a string or an ordered map that preserves key order and duplicates.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Value {
    /// Leaf string.
    Str(String),
    /// Ordered key/value pairs; keys may repeat.
    Map(Vec<(String, Value)>),
}

/// Error raised when parsing VDF text.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum VdfError {
    /// A `[` conditional had no closing `]`.
    #[error("unterminated conditional")]
    UnterminatedConditional,
    /// A quoted string had no closing quote.
    #[error("unterminated string")]
    UnterminatedString,
    /// `{` appeared without a preceding key.
    #[error("'{{' without key")]
    BraceWithoutKey,
    /// `}` appeared at top level or after a dangling key.
    #[error("unbalanced '}}'")]
    UnbalancedClose,
    /// Input ended inside a block or after a key.
    #[error("unexpected end of file")]
    UnexpectedEof,
}

enum Token {
    Open,
    Close,
    Str(String),
}

fn tokenize(text: &str) -> Result<Vec<Token>, VdfError> {
    let chars: Vec<char> = text.chars().collect();
    let n = chars.len();
    let mut i = 0;
    let mut out = Vec::new();
    while i < n {
        let c = chars[i];
        if matches!(c, ' ' | '\t' | '\r' | '\n' | '\u{feff}') {
            i += 1;
        } else if c == '/' && chars.get(i + 1) == Some(&'/') {
            while i < n && chars[i] != '\n' {
                i += 1;
            }
        } else if c == '{' {
            out.push(Token::Open);
            i += 1;
        } else if c == '}' {
            out.push(Token::Close);
            i += 1;
        } else if c == '[' {
            match chars[i..].iter().position(|&x| x == ']') {
                Some(off) => i += off + 1,
                None => return Err(VdfError::UnterminatedConditional),
            }
        } else if c == '"' {
            i += 1;
            let mut s = String::new();
            loop {
                let Some(&c) = chars.get(i) else {
                    return Err(VdfError::UnterminatedString);
                };
                if c == '\\' {
                    let esc = match chars.get(i + 1) {
                        Some('n') => Some('\n'),
                        Some('t') => Some('\t'),
                        Some('\\') => Some('\\'),
                        Some('"') => Some('"'),
                        _ => None,
                    };
                    if let Some(e) = esc {
                        s.push(e);
                        i += 2;
                        continue;
                    }
                }
                i += 1;
                if c == '"' {
                    break;
                }
                s.push(c);
            }
            out.push(Token::Str(s));
        } else {
            let start = i;
            while i < n && !matches!(chars[i], ' ' | '\t' | '\r' | '\n' | '{' | '}' | '"') {
                i += 1;
            }
            out.push(Token::Str(chars[start..i].iter().collect()));
        }
    }
    Ok(out)
}

/// Parse VDF text into a root [`Value::Map`]. Conditionals like `[$WIN32]` are ignored.
pub fn parse(text: &str) -> Result<Value, VdfError> {
    // Stack of (key that opened the block, entries collected so far).
    let mut stack: Vec<(String, Vec<(String, Value)>)> = vec![(String::new(), Vec::new())];
    let mut pending: Option<String> = None;
    for token in tokenize(text)? {
        match token {
            Token::Open => {
                let key = pending.take().ok_or(VdfError::BraceWithoutKey)?;
                stack.push((key, Vec::new()));
            }
            Token::Close => {
                if stack.len() == 1 || pending.is_some() {
                    return Err(VdfError::UnbalancedClose);
                }
                let (key, entries) = stack.pop().ok_or(VdfError::UnbalancedClose)?;
                let parent = stack.last_mut().ok_or(VdfError::UnbalancedClose)?;
                parent.1.push((key, Value::Map(entries)));
            }
            Token::Str(s) => match pending.take() {
                None => pending = Some(s),
                Some(key) => {
                    let top = stack.last_mut().ok_or(VdfError::UnexpectedEof)?;
                    top.1.push((key, Value::Str(s)));
                }
            },
        }
    }
    if stack.len() != 1 || pending.is_some() {
        return Err(VdfError::UnexpectedEof);
    }
    let (_, entries) = stack.pop().ok_or(VdfError::UnexpectedEof)?;
    Ok(Value::Map(entries))
}

fn quote(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn walk(entries: &[(String, Value)], depth: usize, out: &mut String) {
    let indent = "\t".repeat(depth);
    for (key, value) in entries {
        match value {
            Value::Map(children) => {
                out.push_str(&format!("{indent}{}\n{indent}{{\n", quote(key)));
                walk(children, depth + 1, out);
                out.push_str(&format!("{indent}}}\n"));
            }
            Value::Str(s) => out.push_str(&format!("{indent}{}\t\t{}\n", quote(key), quote(s))),
        }
    }
}

/// Serialize a value in Steam's own layout. A top-level string yields an empty string.
pub fn dump(value: &Value) -> String {
    let mut out = String::new();
    if let Value::Map(entries) = value {
        walk(entries, 0, &mut out);
    }
    out
}

impl Value {
    /// The string content, if this is a string.
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Value::Str(s) => Some(s),
            Value::Map(_) => None,
        }
    }
}

fn position_ci(entries: &[(String, Value)], key: &str) -> Option<usize> {
    entries.iter().position(|(k, _)| k == key).or_else(|| {
        entries
            .iter()
            .position(|(k, _)| k.eq_ignore_ascii_case(key))
    })
}

/// Case-insensitive child lookup (Steam is inconsistent: `apps`/`Apps`); first match wins.
pub fn get_ci<'a>(node: &'a Value, key: &str) -> Option<&'a Value> {
    match node {
        Value::Map(entries) => position_ci(entries, key).map(|i| &entries[i].1),
        Value::Str(_) => None,
    }
}

/// Case-insensitive lookup of a child that is a map.
pub fn child_ci<'a>(node: &'a Value, key: &str) -> Option<&'a Value> {
    get_ci(node, key).filter(|v| matches!(v, Value::Map(_)))
}

/// Return the case-insensitively matching child map mutably, creating it (or
/// replacing a non-map value, or a non-map `node`) when absent.
pub fn child_ci_mut<'a>(node: &'a mut Value, key: &str) -> &'a mut Value {
    if !matches!(node, Value::Map(_)) {
        *node = Value::Map(Vec::new());
    }
    let entries = match node {
        Value::Map(entries) => entries,
        Value::Str(_) => unreachable!("node was just made a map"),
    };
    let idx = match position_ci(entries, key) {
        Some(i) => {
            if !matches!(entries[i].1, Value::Map(_)) {
                entries[i].1 = Value::Map(Vec::new());
            }
            i
        }
        None => {
            entries.push((key.to_owned(), Value::Map(Vec::new())));
            entries.len() - 1
        }
    };
    &mut entries[idx].1
}

/// Set a child case-insensitively: replaces the first match (keeping its key
/// spelling) or appends. A non-map `node` becomes an empty map first.
pub fn set_ci(node: &mut Value, key: &str, value: Value) {
    if !matches!(node, Value::Map(_)) {
        *node = Value::Map(Vec::new());
    }
    if let Value::Map(entries) = node {
        match position_ci(entries, key) {
            Some(i) => entries[i].1 = value,
            None => entries.push((key.to_owned(), value)),
        }
    }
}
