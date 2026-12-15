use crate::ast::Span;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TokenKind {
    Ident(String),
    Number(String),
    StringLit(String),
    Hash,       // #
    LBracket,   // [
    RBracket,   // ]
    At,         // @
    Arrow,      // ->
    FatArrow,   // =>
    Bang,       // !
    LBrace,     // {
    RBrace,     // }
    LParen,     // (
    RParen,     // )
    LAngle,     // <
    RAngle,     // >
    Colon,      // :
    ColonColon, // ::
    Comma,      // ,
    Semi,       // ;
    Eq,         // =
    EqEq,       // ==
    BangEq,     // !=
    LtEq,       // <=
    GtEq,       // >=
    AndAnd,     // &&
    OrOr,       // ||
    Dot,        // .
    DotDot,     // ..
    Plus,       // +
    Minus,      // -
    Star,       // *
    Slash,      // /
    Percent,    // %
    Amp,        // &
    Pipe,       // |
    Caret,      // ^
    Eof,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Token {
    pub kind: TokenKind,
    pub lexeme: String,
    pub span: Span,
}

pub fn tokenize(src: &str) -> Result<Vec<Token>, String> {
    let mut tokens = Vec::new();
    let chars: Vec<char> = src.chars().collect();
    let mut i = 0;
    let mut line = 1;
    let mut col = 1;

    while i < chars.len() {
        let c = chars[i];
        if c == '\n' {
            line += 1;
            col = 1;
            i += 1;
            continue;
        }
        if c.is_whitespace() {
            col += 1;
            i += 1;
            continue;
        }
        // Line comment
        if c == '/' && i + 1 < chars.len() && chars[i + 1] == '/' {
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
                col += 1;
            }
            continue;
        }

        let span = Span { line, col };

        // Two-character operators
        if i + 1 < chars.len() {
            let two = (c, chars[i + 1]);
            let matched = match two {
                ('-', '>') => Some((TokenKind::Arrow, "->")),
                ('=', '>') => Some((TokenKind::FatArrow, "=>")),
                (':', ':') => Some((TokenKind::ColonColon, "::")),
                ('=', '=') => Some((TokenKind::EqEq, "==")),
                ('!', '=') => Some((TokenKind::BangEq, "!=")),
                ('<', '=') => Some((TokenKind::LtEq, "<=")),
                ('>', '=') => Some((TokenKind::GtEq, ">=")),
                ('&', '&') => Some((TokenKind::AndAnd, "&&")),
                ('|', '|') => Some((TokenKind::OrOr, "||")),
                ('.', '.') => Some((TokenKind::DotDot, "..")),
                _ => None,
            };
            if let Some((kind, lex)) = matched {
                tokens.push(Token {
                    kind,
                    lexeme: lex.to_string(),
                    span,
                });
                i += 2;
                col += 2;
                continue;
            }
        }

        // Single-character punctuation
        let single = match c {
            '#' => Some(TokenKind::Hash),
            '[' => Some(TokenKind::LBracket),
            ']' => Some(TokenKind::RBracket),
            '@' => Some(TokenKind::At),
            '!' => Some(TokenKind::Bang),
            '{' => Some(TokenKind::LBrace),
            '}' => Some(TokenKind::RBrace),
            '(' => Some(TokenKind::LParen),
            ')' => Some(TokenKind::RParen),
            '<' => Some(TokenKind::LAngle),
            '>' => Some(TokenKind::RAngle),
            ':' => Some(TokenKind::Colon),
            ',' => Some(TokenKind::Comma),
            ';' => Some(TokenKind::Semi),
            '=' => Some(TokenKind::Eq),
            '.' => Some(TokenKind::Dot),
            '+' => Some(TokenKind::Plus),
            '-' => Some(TokenKind::Minus),
            '*' => Some(TokenKind::Star),
            '/' => Some(TokenKind::Slash),
            '%' => Some(TokenKind::Percent),
            '&' => Some(TokenKind::Amp),
            '|' => Some(TokenKind::Pipe),
            '^' => Some(TokenKind::Caret),
            _ => None,
        };
        if let Some(kind) = single {
            tokens.push(Token {
                kind,
                lexeme: c.to_string(),
                span,
            });
            i += 1;
            col += 1;
            continue;
        }

        // Double-quoted string literals (used in attributes such as #[wire("...")])
        if c == '"' {
            let start_line = line;
            let start_col = col;
            let mut raw = String::new();
            let mut value = String::new();
            raw.push('"');
            i += 1;
            col += 1;
            let mut closed = false;
            while i < chars.len() {
                let ch = chars[i];
                if ch == '\n' {
                    return Err(format!(
                        "Unterminated string literal at {}:{}",
                        start_line, start_col
                    ));
                }
                if ch == '"' {
                    raw.push('"');
                    i += 1;
                    col += 1;
                    closed = true;
                    break;
                }
                if ch == '\\' {
                    raw.push('\\');
                    i += 1;
                    col += 1;
                    if i >= chars.len() {
                        return Err(format!(
                            "Unterminated escape sequence in string literal at {}:{}",
                            start_line, start_col
                        ));
                    }
                    let esc = chars[i];
                    raw.push(esc);
                    match esc {
                        '"' => value.push('"'),
                        '\\' => value.push('\\'),
                        'n' => value.push('\n'),
                        'r' => value.push('\r'),
                        't' => value.push('\t'),
                        '0' => value.push('\0'),
                        other => {
                            return Err(format!(
                                "Unknown escape sequence '\\{}' in string literal at {}:{}",
                                other, line, col
                            ));
                        }
                    }
                    i += 1;
                    col += 1;
                    continue;
                }
                raw.push(ch);
                value.push(ch);
                i += 1;
                col += 1;
            }
            if !closed {
                return Err(format!(
                    "Unterminated string literal at {}:{}",
                    start_line, start_col
                ));
            }
            tokens.push(Token {
                kind: TokenKind::StringLit(value),
                lexeme: raw,
                span,
            });
            continue;
        }

        // Identifiers
        if c.is_ascii_alphabetic() || c == '_' {
            let start = i;
            while i < chars.len() && (chars[i].is_ascii_alphanumeric() || chars[i] == '_') {
                i += 1;
                col += 1;
            }
            let s: String = chars[start..i].iter().collect();
            tokens.push(Token {
                kind: TokenKind::Ident(s.clone()),
                lexeme: s,
                span,
            });
            continue;
        }

        // Numbers & duration literals (e.g., 30s, 7d, 500ms, 100.5)
        if c.is_ascii_digit() {
            let start = i;
            while i < chars.len()
                && (chars[i].is_ascii_alphanumeric()
                    || chars[i] == '_'
                    || (chars[i] == '.' && chars.get(i + 1) != Some(&'.')))
            {
                i += 1;
                col += 1;
            }
            let s: String = chars[start..i].iter().collect();
            tokens.push(Token {
                kind: TokenKind::Number(s.clone()),
                lexeme: s,
                span,
            });
            continue;
        }

        return Err(format!("Unexpected character '{}' at {}:{}", c, line, col));
    }

    tokens.push(Token {
        kind: TokenKind::Eof,
        lexeme: String::new(),
        span: Span { line, col },
    });
    Ok(tokens)
}
