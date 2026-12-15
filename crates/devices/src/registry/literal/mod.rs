//! The index fields of a definition script read from its text, without running it: the literal
//! `model`, `zigbee_model`, `fingerprint` and white labels' `fingerprint` of every top-level
//! `device(#{..})` call.
//!
//! The build script indexes the bundled scripts with it (`build.rs` includes this file, so it
//! uses only `std`) and writes the index as Rust ([`rust`]); a directory's scripts are evaluated
//! with Rhai instead. What it can't read as a literal (a function call, a constant, `device(..)`
//! inside a function) is a [`NotLiteral`], and the build fails. The other fields are skipped:
//! only their brackets, strings and comments are followed.

/// The fields of `device(#{..})` the index keeps.
const INDEX_FIELDS: [&str; 4] = ["model", "zigbee_model", "fingerprint", "white_label"];

/// Why a script's index can't be read from its text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotLiteral {
    /// Byte offset of the problem in the script
    pub offset: usize,
    pub reason: String,
}

impl NotLiteral {
    /// The line (from 1) of the problem in `source`.
    pub fn line(&self, source: &str) -> usize {
        let before = source
            .as_bytes()
            .get(..self.offset)
            .unwrap_or(source.as_bytes());
        before.iter().filter(|b| **b == b'\n').count() + 1
    }
}

mod lexer;
pub mod rust;
#[cfg(test)]
mod tests;

use lexer::{Kind, Lexer, Token};

type Result<T> = std::result::Result<T, NotLiteral>;

/// The index fields of every top-level `device(#{..})` call of `source`, in order, as JSON
/// (`white_label` entries keep only their `fingerprint`).
#[cfg(test)]
fn index_json(source: &str) -> Result<String> {
    let mut out = String::new();
    Value::Array(definitions(source)?).write_json(&mut out);
    Ok(out)
}

/// The index fields of every top-level `device(#{..})` call of `source`, in order, each a map
/// (`white_label` entries keep only their `fingerprint`).
pub fn definitions(source: &str) -> Result<Vec<Value>> {
    let tokens = Lexer::new(source).tokens()?;
    let mut definitions = vec![];
    let mut depth = 0usize;
    for (i, t) in tokens.iter().enumerate() {
        if is_device_call(&tokens, i) {
            if depth > 0 {
                return Err(t.not_literal("device(..) is called inside a block or expression"));
            }
            definitions.push(definition(&tokens, i)?);
        }
        match t.text {
            "(" | "[" | "{" | "#{" => depth += 1,
            ")" | "]" | "}" if t.kind == Kind::Punct => {
                depth = depth
                    .checked_sub(1)
                    .ok_or_else(|| t.not_literal("unbalanced brackets"))?;
            }
            _ => {}
        }
    }
    Ok(definitions)
}

/// `device` followed by `(`, not a method (`x.device(`) or a module's function (`m::device(`).
fn is_device_call(tokens: &[Token], i: usize) -> bool {
    let prev = i.checked_sub(1).and_then(|p| tokens.get(p));
    tokens[i].kind == Kind::Ident
        && tokens[i].text == "device"
        && tokens.get(i + 1).is_some_and(|t| t.is("("))
        && !prev.is_some_and(|p| p.is(".") || p.is("::"))
}

/// The index fields of the `device(#{..})` call at `call`.
fn definition(tokens: &[Token], call: usize) -> Result<Value> {
    let open = call + 2;
    let arg = tokens.get(open).filter(|t| t.is("#{"));
    let arg =
        arg.ok_or_else(|| tokens[call].not_literal("device(..) takes no map literal #{..}"))?;
    let close = matching(tokens, open)?;
    if !tokens.get(close + 1).is_some_and(|t| t.is(")")) {
        return Err(arg.not_literal("device(#{..}) has more than one argument"));
    }
    let mut fields = vec![];
    for (key, range) in map_fields(tokens, open, close)? {
        if INDEX_FIELDS.contains(&key.as_str()) {
            let value = if key == "white_label" {
                white_labels(tokens, range)?
            } else {
                value(tokens, range)?
            };
            fields.push((key, value));
        }
    }
    Ok(Value::Map(fields))
}

/// The `[#{..}, ..]` of `white_label`, each entry with only its `fingerprint`.
fn white_labels(tokens: &[Token], (start, end): (usize, usize)) -> Result<Value> {
    let first = &tokens[start];
    if !first.is("[") || matching(tokens, start)? + 1 != end {
        return Err(first.not_literal("white_label is not a list literal [..]"));
    }
    let mut labels = vec![];
    let mut k = start + 1;
    while k < end - 1 {
        let t = &tokens[k];
        if !t.is("#{") {
            return Err(t.not_literal("a white label is not a map literal #{..}"));
        }
        let close = matching(tokens, k)?;
        let mut label = vec![];
        for (key, range) in map_fields(tokens, k, close)? {
            if key == "fingerprint" {
                label.push((key, value(tokens, range)?));
            }
        }
        labels.push(Value::Map(label));
        k = close + 1;
        match tokens.get(k) {
            Some(t) if t.is(",") => k += 1,
            Some(t) if t.is("]") => {}
            Some(t) => return Err(t.not_literal("a white label is not a map literal #{..}")),
            None => return Err(first.not_literal("unterminated list")),
        }
    }
    Ok(Value::Array(labels))
}

/// The keys of the map literal from `open` (`#{`) to `close` (`}`) and the token ranges of their
/// values. Only the map's own keys are found: a key is a name or string followed by `:` at the
/// map's level, after `#{` or `,` (Rhai has no other `:`; a closure's `|a, b|` has none).
fn map_fields(
    tokens: &[Token],
    open: usize,
    close: usize,
) -> Result<Vec<(String, (usize, usize))>> {
    let mut fields: Vec<(String, (usize, usize))> = vec![];
    let (mut depth, mut expect_key, mut k) = (0usize, true, open + 1);
    while k < close {
        let t = &tokens[k];
        let is_key = depth == 0
            && expect_key
            && matches!(t.kind, Kind::Ident | Kind::Str)
            && tokens.get(k + 1).is_some_and(|n| n.is(":"));
        if is_key {
            if let Some(last) = fields.last_mut() {
                last.1.1 = k - 1; // the `,` before this key
            }
            let key = match t.kind {
                Kind::Str => decode_string(t.text).ok_or_else(|| t.not_literal("invalid key"))?,
                _ => t.text.to_string(),
            };
            fields.push((key, (k + 2, close)));
            expect_key = false;
            k += 2;
            continue;
        }
        match t.text {
            "(" | "[" | "{" | "#{" => depth += 1,
            ")" | "]" | "}" if t.kind == Kind::Punct => depth = depth.saturating_sub(1),
            _ => {}
        }
        expect_key = depth == 0 && t.is(",");
        k += 1;
    }
    // a trailing `,`
    if let Some(last) = fields.last_mut()
        && last.1.1 > last.1.0
        && tokens[last.1.1 - 1].is(",")
    {
        last.1.1 -= 1;
    }
    Ok(fields)
}

/// The index of the bracket closing the one at `open`.
fn matching(tokens: &[Token], open: usize) -> Result<usize> {
    let mut depth = 0usize;
    for (k, t) in tokens.iter().enumerate().skip(open) {
        if t.kind != Kind::Punct {
            continue;
        }
        match t.text {
            "(" | "[" | "{" | "#{" => depth += 1,
            ")" | "]" | "}" => {
                depth -= 1;
                if depth == 0 {
                    return Ok(k);
                }
            }
            _ => {}
        }
    }
    Err(tokens[open].not_literal("unbalanced brackets"))
}

/// The literal value filling the token range exactly.
fn value(tokens: &[Token], (start, end): (usize, usize)) -> Result<Value> {
    let Some(first) = tokens.get(start).filter(|_| start < end) else {
        let at = tokens.get(start.saturating_sub(1)).map_or(0, |t| t.at);
        return Err(NotLiteral {
            offset: at,
            reason: "a field without a value".into(),
        });
    };
    let (value, next) = literal(tokens, start)?;
    match tokens.get(next) {
        _ if next == end => Ok(value),
        Some(t) => Err(t.not_literal(format!("`{}` after a literal", t.text))),
        None => Err(first.not_literal("not a literal")),
    }
}

/// The literal starting at token `k`, and the index after it.
fn literal(tokens: &[Token], k: usize) -> Result<(Value, usize)> {
    let t = tokens
        .get(k)
        .ok_or_else(|| tokens[k - 1].not_literal("missing value"))?;
    let not_literal = || {
        t.not_literal(format!(
            "`{}` is not a literal (a string, number, boolean, list or map)",
            t.text
        ))
    };
    match t.kind {
        Kind::Str => {
            let s = decode_string(t.text).ok_or_else(|| t.not_literal("unsupported escape"))?;
            Ok((Value::Str(s), k + 1))
        }
        Kind::Number => Ok((number(t)?, k + 1)),
        Kind::Ident if t.text == "true" || t.text == "false" => {
            Ok((Value::Bool(t.text == "true"), k + 1))
        }
        Kind::Punct if t.text == "-" => match tokens.get(k + 1) {
            Some(n) if n.kind == Kind::Number => match number(n)? {
                Value::Int(i) => Ok((Value::Int(-i), k + 2)),
                Value::Float(f) => Ok((Value::Float(-f), k + 2)),
                _ => Err(not_literal()),
            },
            _ => Err(not_literal()),
        },
        Kind::Punct if t.text == "[" => {
            let mut items = vec![];
            let mut k = k + 1;
            loop {
                if tokens.get(k).is_some_and(|t| t.is("]")) {
                    return Ok((Value::Array(items), k + 1));
                }
                let (item, next) = literal(tokens, k)?;
                items.push(item);
                k = separator(tokens, next, "]")?;
            }
        }
        Kind::Punct if t.text == "#{" => {
            let mut fields = vec![];
            let mut k = k + 1;
            loop {
                let key = tokens
                    .get(k)
                    .ok_or_else(|| t.not_literal("unterminated map"))?;
                if key.is("}") {
                    return Ok((Value::Map(fields), k + 1));
                }
                let name = match key.kind {
                    Kind::Ident => key.text.to_string(),
                    Kind::Str => {
                        decode_string(key.text).ok_or_else(|| key.not_literal("invalid key"))?
                    }
                    _ => return Err(key.not_literal("a map key must be a name or a string")),
                };
                if !tokens.get(k + 1).is_some_and(|t| t.is(":")) {
                    return Err(key.not_literal("a map key without `:`"));
                }
                let (item, next) = literal(tokens, k + 2)?;
                fields.push((name, item));
                k = separator(tokens, next, "}")?;
            }
        }
        _ => Err(not_literal()),
    }
}

/// After an item of a list or map: the index of the next item (after a `,`) or of `close`.
fn separator(tokens: &[Token], k: usize, close: &str) -> Result<usize> {
    match tokens.get(k) {
        Some(t) if t.is(",") => Ok(k + 1),
        Some(t) if t.is(close) => Ok(k),
        Some(t) => Err(t.not_literal(format!("`{}` after a literal", t.text))),
        None => Err(tokens[k - 1].not_literal("unterminated literal")),
    }
}

/// A Rhai integer (`10`, `0x0104`, `0b1`, `0o7`, `1_000`) or float (`1.5`, `1e3`).
fn number(t: &Token) -> Result<Value> {
    let text = t.text.replace('_', "");
    let radix = [("0x", 16), ("0o", 8), ("0b", 2)]
        .into_iter()
        .find_map(|(prefix, radix)| text.strip_prefix(prefix).map(|digits| (digits, radix)));
    let value = match radix {
        Some((digits, radix)) => i64::from_str_radix(digits, radix).ok().map(Value::Int),
        None if text.contains(['.', 'e', 'E']) => (text.parse::<f64>().ok())
            .filter(|f| f.is_finite())
            .map(Value::Float),
        None => text.parse().ok().map(Value::Int),
    };
    value.ok_or_else(|| t.not_literal("invalid number"))
}

/// The value of a `"..."` string token with Rhai's escapes (`None`: an escape this reader
/// doesn't take, such as a line continuation).
fn decode_string(quoted: &str) -> Option<String> {
    let inner = quoted.strip_prefix('"')?.strip_suffix('"')?;
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        let hex = |chars: &mut std::str::Chars, n: usize| {
            let digits: String = chars.take(n).collect();
            (digits.len() == n)
                .then(|| u32::from_str_radix(&digits, 16).ok())
                .flatten()
                .and_then(char::from_u32)
        };
        out.push(match chars.next()? {
            c @ ('\\' | '"' | '\'') => c,
            't' => '\t',
            'r' => '\r',
            'n' => '\n',
            'x' => hex(&mut chars, 2)?,
            'u' => hex(&mut chars, 4)?,
            'U' => hex(&mut chars, 8)?,
            _ => return None,
        });
    }
    Some(out)
}

/// A literal value of an index field.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(String),
    Array(Vec<Value>),
    Map(Vec<(String, Value)>),
}

#[cfg(test)]
impl Value {
    fn write_json(&self, out: &mut String) {
        match self {
            Self::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
            Self::Int(i) => out.push_str(&i.to_string()),
            // `{:?}` keeps the `.0` of a whole float, as Rhai's float stays a float
            Self::Float(f) => out.push_str(&format!("{f:?}")),
            Self::Str(s) => write_json_string(s, out),
            Self::Array(items) => {
                out.push('[');
                for (i, item) in items.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    item.write_json(out);
                }
                out.push(']');
            }
            Self::Map(fields) => {
                out.push('{');
                for (i, (key, value)) in fields.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    write_json_string(key, out);
                    out.push(':');
                    value.write_json(out);
                }
                out.push('}');
            }
        }
    }
}

#[cfg(test)]
fn write_json_string(s: &str, out: &mut String) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if u32::from(c) < 0x20 => out.push_str(&format!("\\u{:04x}", u32::from(c))),
            c => out.push(c),
        }
    }
    out.push('"');
}
