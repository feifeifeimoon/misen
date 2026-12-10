use misen_core::MisenError;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    pub line: usize,
    pub col: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub enum TokenKind {
    Ident(String),
    Number(f32),
    String(String),
    Aspect(String),
    Pipe,
    Eq,
    LParen,
    RParen,
    Comma,
    Dot,
    DotDot,
    Plus,
    Minus,
    Star,
    Slash,
    Newline,
    Eof,
}

#[derive(Debug, Clone)]
pub struct Token {
    pub kind: TokenKind,
    pub span: Span,
}

pub fn tokenize(src: &str) -> Result<Vec<Token>, MisenError> {
    let chars: Vec<char> = src.chars().collect();
    let mut i = 0usize;
    let mut line = 1usize;
    let mut col = 1usize;
    let mut paren_depth = 0usize;
    let mut tokens = Vec::new();

    while i < chars.len() {
        let c = chars[i];
        match c {
            ' ' | '\t' | '\r' => {
                i += 1;
                col += 1;
            }
            '#' => {
                while i < chars.len() && chars[i] != '\n' {
                    i += 1;
                    col += 1;
                }
            }
            '\n' | ';' => {
                if c == ';' || paren_depth == 0 {
                    tokens.push(Token {
                        kind: TokenKind::Newline,
                        span: Span { line, col },
                    });
                }
                i += 1;
                if c == '\n' {
                    line += 1;
                    col = 1;
                } else {
                    col += 1;
                }
            }
            '|' => {
                // Pipe at start of a line continues the previous statement -> strip preceding Newlines
                while matches!(tokens.last().map(|t| &t.kind), Some(TokenKind::Newline)) {
                    tokens.pop();
                }
                tokens.push(Token {
                    kind: TokenKind::Pipe,
                    span: Span { line, col },
                });
                i += 1;
                col += 1;
            }
            '=' => {
                tokens.push(Token {
                    kind: TokenKind::Eq,
                    span: Span { line, col },
                });
                i += 1;
                col += 1;
            }
            '(' => {
                paren_depth += 1;
                tokens.push(Token {
                    kind: TokenKind::LParen,
                    span: Span { line, col },
                });
                i += 1;
                col += 1;
            }
            ')' => {
                paren_depth = paren_depth.saturating_sub(1);
                tokens.push(Token {
                    kind: TokenKind::RParen,
                    span: Span { line, col },
                });
                i += 1;
                col += 1;
            }
            ',' => {
                tokens.push(Token {
                    kind: TokenKind::Comma,
                    span: Span { line, col },
                });
                i += 1;
                col += 1;
            }
            '+' => {
                tokens.push(Token {
                    kind: TokenKind::Plus,
                    span: Span { line, col },
                });
                i += 1;
                col += 1;
            }
            '-' => {
                tokens.push(Token {
                    kind: TokenKind::Minus,
                    span: Span { line, col },
                });
                i += 1;
                col += 1;
            }
            '*' => {
                tokens.push(Token {
                    kind: TokenKind::Star,
                    span: Span { line, col },
                });
                i += 1;
                col += 1;
            }
            '/' => {
                tokens.push(Token {
                    kind: TokenKind::Slash,
                    span: Span { line, col },
                });
                i += 1;
                col += 1;
            }
            '.' => {
                if i + 1 < chars.len() && chars[i + 1] == '.' {
                    tokens.push(Token {
                        kind: TokenKind::DotDot,
                        span: Span { line, col },
                    });
                    i += 2;
                    col += 2;
                } else {
                    tokens.push(Token {
                        kind: TokenKind::Dot,
                        span: Span { line, col },
                    });
                    i += 1;
                    col += 1;
                }
            }
            '"' | '\'' => {
                let quote = c;
                let start_span = Span { line, col };
                i += 1;
                col += 1;
                let mut s = String::new();
                let mut closed = false;
                while i < chars.len() {
                    let ch = chars[i];
                    if ch == quote {
                        i += 1;
                        col += 1;
                        closed = true;
                        break;
                    }
                    if ch == '\n' {
                        break;
                    }
                    s.push(ch);
                    i += 1;
                    col += 1;
                }
                if !closed {
                    return Err(MisenError::Syntax {
                        line: start_span.line,
                        col: start_span.col,
                        message: "unterminated string literal".into(),
                        hint: Some(format!("close the string with {quote}")),
                    });
                }
                tokens.push(Token {
                    kind: TokenKind::String(s),
                    span: start_span,
                });
            }
            c if c.is_ascii_digit() => {
                let start_span = Span { line, col };
                let mut buf = String::new();
                while i < chars.len() && chars[i].is_ascii_digit() {
                    buf.push(chars[i]);
                    i += 1;
                    col += 1;
                }
                // Fractional part only if single '.' followed by digit (not '..')
                if i + 1 < chars.len() && chars[i] == '.' && chars[i + 1].is_ascii_digit() {
                    buf.push('.');
                    i += 1;
                    col += 1;
                    while i < chars.len() && chars[i].is_ascii_digit() {
                        buf.push(chars[i]);
                        i += 1;
                        col += 1;
                    }
                }
                // Aspect ratio literal like 16:9, 9:16, 2.39:1
                if i < chars.len() && chars[i] == ':' {
                    buf.push(':');
                    i += 1;
                    col += 1;
                    while i < chars.len() && (chars[i].is_ascii_digit() || chars[i] == '.') {
                        buf.push(chars[i]);
                        i += 1;
                        col += 1;
                    }
                    tokens.push(Token {
                        kind: TokenKind::Aspect(buf),
                        span: start_span,
                    });
                } else {
                    let n: f32 = buf.parse().map_err(|_| MisenError::Syntax {
                        line: start_span.line,
                        col: start_span.col,
                        message: format!("invalid numeric literal '{buf}'"),
                        hint: None,
                    })?;
                    if !n.is_finite() {
                        return Err(MisenError::Syntax {
                            line: start_span.line,
                            col: start_span.col,
                            message: format!("numeric literal '{buf}' overflows f32"),
                            hint: None,
                        });
                    }
                    tokens.push(Token {
                        kind: TokenKind::Number(n),
                        span: start_span,
                    });
                }
            }
            c if c.is_ascii_alphabetic() || c == '_' => {
                let start_span = Span { line, col };
                let mut buf = String::new();
                while i < chars.len() && (chars[i].is_ascii_alphanumeric() || chars[i] == '_') {
                    buf.push(chars[i]);
                    i += 1;
                    col += 1;
                }
                tokens.push(Token {
                    kind: TokenKind::Ident(buf),
                    span: start_span,
                });
            }
            other => {
                return Err(MisenError::Syntax {
                    line,
                    col,
                    message: format!("unexpected character '{other}'"),
                    hint: Some("check Misen-Pipe syntax with `misen spec`".into()),
                });
            }
        }
    }

    tokens.push(Token {
        kind: TokenKind::Eof,
        span: Span { line, col },
    });
    Ok(tokens)
}
