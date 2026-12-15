//! Rhai's tokens, as far as finding brackets, strings and literals needs.

use super::{NotLiteral, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Ident,
    /// `"..."`
    Str,
    /// a backtick, raw (`#"..."#`) or character literal, never an index value
    OtherString,
    Number,
    /// `#{`, `::` or a single character
    Punct,
}

#[derive(Debug, Clone, Copy)]
pub(super) struct Token<'a> {
    pub(super) kind: Kind,
    pub(super) text: &'a str,
    /// Byte offset in the script
    pub(super) at: usize,
}

impl Token<'_> {
    pub(super) fn is(&self, punct: &str) -> bool {
        self.kind == Kind::Punct && self.text == punct
    }

    pub(super) fn not_literal(&self, reason: impl Into<String>) -> NotLiteral {
        NotLiteral {
            offset: self.at,
            reason: reason.into(),
        }
    }
}

/// Rhai's tokens, as far as finding brackets, strings and literals needs.
pub(super) struct Lexer<'a> {
    src: &'a str,
    pos: usize,
}

impl<'a> Lexer<'a> {
    pub(super) fn new(src: &'a str) -> Self {
        Self { src, pos: 0 }
    }

    pub(super) fn tokens(mut self) -> Result<Vec<Token<'a>>> {
        let mut tokens = vec![];
        while let Some(t) = self.token()? {
            tokens.push(t);
        }
        Ok(tokens)
    }

    fn byte(&self, at: usize) -> Option<u8> {
        self.src.as_bytes().get(at).copied()
    }

    fn error(&self, at: usize, reason: &str) -> NotLiteral {
        NotLiteral {
            offset: at,
            reason: reason.into(),
        }
    }

    /// The next token, after whitespace and comments.
    fn token(&mut self) -> Result<Option<Token<'a>>> {
        self.skip_space()?;
        let start = self.pos;
        let Some(b) = self.byte(start) else {
            return Ok(None);
        };
        let kind = match b {
            b'"' => {
                self.quoted(b'"')?;
                Kind::Str
            }
            b'\'' => {
                self.quoted(b'\'')?;
                Kind::OtherString
            }
            b'`' => {
                self.backtick()?;
                Kind::OtherString
            }
            b'#' if matches!(self.byte(start + 1), Some(b'#' | b'"')) => {
                self.raw_string()?;
                Kind::OtherString
            }
            b'0'..=b'9' => {
                self.number();
                Kind::Number
            }
            b'a'..=b'z' | b'A'..=b'Z' | b'_' => {
                while self
                    .byte(self.pos)
                    .is_some_and(|b| b.is_ascii_alphanumeric() || b == b'_')
                {
                    self.pos += 1;
                }
                Kind::Ident
            }
            _ => {
                let two = self.src.get(start..start + 2);
                self.pos += match two {
                    Some("#{" | "::") => 2,
                    _ => self.src[start..].chars().next().map_or(1, char::len_utf8),
                };
                Kind::Punct
            }
        };
        Ok(Some(Token {
            kind,
            text: &self.src[start..self.pos],
            at: start,
        }))
    }

    /// Skips whitespace, `// ..` and (nested) `/* .. */` comments.
    fn skip_space(&mut self) -> Result<()> {
        loop {
            let rest = &self.src[self.pos..];
            if rest.starts_with("//") {
                self.pos += rest.find('\n').unwrap_or(rest.len());
            } else if rest.starts_with("/*") {
                let start = self.pos;
                let mut depth = 0usize;
                loop {
                    let rest = &self.src[self.pos..];
                    if rest.starts_with("/*") {
                        depth += 1;
                        self.pos += 2;
                    } else if rest.starts_with("*/") {
                        depth -= 1;
                        self.pos += 2;
                        if depth == 0 {
                            break;
                        }
                    } else if let Some(c) = rest.chars().next() {
                        self.pos += c.len_utf8();
                    } else {
                        return Err(self.error(start, "unterminated comment"));
                    }
                }
            } else if let Some(c) = rest.chars().next().filter(|c| c.is_whitespace()) {
                self.pos += c.len_utf8();
            } else {
                return Ok(());
            }
        }
    }

    /// A string or character literal up to its closing `quote`, past `\` escapes.
    fn quoted(&mut self, quote: u8) -> Result<()> {
        let start = self.pos;
        self.pos += 1;
        loop {
            match self.byte(self.pos) {
                None => return Err(self.error(start, "unterminated string")),
                Some(b'\\') => {
                    self.pos += 1;
                    self.skip_char();
                }
                Some(b) if b == quote => {
                    self.pos += 1;
                    return Ok(());
                }
                Some(_) => self.skip_char(),
            }
        }
    }

    fn skip_char(&mut self) {
        self.pos += self.src[self.pos..]
            .chars()
            .next()
            .map_or(1, char::len_utf8);
    }

    /// A backtick string; the code of its `${..}` interpolations is read as tokens.
    fn backtick(&mut self) -> Result<()> {
        let start = self.pos;
        self.pos += 1;
        loop {
            match self.byte(self.pos) {
                None => return Err(self.error(start, "unterminated string")),
                Some(b'`') => {
                    self.pos += 1;
                    return Ok(());
                }
                Some(b'$') if self.byte(self.pos + 1) == Some(b'{') => {
                    self.pos += 2;
                    let mut depth = 0usize;
                    loop {
                        let t = self
                            .token()?
                            .ok_or_else(|| self.error(start, "unterminated string"))?;
                        match t.text {
                            "{" | "#{" if t.kind == Kind::Punct => depth += 1,
                            "}" if t.kind == Kind::Punct && depth == 0 => break,
                            "}" if t.kind == Kind::Punct => depth -= 1,
                            _ => {}
                        }
                    }
                }
                Some(_) => self.skip_char(),
            }
        }
    }

    /// `#"..."#`, with as many `#` around as before the opening quote.
    fn raw_string(&mut self) -> Result<()> {
        let start = self.pos;
        let hashes = self.src[start..].bytes().take_while(|b| *b == b'#').count();
        if self.byte(start + hashes) != Some(b'"') {
            self.pos += 1;
            return Ok(());
        }
        let end = format!("\"{}", "#".repeat(hashes));
        let body = start + hashes + 1;
        let close = self.src[body..]
            .find(&end)
            .ok_or_else(|| self.error(start, "unterminated string"))?;
        self.pos = body + close + end.len();
        Ok(())
    }

    /// Digits, letters and `_` (`0x1F`, `1_000`), a `.` before a digit, a sign after an exponent.
    fn number(&mut self) {
        let start = self.pos;
        let hex = self.src[start..].starts_with("0x");
        while let Some(b) = self.byte(self.pos) {
            let prev = self.byte(self.pos - 1);
            let take = b.is_ascii_alphanumeric()
                || b == b'_'
                || (b == b'.' && self.byte(self.pos + 1).is_some_and(|n| n.is_ascii_digit()))
                || (matches!(b, b'+' | b'-') && !hex && matches!(prev, Some(b'e' | b'E')));
            if !take {
                break;
            }
            self.pos += 1;
        }
    }
}
