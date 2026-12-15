//! Hem lexer — modeled after rustc_lexer.
//!
//! Pure lexing: operates on `&str`, produces tokens with kind + original text.
//! No error reporting here; unknown characters become `TokenKind::Unknown`
//! and the parser decides what to do with them.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TokenKind {
    Ident,
    Int,
    Float,
    Str,

    // Keywords
    Fn,
    Let,
    If,
    Else,
    While,
    Return,
    True,
    False,
    For,
    In,
    DotDot,
    Struct,
    Enum,
    Match,
    FatArrow,
    ColonColon,
    Pipe,
    Dot,

    // Symbols
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    Assign,
    Eq,
    Ne,
    Lt,
    Gt,
    Le,
    Ge,
    AndAnd,
    OrOr,
    Bang,
    LParen,
    RParen,
    LBracket,
    RBracket,
    LBrace,
    RBrace,
    Comma,
    Semi,
    Colon,
    Arrow,

    LineComment,
    Whitespace,
    Eof,
    Unknown,
}

/// Byte-offset range in the source a token (or AST node) came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Span {
    pub start: usize,
    pub end: usize,
}

impl Span {
    pub const ZERO: Span = Span { start: 0, end: 0 };

    /// Smallest span covering both `self` and `other`.
    pub fn join(self, other: Span) -> Span {
        Span { start: self.start.min(other.start), end: self.end.max(other.end) }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Token {
    pub kind: TokenKind,
    pub text: String,
    pub span: Span,
}

impl Token {
    fn new(kind: TokenKind, text: &str, span: Span) -> Token {
        Token { kind, text: text.to_string(), span }
    }
}

pub fn tokenize(src: &str) -> Vec<Token> {
    let mut cursor = Cursor::new(src);
    let mut tokens = Vec::new();
    loop {
        let tok = cursor.next_token();
        let eof = tok.kind == TokenKind::Eof;
        tokens.push(tok);
        if eof {
            break;
        }
    }
    tokens
}

fn keyword_kind(text: &str) -> Option<TokenKind> {
    Some(match text {
        "fn" => TokenKind::Fn,
        "let" => TokenKind::Let,
        "if" => TokenKind::If,
        "else" => TokenKind::Else,
        "while" => TokenKind::While,
        "return" => TokenKind::Return,
        "true" => TokenKind::True,
        "false" => TokenKind::False,

        // Manipuri (Meitei Mayek) keywords
        "ꯐꯧ" => TokenKind::Fn,          // phou  — "function" (work/deed)
        "ꯄꯥꯅ" => TokenKind::Let,        // paan  — "hold/keep" (declare)
        "ꯑꯔꯥ" => TokenKind::If,         // ara   — "if" (case/condition)
        "ꯑꯇꯣꯅꯥ" => TokenKind::Else,      // atona — "otherwise"
        "ꯂꯨꯞ" => TokenKind::While,       // lup   — "loop"
        "ꯍꯜꯂꯨ" => TokenKind::Return,     // hallu — "give back"
        "ꯃꯥꯟꯅ" => TokenKind::True,       // manna — "true/correct"
        "ꯑꯆꯨꯕ" => TokenKind::False,      // achuba — "false/wrong"
        "for" => TokenKind::For,
        "in" => TokenKind::In,
        "ꯀꯥ" => TokenKind::For,          // kaa — "pass through/iterate"
        "ꯅꯤ" => TokenKind::In,           // ni — "in/within"

        "struct" => TokenKind::Struct,
        "ꯀꯨꯝꯍꯧ" => TokenKind::Struct,   // kumhei — "shape/form" (struct)
        "enum" => TokenKind::Enum,
        "ꯆꯩꯐꯥ" => TokenKind::Enum,     // cheifa — "kind/sort" (enum)
        "match" => TokenKind::Match,
        "ꯃꯆꯨꯡ" => TokenKind::Match,      // machum — "according to" (match)
        _ => return None,
    })
}

fn is_ident_start(c: char) -> bool {
    c.is_alphabetic() || c == '_' || in_meitei_mayek_letters(c)
}

fn is_ident_continue(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || in_meitei_mayek(c)
}

// Meitei Mayek: U+ABC0..=U+ABFF (letters + combining vowel signs + digits)
// and Meetei Mayek Extensions: U+AAE0..=U+AAFF.
fn in_meitei_mayek(c: char) -> bool {
    ('\u{ABC0}'..='\u{ABFF}').contains(&c) || ('\u{AAE0}'..='\u{AAFF}').contains(&c)
}

fn in_meitei_mayek_letters(c: char) -> bool {
    ('\u{ABC0}'..='\u{ABFA}').contains(&c) || ('\u{AAE0}'..='\u{AAF2}').contains(&c)
}

struct Cursor<'a> {
    src: &'a str,
    pos: usize,
}

impl<'a> Cursor<'a> {
    fn new(src: &'a str) -> Cursor<'a> {
        Cursor { src, pos: 0 }
    }

    fn peek(&self) -> Option<char> {
        self.src[self.pos..].chars().next()
    }

    fn second(&self) -> Option<char> {
        let mut it = self.src[self.pos..].chars();
        it.next()?;
        it.next()
    }

    fn bump(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.pos += c.len_utf8();
        Some(c)
    }

    fn eat_while(&mut self, mut pred: impl FnMut(char) -> bool) {
        while let Some(c) = self.peek() {
            if pred(c) {
                self.bump();
            } else {
                break;
            }
        }
    }

    fn slice_from(&self, start: usize) -> &'a str {
        &self.src[start..self.pos]
    }

    fn next_token(&mut self) -> Token {
        let start = self.pos;
        let kind = match self.peek() {
            None => TokenKind::Eof,
            Some(c) if c.is_whitespace() => {
                self.bump();
                self.eat_while(|c| c.is_whitespace());
                TokenKind::Whitespace
            }
            Some('/') if self.second() == Some('/') => {
                self.bump();
                self.bump();
                self.eat_while(|c| c != '\n');
                TokenKind::LineComment
            }
            Some('"') => {
                self.bump();
                loop {
                    match self.bump() {
                        None => {
                            let span = Span { start, end: self.pos };
                            return Token::new(TokenKind::Unknown, self.slice_from(start), span);
                        }
                        Some('"') => break,
                        Some('\\') => {
                            self.bump();
                        }
                        Some(_) => {}
                    }
                }
                TokenKind::Str
            }
            Some(c) if is_ident_start(c) => {
                self.bump();
                self.eat_while(is_ident_continue);
                let span = Span { start, end: self.pos };
                return Token::new(
                    keyword_kind(self.slice_from(start)).unwrap_or(TokenKind::Ident),
                    self.slice_from(start),
                    span,
                );
            }
            Some(c) if c.is_ascii_digit() => {
                self.bump();
                self.eat_while(|c| c.is_ascii_digit());
                if self.peek() == Some('.') && self.second().is_some_and(|c| c.is_ascii_digit()) {
                    self.bump();
                    self.eat_while(|c| c.is_ascii_digit());
                    TokenKind::Float
                } else {
                    TokenKind::Int
                }
            }
            Some('=') if self.second() == Some('>') => {
                self.bump();
                self.bump();
                TokenKind::FatArrow
            }
            Some('=') => self.match_second('=', TokenKind::Eq, TokenKind::Assign),
            Some('!') => self.match_second('=', TokenKind::Ne, TokenKind::Bang),
            Some('<') => self.match_second('=', TokenKind::Le, TokenKind::Lt),
            Some('>') => self.match_second('=', TokenKind::Ge, TokenKind::Gt),
            Some('&') if self.second() == Some('&') => {
                self.bump();
                self.bump();
                TokenKind::AndAnd
            }
            Some('|') if self.second() == Some('|') => {
                self.bump();
                self.bump();
                TokenKind::OrOr
            }
            Some('-') if self.second() == Some('>') => {
                self.bump();
                self.bump();
                TokenKind::Arrow
            }
            Some(':') if self.second() == Some(':') => {
                self.bump();
                self.bump();
                TokenKind::ColonColon
            }
            Some('|') => self.single(TokenKind::Pipe),
            Some('.') if self.second() == Some('.') => {
                self.bump();
                self.bump();
                TokenKind::DotDot
            }
            Some('.') => self.single(TokenKind::Dot),
            Some('+') => self.single(TokenKind::Plus),
            Some('-') => self.single(TokenKind::Minus),
            Some('*') => self.single(TokenKind::Star),
            Some('/') => self.single(TokenKind::Slash),
            Some('%') => self.single(TokenKind::Percent),
            Some('(') => self.single(TokenKind::LParen),
            Some(')') => self.single(TokenKind::RParen),
            Some('[') => self.single(TokenKind::LBracket),
            Some(']') => self.single(TokenKind::RBracket),
            Some('{') => self.single(TokenKind::LBrace),
            Some('}') => self.single(TokenKind::RBrace),
            Some(',') => self.single(TokenKind::Comma),
            Some(';') => self.single(TokenKind::Semi),
            Some(':') => self.single(TokenKind::Colon),
            Some(_) => self.single(TokenKind::Unknown),
        };
        Token::new(kind, self.slice_from(start), Span { start, end: self.pos })
    }

    fn match_second(&mut self, next: char, if_yes: TokenKind, if_no: TokenKind) -> TokenKind {
        if self.second() == Some(next) {
            self.bump();
            self.bump();
            if_yes
        } else {
            self.bump();
            if_no
        }
    }

    fn single(&mut self, kind: TokenKind) -> TokenKind {
        self.bump();
        kind
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(src: &str) -> Vec<TokenKind> {
        tokenize(src)
            .into_iter()
            .filter(|t| t.kind != TokenKind::Whitespace)
            .map(|t| t.kind)
            .collect()
    }

    #[test]
    fn simple_fn() {
        let ks = kinds("fn main() { return 42; }");
        assert_eq!(
            ks,
            vec![
                TokenKind::Fn,
                TokenKind::Ident,
                TokenKind::LParen,
                TokenKind::RParen,
                TokenKind::LBrace,
                TokenKind::Return,
                TokenKind::Int,
                TokenKind::Semi,
                TokenKind::RBrace,
                TokenKind::Eof,
            ]
        );
    }

    #[test]
    fn operators() {
        let ks = kinds("a == b != c <= d >= e && f || g -> h");
        assert_eq!(
            ks,
            vec![
                TokenKind::Ident,
                TokenKind::Eq,
                TokenKind::Ident,
                TokenKind::Ne,
                TokenKind::Ident,
                TokenKind::Le,
                TokenKind::Ident,
                TokenKind::Ge,
                TokenKind::Ident,
                TokenKind::AndAnd,
                TokenKind::Ident,
                TokenKind::OrOr,
                TokenKind::Ident,
                TokenKind::Arrow,
                TokenKind::Ident,
                TokenKind::Eof,
            ]
        );
    }

    #[test]
    fn float_and_comment() {
        let ks = kinds("let x = 1.5; // hi");
        assert_eq!(
            ks,
            vec![
                TokenKind::Let,
                TokenKind::Ident,
                TokenKind::Assign,
                TokenKind::Float,
                TokenKind::Semi,
                TokenKind::LineComment,
                TokenKind::Eof,
            ]
        );
    }

    #[test]
    fn keywords_not_idents() {
        let ks = kinds("fn let if else while return true false");
        assert_eq!(
            ks,
            vec![
                TokenKind::Fn,
                TokenKind::Let,
                TokenKind::If,
                TokenKind::Else,
                TokenKind::While,
                TokenKind::Return,
                TokenKind::True,
                TokenKind::False,
                TokenKind::Eof,
            ]
        );
    }

    #[test]
    fn meitei_mayek_keywords() {
        let ks = kinds("ꯐꯧ ꯆꯀꯥ() { ꯍꯜꯂꯨ 1; }");
        assert_eq!(
            ks,
            vec![
                TokenKind::Fn,
                TokenKind::Ident,
                TokenKind::LParen,
                TokenKind::RParen,
                TokenKind::LBrace,
                TokenKind::Return,
                TokenKind::Int,
                TokenKind::Semi,
                TokenKind::RBrace,
                TokenKind::Eof,
            ]
        );
    }

    #[test]
    fn meitei_mayek_identifiers_with_vowel_signs() {
        // Identifiers containing combining vowel signs (U+ABE8 ꯨ, U+ABE5 ꯥ)
        let ks = kinds("ꯑꯔꯨꯞ ꯆꯨꯡꯃꯥꯢ");
        assert_eq!(ks, vec![TokenKind::Ident, TokenKind::Ident, TokenKind::Eof]);
    }

    #[test]
    fn strings() {
        let toks: Vec<Token> = tokenize(r#"print("hello \"x\" ꯍꯧ");"#)
            .into_iter()
            .filter(|t| t.kind != TokenKind::Whitespace)
            .collect();
        assert_eq!(
            toks.iter().map(|t| t.kind).collect::<Vec<_>>(),
            vec![
                TokenKind::Ident,
                TokenKind::LParen,
                TokenKind::Str,
                TokenKind::RParen,
                TokenKind::Semi,
                TokenKind::Eof,
            ]
        );
        assert_eq!(toks[2].text, r#""hello \"x\" ꯍꯧ""#);
    }

    #[test]
    fn unterminated_string_is_unknown() {
        let ks = kinds(r#"let x = "oops"#);
        assert_eq!(
            ks,
            vec![TokenKind::Let, TokenKind::Ident, TokenKind::Assign, TokenKind::Unknown, TokenKind::Eof]
        );
    }

    #[test]
    fn for_in_range_tokens() {
        let ks = kinds("for i in 0..10 { }");
        assert_eq!(
            ks,
            vec![
                TokenKind::For,
                TokenKind::Ident,
                TokenKind::In,
                TokenKind::Int,
                TokenKind::DotDot,
                TokenKind::Int,
                TokenKind::LBrace,
                TokenKind::RBrace,
                TokenKind::Eof,
            ]
        );
    }

    #[test]
    fn meitei_mayek_for_tokens() {
        let ks = kinds("ꯀꯥ ꯏ ꯅꯤ 0..5 { }");
        assert_eq!(
            ks,
            vec![
                TokenKind::For,
                TokenKind::Ident,
                TokenKind::In,
                TokenKind::Int,
                TokenKind::DotDot,
                TokenKind::Int,
                TokenKind::LBrace,
                TokenKind::RBrace,
                TokenKind::Eof,
            ]
        );
    }

    #[test]
    fn array_tokens() {
        let ks = kinds("let a = [1, 2, 3]; print(a[0]); a[1] = 5;");
        assert_eq!(
            ks,
            vec![
                TokenKind::Let,
                TokenKind::Ident,
                TokenKind::Assign,
                TokenKind::LBracket,
                TokenKind::Int,
                TokenKind::Comma,
                TokenKind::Int,
                TokenKind::Comma,
                TokenKind::Int,
                TokenKind::RBracket,
                TokenKind::Semi,
                TokenKind::Ident,
                TokenKind::LParen,
                TokenKind::Ident,
                TokenKind::LBracket,
                TokenKind::Int,
                TokenKind::RBracket,
                TokenKind::RParen,
                TokenKind::Semi,
                TokenKind::Ident,
                TokenKind::LBracket,
                TokenKind::Int,
                TokenKind::RBracket,
                TokenKind::Assign,
                TokenKind::Int,
                TokenKind::Semi,
                TokenKind::Eof,
            ]
        );
    }

    #[test]
    fn struct_tokens() {
        let ks = kinds("struct Point { x: int, } let p = Point { x: 1 }; print(p.x);");
        assert_eq!(
            ks,
            vec![
                TokenKind::Struct,
                TokenKind::Ident,
                TokenKind::LBrace,
                TokenKind::Ident,
                TokenKind::Colon,
                TokenKind::Ident,
                TokenKind::Comma,
                TokenKind::RBrace,
                TokenKind::Let,
                TokenKind::Ident,
                TokenKind::Assign,
                TokenKind::Ident,
                TokenKind::LBrace,
                TokenKind::Ident,
                TokenKind::Colon,
                TokenKind::Int,
                TokenKind::RBrace,
                TokenKind::Semi,
                TokenKind::Ident,
                TokenKind::LParen,
                TokenKind::Ident,
                TokenKind::Dot,
                TokenKind::Ident,
                TokenKind::RParen,
                TokenKind::Semi,
                TokenKind::Eof,
            ]
        );
    }

    #[test]
    fn enum_tokens() {
        let ks = kinds("enum Shape { Circle, } match s { Shape::Circle => 1, }");
        assert_eq!(
            ks,
            vec![
                TokenKind::Enum,
                TokenKind::Ident,
                TokenKind::LBrace,
                TokenKind::Ident,
                TokenKind::Comma,
                TokenKind::RBrace,
                TokenKind::Match,
                TokenKind::Ident,
                TokenKind::LBrace,
                TokenKind::Ident,
                TokenKind::ColonColon,
                TokenKind::Ident,
                TokenKind::FatArrow,
                TokenKind::Int,
                TokenKind::Comma,
                TokenKind::RBrace,
                TokenKind::Eof,
            ]
        );
    }

    #[test]
    fn meitei_mayek_enum_tokens() {
        let ks = kinds("ꯆꯩꯐꯥ ꯀꯨꯝ { } ꯃꯆꯨꯡ ꯈ { ꯀꯨꯝ::ꯃꯆꯥ => 1, }");
        assert_eq!(
            ks,
            vec![
                TokenKind::Enum,
                TokenKind::Ident,
                TokenKind::LBrace,
                TokenKind::RBrace,
                TokenKind::Match,
                TokenKind::Ident,
                TokenKind::LBrace,
                TokenKind::Ident,
                TokenKind::ColonColon,
                TokenKind::Ident,
                TokenKind::FatArrow,
                TokenKind::Int,
                TokenKind::Comma,
                TokenKind::RBrace,
                TokenKind::Eof,
            ]
        );
    }
}
