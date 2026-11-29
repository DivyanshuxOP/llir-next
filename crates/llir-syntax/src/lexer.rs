#[derive(Debug, Clone, PartialEq)]
pub enum Token {
    LParen,
    RParen,
    Integer(i32),
    Float(f64),
    StringLit(String),
    Symbol(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    pub line: usize,
    pub col: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub struct LexerError(pub String);

pub fn tokenize(input: &str) -> Result<Vec<Token>, LexerError> {
    Ok(tokenize_with_spans(input)?.into_iter().map(|(t, _)| t).collect())
}

pub fn tokenize_with_spans(input: &str) -> Result<Vec<(Token, Span)>, LexerError> {
    let mut tokens = Vec::new();
    let mut chars = input.chars().peekable();
    let mut line: usize = 1;
    let mut col: usize = 1;

    while let Some(&ch) = chars.peek() {
        match ch {
            ' ' | '\t' | '\r' => {
                chars.next();
                col += 1;
            }
            '\n' => {
                chars.next();
                line += 1;
                col = 1;
            }
            ';' => {
                while let Some(c) = chars.next() {
                    if c == '\n' {
                        line += 1;
                        col = 1;
                        break;
                    }
                    col += 1;
                }
            }
            '(' => {
                let sp = Span { line, col };
                chars.next();
                col += 1;
                tokens.push((Token::LParen, sp));
            }
            ')' => {
                let sp = Span { line, col };
                chars.next();
                col += 1;
                tokens.push((Token::RParen, sp));
            }
            '"' => {
                let sp = Span { line, col };
                chars.next(); // consume opening quote
                col += 1;
                let mut s = String::new();
                let mut closed = false;
                while let Some(c) = chars.next() {
                    if c == '\n' {
                        line += 1;
                        col = 1;
                    } else {
                        col += 1;
                    }
                    if c == '\\' {
                        if let Some(next_c) = chars.next() {
                            if next_c == '\n' {
                                line += 1;
                                col = 1;
                            } else {
                                col += 1;
                            }
                            match next_c {
                                'n' => s.push('\n'),
                                'r' => s.push('\r'),
                                't' => s.push('\t'),
                                '"' => s.push('"'),
                                '\\' => s.push('\\'),
                                other => {
                                    s.push('\\');
                                    s.push(other);
                                }
                            }
                            continue;
                        }
                    }
                    if c == '"' {
                        closed = true;
                        break;
                    }
                    s.push(c);
                }
                if !closed {
                    return Err(LexerError(format!(
                        "{}:{}: Unterminated string literal",
                        sp.line, sp.col
                    )));
                }
                tokens.push((Token::StringLit(s), sp));
            }
            _ => {
                let sp = Span { line, col };
                if ch.is_ascii_digit() || (ch == '-' && chars.clone().nth(1).map_or(false, |c| c.is_ascii_digit())) {
                    let mut num_str = String::new();
                    num_str.push(chars.next().unwrap());
                    col += 1;
                    while let Some(&c) = chars.peek() {
                        if c.is_ascii_digit() {
                            num_str.push(chars.next().unwrap());
                            col += 1;
                        } else {
                            break;
                        }
                    }
                    if chars.peek() == Some(&'.') && chars.clone().nth(1).map_or(false, |c| c.is_ascii_digit()) {
                        num_str.push(chars.next().unwrap()); // '.'
                        col += 1;
                        while let Some(&c) = chars.peek() {
                            if c.is_ascii_digit() {
                                num_str.push(chars.next().unwrap());
                                col += 1;
                            } else {
                                break;
                            }
                        }
                        let flt = num_str.parse::<f64>().map_err(|e| {
                            LexerError(format!("{}:{}: Invalid float {}: {}", sp.line, sp.col, num_str, e))
                        })?;
                        tokens.push((Token::Float(flt), sp));
                    } else {
                        let num = num_str.parse::<i32>().map_err(|e| {
                            LexerError(format!("{}:{}: Invalid integer {}: {}", sp.line, sp.col, num_str, e))
                        })?;
                        tokens.push((Token::Integer(num), sp));
                    }
                } else {
                    let mut sym = String::new();
                    while let Some(&c) = chars.peek() {
                        if c.is_whitespace() || c == '(' || c == ')' || c == ';' || c == '"' {
                            break;
                        }
                        sym.push(chars.next().unwrap());
                        col += 1;
                    }
                    tokens.push((Token::Symbol(sym), sp));
                }
            }
        }
    }

    Ok(tokens)
}
