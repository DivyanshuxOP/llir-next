use std::borrow::Cow;

pub const MAX_TOKEN_COUNT: usize = 262_144;

#[derive(Debug, Clone, PartialEq)]
pub enum Token {
    LParen,
    RParen,
    Integer(i32),
    Float(f64),
    StringLit(String),
    Symbol(String),
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum FastToken<'a> {
    LParen,
    RParen,
    Integer(i32),
    Float(f64),
    StringLit(Cow<'a, str>),
    Symbol(Cow<'a, str>),
}

impl<'a> FastToken<'a> {
    fn into_owned(self) -> Token {
        match self {
            FastToken::LParen => Token::LParen,
            FastToken::RParen => Token::RParen,
            FastToken::Integer(n) => Token::Integer(n),
            FastToken::Float(f) => Token::Float(f),
            FastToken::StringLit(s) => Token::StringLit(s.into_owned()),
            FastToken::Symbol(s) => Token::Symbol(s.into_owned()),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    pub line: usize,
    pub col: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct CompactSpan {
    pub line: u32,
    pub col: u32,
}

impl CompactSpan {
    pub(crate) fn to_span(self) -> Span {
        Span {
            line: self.line as usize,
            col: self.col as usize,
        }
    }
}

pub(crate) trait TokenSpan: Copy {
    fn new(line: usize, col: usize) -> Self;
    fn line(self) -> usize;
    fn col(self) -> usize;
}

impl TokenSpan for Span {
    fn new(line: usize, col: usize) -> Self {
        Self { line, col }
    }

    fn line(self) -> usize {
        self.line
    }

    fn col(self) -> usize {
        self.col
    }
}

impl TokenSpan for CompactSpan {
    fn new(line: usize, col: usize) -> Self {
        debug_assert!(line <= u32::MAX as usize);
        debug_assert!(col <= u32::MAX as usize);
        Self {
            line: line as u32,
            col: col as u32,
        }
    }

    fn line(self) -> usize {
        self.line as usize
    }

    fn col(self) -> usize {
        self.col as usize
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct LexerError(pub String);

pub fn tokenize(input: &str) -> Result<Vec<Token>, LexerError> {
    Ok(tokenize_with_spans(input)?
        .into_iter()
        .map(|(t, _)| t)
        .collect())
}

pub fn tokenize_with_spans(input: &str) -> Result<Vec<(Token, Span)>, LexerError> {
    tokenize_with_spans_impl(input, MAX_TOKEN_COUNT)
}

pub(crate) fn tokenize_fast_with_spans_limited<'a>(
    input: &'a str,
    max_tokens: usize,
) -> Result<Vec<(FastToken<'a>, CompactSpan)>, LexerError> {
    Lexer::<CompactSpan>::new(input, max_tokens).collect()
}

pub(crate) fn tokenize_with_spans_impl<S: TokenSpan>(
    input: &str,
    max_tokens: usize,
) -> Result<Vec<(Token, S)>, LexerError> {
    Lexer::<S>::new(input, max_tokens)
        .map(|res| res.map(|(tok, sp)| (tok.into_owned(), sp)))
        .collect()
}

pub(crate) struct Lexer<'a, S: TokenSpan> {
    src: &'a str,
    bytes: &'a [u8],
    pos: usize,
    line: usize,
    col: usize,
    max_tokens: usize,
    token_count: usize,
    failed: bool,
    _span: std::marker::PhantomData<S>,
}

impl<'a, S: TokenSpan> Lexer<'a, S> {
    pub(crate) fn new(input: &'a str, max_tokens: usize) -> Self {
        let input = input.strip_prefix('\u{feff}').unwrap_or(input);
        Self {
            src: input,
            bytes: input.as_bytes(),
            pos: 0,
            line: 1,
            col: 1,
            max_tokens,
            token_count: 0,
            failed: false,
            _span: std::marker::PhantomData,
        }
    }

    fn emit(&mut self, token: FastToken<'a>, span: S) -> Result<(FastToken<'a>, S), LexerError> {
        if self.token_count >= self.max_tokens {
            return Err(LexerError(format!(
                "{}:{}: Token count exceeds limit ({})",
                span.line(),
                span.col(),
                self.max_tokens
            )));
        }
        self.token_count += 1;
        Ok((token, span))
    }

    fn next_token(&mut self) -> Result<Option<(FastToken<'a>, S)>, LexerError> {
        let len = self.bytes.len();
        while self.pos < len {
            let b = self.bytes[self.pos];
            match b {
                b' ' | b'\t' | b'\r' => {
                    self.pos += 1;
                    self.col += 1;
                }
                b'\n' => {
                    self.pos += 1;
                    self.line += 1;
                    self.col = 1;
                }
                b';' => {
                    self.pos += 1;
                    self.col += 1;
                    while self.pos < len {
                        let cb = self.bytes[self.pos];
                        if cb == b'\n' {
                            self.pos += 1;
                            self.line += 1;
                            self.col = 1;
                            break;
                        } else if cb < 0x80 {
                            self.pos += 1;
                            self.col += 1;
                        } else {
                            let ch = self.src[self.pos..].chars().next().unwrap();
                            self.pos += ch.len_utf8();
                            self.col += 1;
                        }
                    }
                }
                0x0B | 0x0C => {
                    self.pos += 1;
                    self.col += 1;
                }
                _ if b >= 0x80 => {
                    let ch = self.src[self.pos..].chars().next().unwrap();
                    if ch.is_whitespace() {
                        self.pos += ch.len_utf8();
                        self.col += 1;
                    } else {
                        break;
                    }
                }
                _ => break,
            }
        }

        if self.pos >= len {
            return Ok(None);
        }

        let span = S::new(self.line, self.col);
        let b = self.bytes[self.pos];
        let token = match b {
            b'(' => {
                self.pos += 1;
                self.col += 1;
                return self.emit(FastToken::LParen, span).map(Some);
            }
            b')' => {
                self.pos += 1;
                self.col += 1;
                return self.emit(FastToken::RParen, span).map(Some);
            }
            b'"' => {
                self.pos += 1;
                self.col += 1;
                let start = self.pos;
                let mut chunk_start = start;
                let mut escaped: Option<String> = None;
                let mut closed = false;
                while self.pos < len {
                    let cb = self.bytes[self.pos];
                    if cb == b'"' {
                        if let Some(buf) = escaped.as_mut() {
                            buf.push_str(&self.src[chunk_start..self.pos]);
                        }
                        self.pos += 1;
                        self.col += 1;
                        closed = true;
                        break;
                    }
                    if cb == b'\\' {
                        let buf = escaped.get_or_insert_with(|| String::with_capacity(64));
                        buf.push_str(&self.src[chunk_start..self.pos]);
                        self.pos += 1;
                        self.col += 1;
                        if self.pos < len {
                            let next = self.src[self.pos..].chars().next().unwrap();
                            self.pos += next.len_utf8();
                            if next == '\n' {
                                self.line += 1;
                                self.col = 1;
                            } else {
                                self.col += 1;
                            }
                            match next {
                                'n' => buf.push('\n'),
                                'r' => buf.push('\r'),
                                't' => buf.push('\t'),
                                '"' => buf.push('"'),
                                '\\' => buf.push('\\'),
                                other => {
                                    buf.push('\\');
                                    buf.push(other);
                                }
                            }
                            chunk_start = self.pos;
                            continue;
                        }
                        chunk_start = self.pos;
                        continue;
                    }
                    if cb == b'\n' {
                        self.pos += 1;
                        self.line += 1;
                        self.col = 1;
                    } else if cb < 0x80 {
                        self.pos += 1;
                        self.col += 1;
                    } else {
                        let ch = self.src[self.pos..].chars().next().unwrap();
                        self.pos += ch.len_utf8();
                        self.col += 1;
                    }
                }
                if !closed {
                    return Err(LexerError(format!(
                        "{}:{}: Unterminated string literal",
                        span.line(),
                        span.col()
                    )));
                }
                let value = match escaped {
                    Some(buf) => Cow::Owned(buf),
                    None => Cow::Borrowed(&self.src[start..self.pos - 1]),
                };
                FastToken::StringLit(value)
            }
            _ if b.is_ascii_digit()
                || (b == b'-'
                    && self
                        .bytes
                        .get(self.pos + 1)
                        .is_some_and(|n| n.is_ascii_digit())) =>
            {
                let start = self.pos;
                self.pos += 1;
                while self.pos < len && self.bytes[self.pos].is_ascii_digit() {
                    self.pos += 1;
                }
                if self.bytes.get(self.pos) == Some(&b'.')
                    && self
                        .bytes
                        .get(self.pos + 1)
                        .is_some_and(|n| n.is_ascii_digit())
                {
                    self.pos += 2;
                    while self.pos < len && self.bytes[self.pos].is_ascii_digit() {
                        self.pos += 1;
                    }
                    self.col += self.pos - start;
                    let slice = &self.src[start..self.pos];
                    FastToken::Float(slice.parse::<f64>().map_err(|err| {
                        LexerError(format!(
                            "{}:{}: Invalid float {}: {}",
                            span.line(),
                            span.col(),
                            slice,
                            err
                        ))
                    })?)
                } else {
                    self.col += self.pos - start;
                    let slice = &self.src[start..self.pos];
                    FastToken::Integer(slice.parse::<i32>().map_err(|err| {
                        LexerError(format!(
                            "{}:{}: Invalid integer {}: {}",
                            span.line(),
                            span.col(),
                            slice,
                            err
                        ))
                    })?)
                }
            }
            _ => {
                let start = self.pos;
                while self.pos < len {
                    let cb = self.bytes[self.pos];
                    if cb < 0x80 {
                        if matches!(
                            cb,
                            b' ' | b'\t' | b'\r' | b'\n' | 0x0B | 0x0C | b'(' | b')' | b';' | b'"'
                        ) {
                            break;
                        }
                        self.pos += 1;
                        self.col += 1;
                    } else {
                        let ch = self.src[self.pos..].chars().next().unwrap();
                        if ch.is_whitespace() {
                            break;
                        }
                        self.pos += ch.len_utf8();
                        self.col += 1;
                    }
                }
                FastToken::Symbol(Cow::Borrowed(&self.src[start..self.pos]))
            }
        };
        self.emit(token, span).map(Some)
    }
}

impl<'a, S: TokenSpan> Iterator for Lexer<'a, S> {
    type Item = Result<(FastToken<'a>, S), LexerError>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.failed {
            return None;
        }
        match self.next_token() {
            Ok(Some(token)) => Some(Ok(token)),
            Ok(None) => None,
            Err(error) => {
                self.failed = true;
                Some(Err(error))
            }
        }
    }
}
