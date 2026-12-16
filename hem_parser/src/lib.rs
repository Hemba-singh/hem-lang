//! Hem parser — token stream to AST.

use hem_lexer::{tokenize, Span, Token, TokenKind};

#[derive(Debug)]
pub struct ParseError {
    pub message: String,
    pub token_text: String,
    pub span: Span,
}

/// An expression with the source span it was parsed from.
///
/// Equality is structural only — spans are metadata and don't participate,
/// so tests and tools can compare parsed expressions to hand-built ones.
#[derive(Debug, Clone)]
pub struct Expr {
    pub span: Span,
    pub kind: ExprKind,
}

impl PartialEq for Expr {
    fn eq(&self, other: &Self) -> bool {
        self.kind == other.kind
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum ExprKind {
    Int(i64),
    Float(f64),
    Bool(bool),
    Str(String),
    Ident(String),
    Binary {
        op: BinOp,
        lhs: Box<Expr>,
        rhs: Box<Expr>,
    },
    Unary {
        op: UnOp,
        expr: Box<Expr>,
    },
    Call {
        callee: String,
        args: Vec<Expr>,
    },
    Array(Vec<Expr>),
    Index {
        base: Box<Expr>,
        index: Box<Expr>,
    },
    Field {
        base: Box<Expr>,
        field: String,
    },
    StructLit {
        name: String,
        fields: Vec<(String, Expr)>,
    },
    VariantPath {
        enum_name: String,
        variant: String,
    },
    VariantConstr {
        enum_name: String,
        variant: String,
        value: Box<Expr>,
    },
    Match {
        scrutinee: Box<Expr>,
        arms: Vec<MatchArm>,
    },
}

impl Expr {
    pub fn new(span: Span, kind: ExprKind) -> Expr {
        Expr { span, kind }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct MatchArm {
    pub pattern: Pattern,
    pub body: Expr,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Pattern {
    Variant {
        enum_name: String,
        variant: String,
        binding: Option<String>,
    },
    Wildcard,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    Eq,
    Ne,
    Lt,
    Gt,
    Le,
    Ge,
    And,
    Or,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum UnOp {
    Neg,
    Not,
}

#[derive(Debug, PartialEq)]
pub struct FnDecl {
    pub name: String,
    pub params: Vec<Param>,
    pub ret_ty: Option<String>,
    pub body: Vec<Stmt>,
}

#[derive(Debug, PartialEq)]
pub struct Param {
    pub name: String,
    pub ty: String,
}

#[derive(Debug, PartialEq)]
pub enum Stmt {
    Let {
        name: String,
        ty: Option<String>,
        init: Expr,
    },
    Expr(Expr),
    Return(Expr),
    While {
        cond: Expr,
        body: Vec<Stmt>,
    },
    If {
        cond: Expr,
        then_body: Vec<Stmt>,
        else_body: Option<Vec<Stmt>>,
    },
    Assign {
        name: String,
        index: Option<Expr>,
        value: Expr,
    },
    FieldAssign {
        name: String,
        field: String,
        value: Expr,
    },
    For {
        var: String,
        start: Expr,
        end: Expr,
        body: Vec<Stmt>,
    },
}

#[derive(Debug, PartialEq)]
pub struct StructDecl {
    pub name: String,
    pub fields: Vec<Param>,
}

#[derive(Debug, PartialEq)]
pub struct Variant {
    pub name: String,
    pub payload_tys: Vec<String>,
}

#[derive(Debug, PartialEq)]
pub struct EnumDecl {
    pub name: String,
    pub variants: Vec<Variant>,
}

#[derive(Debug, PartialEq)]
pub struct Program {
    pub fns: Vec<FnDecl>,
    pub structs: Vec<StructDecl>,
    pub enums: Vec<EnumDecl>,
}

pub fn parse(src: &str) -> Result<Program, ParseError> {
    Parser::new(src).parse_program()
}

fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some('"') => out.push('"'),
                Some('\\') => out.push('\\'),
                Some(other) => {
                    out.push('\\');
                    out.push(other);
                }
                None => out.push('\\'),
            }
        } else {
            out.push(c);
        }
    }
    out
}

struct Parser {
    tokens: Vec<Token>,
    pos: usize,
}

impl Parser {
    fn new(src: &str) -> Parser {
        let tokens = tokenize(src)
            .into_iter()
            .filter(|t| t.kind != TokenKind::Whitespace && t.kind != TokenKind::LineComment)
            .collect();
        Parser { tokens, pos: 0 }
    }

    fn peek(&self) -> &Token {
        &self.tokens[self.pos]
    }

    fn peek_kind(&self) -> TokenKind {
        self.peek().kind
    }

    fn bump(&mut self) -> Token {
        let tok = self.tokens[self.pos].clone();
        if tok.kind != TokenKind::Eof {
            self.pos += 1;
        }
        tok
    }

    fn expect(&mut self, kind: TokenKind) -> Result<Token, ParseError> {
        if self.peek_kind() == kind {
            Ok(self.bump())
        } else {
            Err(self.error(&format!("expected {kind:?}, found {:?}", self.peek_kind())))
        }
    }

    fn error(&self, message: &str) -> ParseError {
        ParseError {
            message: message.to_string(),
            token_text: self.peek().text.clone(),
            span: self.peek().span,
        }
    }

    fn parse_program(&mut self) -> Result<Program, ParseError> {
        let mut fns = Vec::new();
        let mut structs = Vec::new();
        let mut enums = Vec::new();
        while self.peek_kind() != TokenKind::Eof {
            if self.peek_kind() == TokenKind::Struct {
                structs.push(self.parse_struct()?);
            } else if self.peek_kind() == TokenKind::Enum {
                enums.push(self.parse_enum()?);
            } else {
                fns.push(self.parse_fn()?);
            }
        }
        Ok(Program { fns, structs, enums })
    }

    fn parse_enum(&mut self) -> Result<EnumDecl, ParseError> {
        self.expect(TokenKind::Enum)?;
        let name = self.expect(TokenKind::Ident)?.text;
        self.expect(TokenKind::LBrace)?;
        let mut variants = Vec::new();
        while self.peek_kind() != TokenKind::RBrace {
            let vname = self.expect(TokenKind::Ident)?.text;
            let mut payload_tys = Vec::new();
            if self.peek_kind() == TokenKind::LParen {
                self.bump();
                while self.peek_kind() != TokenKind::RParen {
                    payload_tys.push(self.expect(TokenKind::Ident)?.text);
                    if self.peek_kind() == TokenKind::Comma {
                        self.bump();
                    }
                }
                self.expect(TokenKind::RParen)?;
            }
            variants.push(Variant { name: vname, payload_tys });
            if self.peek_kind() == TokenKind::Comma {
                self.bump();
            }
        }
        self.expect(TokenKind::RBrace)?;
        Ok(EnumDecl { name, variants })
    }

    fn parse_struct(&mut self) -> Result<StructDecl, ParseError> {
        self.expect(TokenKind::Struct)?;
        let name = self.expect(TokenKind::Ident)?.text;
        self.expect(TokenKind::LBrace)?;
        let mut fields = Vec::new();
        while self.peek_kind() != TokenKind::RBrace {
            let fname = self.expect(TokenKind::Ident)?.text;
            self.expect(TokenKind::Colon)?;
            let fty = self.expect(TokenKind::Ident)?.text;
            fields.push(Param { name: fname, ty: fty });
            if self.peek_kind() == TokenKind::Comma {
                self.bump();
            }
        }
        self.expect(TokenKind::RBrace)?;
        Ok(StructDecl { name, fields })
    }

    fn parse_fn(&mut self) -> Result<FnDecl, ParseError> {
        self.expect(TokenKind::Fn)?;
        let name = self.expect(TokenKind::Ident)?.text;
        self.expect(TokenKind::LParen)?;
        let mut params = Vec::new();
        if self.peek_kind() != TokenKind::RParen {
            loop {
                let pname = self.expect(TokenKind::Ident)?.text;
                self.expect(TokenKind::Colon)?;
                let pty = self.expect(TokenKind::Ident)?.text;
                params.push(Param { name: pname, ty: pty });
                if self.peek_kind() == TokenKind::Comma {
                    self.bump();
                } else {
                    break;
                }
            }
        }
        self.expect(TokenKind::RParen)?;
        let ret_ty = if self.peek_kind() == TokenKind::Arrow {
            self.bump();
            Some(self.expect(TokenKind::Ident)?.text)
        } else {
            None
        };
        self.expect(TokenKind::LBrace)?;
        let body = self.parse_block()?;
        Ok(FnDecl { name, params, ret_ty, body })
    }

    fn parse_block(&mut self) -> Result<Vec<Stmt>, ParseError> {
        let mut stmts = Vec::new();
        while self.peek_kind() != TokenKind::RBrace {
            stmts.push(self.parse_stmt()?);
        }
        self.expect(TokenKind::RBrace)?;
        Ok(stmts)
    }

    fn parse_stmt(&mut self) -> Result<Stmt, ParseError> {
        match self.peek_kind() {
            TokenKind::Let => self.parse_let(),
            TokenKind::Return => {
                self.bump();
                let value = self.parse_expr()?;
                self.expect(TokenKind::Semi)?;
                Ok(Stmt::Return(value))
            }
            TokenKind::While => {
                self.bump();
                let cond = self.parse_expr()?;
                self.expect(TokenKind::LBrace)?;
                let body = self.parse_block()?;
                Ok(Stmt::While { cond, body })
            }
            TokenKind::If => {
                self.bump();
                let cond = self.parse_expr()?;
                self.expect(TokenKind::LBrace)?;
                let then_body = self.parse_block()?;
                let else_body = if self.peek_kind() == TokenKind::Else {
                    self.bump();
                    self.expect(TokenKind::LBrace)?;
                    Some(self.parse_block()?)
                } else {
                    None
                };
                Ok(Stmt::If { cond, then_body, else_body })
            }
            TokenKind::For => {
                self.bump();
                let var = self.expect(TokenKind::Ident)?.text;
                self.expect(TokenKind::In)?;
                let start = self.parse_expr()?;
                self.expect(TokenKind::DotDot)?;
                let end = self.parse_expr()?;
                self.expect(TokenKind::LBrace)?;
                let body = self.parse_block()?;
                Ok(Stmt::For { var, start, end, body })
            }
            TokenKind::Ident
                if self.tokens.get(self.pos + 1).map(|t| &t.kind)
                    == Some(&TokenKind::Assign) =>
            {
                let name = self.bump().text;
                self.bump(); // =
                let value = self.parse_expr()?;
                self.expect(TokenKind::Semi)?;
                Ok(Stmt::Assign { name, index: None, value })
            }
            TokenKind::Ident
                if self.tokens.get(self.pos + 1).map(|t| &t.kind)
                    == Some(&TokenKind::LBracket) =>
            {
                let name = self.bump().text;
                self.expect(TokenKind::LBracket)?;
                let index = self.parse_expr()?;
                self.expect(TokenKind::RBracket)?;
                self.expect(TokenKind::Assign)?;
                let value = self.parse_expr()?;
                self.expect(TokenKind::Semi)?;
                Ok(Stmt::Assign { name, index: Some(index), value })
            }
            TokenKind::Ident
                if self.tokens.get(self.pos + 1).map(|t| &t.kind) == Some(&TokenKind::Dot)
                    && self.tokens.get(self.pos + 3).map(|t| &t.kind)
                        == Some(&TokenKind::Assign) =>
            {
                let name = self.bump().text;
                self.expect(TokenKind::Dot)?;
                let field = self.expect(TokenKind::Ident)?.text;
                self.expect(TokenKind::Assign)?;
                let value = self.parse_expr()?;
                self.expect(TokenKind::Semi)?;
                Ok(Stmt::FieldAssign { name, field, value })
            }
            _ => {
                let expr = self.parse_expr()?;
                self.expect(TokenKind::Semi)?;
                Ok(Stmt::Expr(expr))
            }
        }
    }

    fn parse_let(&mut self) -> Result<Stmt, ParseError> {
        self.expect(TokenKind::Let)?;
        let name = self.expect(TokenKind::Ident)?.text;
        let ty = if self.peek_kind() == TokenKind::Colon {
            self.bump();
            Some(self.expect(TokenKind::Ident)?.text)
        } else {
            None
        };
        self.expect(TokenKind::Assign)?;
        let init = self.parse_expr()?;
        self.expect(TokenKind::Semi)?;
        Ok(Stmt::Let { name, ty, init })
    }

    fn parse_expr(&mut self) -> Result<Expr, ParseError> {
        self.parse_or()
    }

    fn parse_or(&mut self) -> Result<Expr, ParseError> {
        let mut lhs = self.parse_and()?;
        while self.peek_kind() == TokenKind::OrOr {
            self.bump();
            let rhs = self.parse_and()?;
            let span = lhs.span.join(rhs.span);
            lhs = Expr::new(span, ExprKind::Binary { op: BinOp::Or, lhs: Box::new(lhs), rhs: Box::new(rhs) });
        }
        Ok(lhs)
    }

    fn parse_and(&mut self) -> Result<Expr, ParseError> {
        let mut lhs = self.parse_comparison()?;
        while self.peek_kind() == TokenKind::AndAnd {
            self.bump();
            let rhs = self.parse_comparison()?;
            let span = lhs.span.join(rhs.span);
            lhs = Expr::new(span, ExprKind::Binary { op: BinOp::And, lhs: Box::new(lhs), rhs: Box::new(rhs) });
        }
        Ok(lhs)
    }

    fn parse_comparison(&mut self) -> Result<Expr, ParseError> {
        let mut lhs = self.parse_additive()?;
        loop {
            let op = match self.peek_kind() {
                TokenKind::Eq => BinOp::Eq,
                TokenKind::Ne => BinOp::Ne,
                TokenKind::Lt => BinOp::Lt,
                TokenKind::Gt => BinOp::Gt,
                TokenKind::Le => BinOp::Le,
                TokenKind::Ge => BinOp::Ge,
                _ => break,
            };
            self.bump();
            let rhs = self.parse_additive()?;
            let span = lhs.span.join(rhs.span);
            lhs = Expr::new(span, ExprKind::Binary { op, lhs: Box::new(lhs), rhs: Box::new(rhs) });
        }
        Ok(lhs)
    }

    fn parse_additive(&mut self) -> Result<Expr, ParseError> {
        let mut lhs = self.parse_multiplicative()?;
        loop {
            let op = match self.peek_kind() {
                TokenKind::Plus => BinOp::Add,
                TokenKind::Minus => BinOp::Sub,
                _ => break,
            };
            self.bump();
            let rhs = self.parse_multiplicative()?;
            let span = lhs.span.join(rhs.span);
            lhs = Expr::new(span, ExprKind::Binary { op, lhs: Box::new(lhs), rhs: Box::new(rhs) });
        }
        Ok(lhs)
    }

    fn parse_multiplicative(&mut self) -> Result<Expr, ParseError> {
        let mut lhs = self.parse_unary()?;
        loop {
            let op = match self.peek_kind() {
                TokenKind::Star => BinOp::Mul,
                TokenKind::Slash => BinOp::Div,
                TokenKind::Percent => BinOp::Rem,
                _ => break,
            };
            self.bump();
            let rhs = self.parse_unary()?;
            let span = lhs.span.join(rhs.span);
            lhs = Expr::new(span, ExprKind::Binary { op, lhs: Box::new(lhs), rhs: Box::new(rhs) });
        }
        Ok(lhs)
    }

    fn parse_unary(&mut self) -> Result<Expr, ParseError> {
        match self.peek_kind() {
            TokenKind::Minus => {
                let start = self.bump().span;
                let expr = self.parse_unary()?;
                let span = start.join(expr.span);
                Ok(Expr::new(span, ExprKind::Unary { op: UnOp::Neg, expr: Box::new(expr) }))
            }
            TokenKind::Bang => {
                let start = self.bump().span;
                let expr = self.parse_unary()?;
                let span = start.join(expr.span);
                Ok(Expr::new(span, ExprKind::Unary { op: UnOp::Not, expr: Box::new(expr) }))
            }
            _ => self.parse_postfix(),
        }
    }

    fn parse_primary(&mut self) -> Result<Expr, ParseError> {
        match self.peek_kind() {
            TokenKind::Int => {
                let tok = self.bump();
                let value: i64 = tok.text.parse().map_err(|_| self.error("invalid integer literal"))?;
                Ok(Expr::new(tok.span, ExprKind::Int(value)))
            }
            TokenKind::Float => {
                let tok = self.bump();
                let value: f64 = tok.text.parse().map_err(|_| self.error("invalid float literal"))?;
                Ok(Expr::new(tok.span, ExprKind::Float(value)))
            }
            TokenKind::Str => {
                let tok = self.bump();
                let text = unescape(&tok.text[1..tok.text.len() - 1]);
                Ok(Expr::new(tok.span, ExprKind::Str(text)))
            }
            TokenKind::True => {
                let span = self.bump().span;
                Ok(Expr::new(span, ExprKind::Bool(true)))
            }
            TokenKind::False => {
                let span = self.bump().span;
                Ok(Expr::new(span, ExprKind::Bool(false)))
            }
            TokenKind::Match => {
                let start = self.bump().span;
                let scrutinee = self.expect(TokenKind::Ident)?;
                let scrutinee = Expr::new(scrutinee.span, ExprKind::Ident(scrutinee.text));
                self.expect(TokenKind::LBrace)?;
                let mut arms = Vec::new();
                while self.peek_kind() != TokenKind::RBrace {
                    let arm_start = self.peek().span;
                    let pattern = if self.peek_kind() == TokenKind::Ident
                        && self.peek().text != "_"
                    {
                        let enum_name = self.bump().text;
                        self.expect(TokenKind::ColonColon)?;
                        let variant = self.expect(TokenKind::Ident)?.text;
                        let binding = if self.peek_kind() == TokenKind::LParen {
                            self.bump();
                            let b = self.expect(TokenKind::Ident)?.text;
                            self.expect(TokenKind::RParen)?;
                            Some(b)
                        } else {
                            None
                        };
                        Pattern::Variant { enum_name, variant, binding }
                    } else {
                        self.bump();
                        Pattern::Wildcard
                    };
                    self.expect(TokenKind::FatArrow)?;
                    let body = self.parse_expr()?;
                    let span = arm_start.join(body.span);
                    arms.push(MatchArm { pattern, body, span });
                    if self.peek_kind() == TokenKind::Comma {
                        self.bump();
                    }
                }
                let end = self.expect(TokenKind::RBrace)?.span;
                Ok(Expr::new(start.join(end), ExprKind::Match { scrutinee: Box::new(scrutinee), arms }))
            }
            TokenKind::Ident | TokenKind::Print | TokenKind::Input | TokenKind::Len | TokenKind::Typeof => {
                let tok = self.bump();
                let name = tok.text;
                if self.peek_kind() == TokenKind::ColonColon {
                    self.bump();
                    let variant = self.expect(TokenKind::Ident)?;
                    let vtext = variant.text;
                    if self.peek_kind() == TokenKind::LParen {
                        self.bump();
                        let value = self.parse_expr()?;
                        let end = self.expect(TokenKind::RParen)?.span;
                        let span = tok.span.join(end);
                        Ok(Expr::new(span, ExprKind::VariantConstr { enum_name: name, variant: vtext, value: Box::new(value) }))
                    } else {
                        let span = tok.span.join(variant.span);
                        Ok(Expr::new(span, ExprKind::VariantPath { enum_name: name, variant: vtext }))
                    }
                } else if self.peek_kind() == TokenKind::LParen {
                    self.bump();
                    let mut args = Vec::new();
                    if self.peek_kind() != TokenKind::RParen {
                        loop {
                            args.push(self.parse_expr()?);
                            if self.peek_kind() == TokenKind::Comma {
                                self.bump();
                            } else {
                                break;
                            }
                        }
                    }
                    let end = self.expect(TokenKind::RParen)?.span;
                    Ok(Expr::new(tok.span.join(end), ExprKind::Call { callee: name, args }))
                } else if self.peek_kind() == TokenKind::LBrace
                    && self.tokens.get(self.pos + 1).map(|t| &t.kind) == Some(&TokenKind::Ident)
                    && self.tokens.get(self.pos + 2).map(|t| &t.kind) == Some(&TokenKind::Colon)
                {
                    self.bump();
                    let mut fields = Vec::new();
                    while self.peek_kind() != TokenKind::RBrace {
                        let fname = self.expect(TokenKind::Ident)?.text;
                        self.expect(TokenKind::Colon)?;
                        let value = self.parse_expr()?;
                        fields.push((fname, value));
                        if self.peek_kind() == TokenKind::Comma {
                            self.bump();
                        }
                    }
                    let end = self.expect(TokenKind::RBrace)?.span;
                    Ok(Expr::new(tok.span.join(end), ExprKind::StructLit { name, fields }))
                } else {
                    Ok(Expr::new(tok.span, ExprKind::Ident(name)))
                }
            }
            TokenKind::LParen => {
                self.bump();
                let expr = self.parse_expr()?;
                self.expect(TokenKind::RParen)?;
                Ok(expr)
            }
            TokenKind::LBracket => {
                let start = self.bump().span;
                let mut items = Vec::new();
                if self.peek_kind() != TokenKind::RBracket {
                    loop {
                        items.push(self.parse_expr()?);
                        if self.peek_kind() == TokenKind::Comma {
                            self.bump();
                        } else {
                            break;
                        }
                    }
                }
                let end = self.expect(TokenKind::RBracket)?.span;
                Ok(Expr::new(start.join(end), ExprKind::Array(items)))
            }
            _ => Err(self.error("expected expression")),
        }
    }

    fn parse_postfix(&mut self) -> Result<Expr, ParseError> {
        let mut expr = self.parse_primary()?;
        loop {
            if self.peek_kind() == TokenKind::LBracket {
                self.bump();
                let index = self.parse_expr()?;
                let end = self.expect(TokenKind::RBracket)?.span;
                let span = expr.span.join(end);
                expr = Expr::new(span, ExprKind::Index { base: Box::new(expr), index: Box::new(index) });
            } else if self.peek_kind() == TokenKind::Dot {
                self.bump();
                let field = self.expect(TokenKind::Ident)?;
                let span = expr.span.join(field.span);
                let field = field.text;
                expr = Expr::new(span, ExprKind::Field { base: Box::new(expr), field });
            } else {
                break;
            }
        }
        Ok(expr)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_full_program() {
        let src = r#"
            fn add(a: int, b: int) -> int {
                return a + b;
            }

            fn main() {
                let x = add(2, 3) * 10;
                while x > 0 {
                    x = x - 1;
                }
                if x == 0 {
                    print(x);
                } else {
                    print(x + 1);
                }
            }
        "#;
        let prog = parse(src).expect("parse failed");
        assert_eq!(prog.fns.len(), 2);
        assert_eq!(prog.fns[0].name, "add");
        assert_eq!(prog.fns[0].ret_ty, Some("int".to_string()));
        assert_eq!(prog.fns[1].body.len(), 3);
    }

    #[test]
    fn if_else_parses() {
        let prog = parse("fn main() { if x { y(); } else { z(); } }").expect("parse failed");
        assert_eq!(prog.fns[0].body.len(), 1);
    }

    #[test]
    fn precedence_works() {
        let prog = parse("fn main() { let x = 1 + 2 * 3; }").expect("parse failed");
        match &prog.fns[0].body[0] {
            Stmt::Let { init, .. } => match &init.kind {
                ExprKind::Binary { op, lhs, rhs } => {
                    assert_eq!(*op, BinOp::Add);
                    assert_eq!(lhs.kind, ExprKind::Int(1));
                    match &rhs.kind {
                        ExprKind::Binary { op, .. } => assert_eq!(*op, BinOp::Mul),
                        other => panic!("expected mul, got {other:?}"),
                    }
                }
                other => panic!("expected binary, got {other:?}"),
            },
            other => panic!("expected let, got {other:?}"),
        }
    }

    #[test]
    fn string_parses_with_escapes() {
        let prog = parse(r#"fn main() { print("hello\nworld \"x\""); }"#).expect("parse failed");
        match &prog.fns[0].body[0] {
            Stmt::Expr(expr) => match &expr.kind {
                ExprKind::Call { callee, args } => {
                    assert_eq!(callee, "print");
                    assert_eq!(args[0].kind, ExprKind::Str("hello\nworld \"x\"".to_string()));
                }
                other => panic!("expected call, got {other:?}"),
            },
            other => panic!("expected expr stmt, got {other:?}"),
        }
    }

    #[test]
    fn meitei_mayek_string_parses() {
        let prog = parse(r#"fn main() { print("ꯀꯥꯏꯕꯥ ꯅꯪ ꯂꯥꯏꯔꯨ"); }"#).expect("parse failed");
        match &prog.fns[0].body[0] {
            Stmt::Expr(expr) => match &expr.kind {
                ExprKind::Call { args, .. } => {
                    assert_eq!(args[0].kind, ExprKind::Str("ꯀꯥꯏꯕꯥ ꯅꯪ ꯂꯥꯏꯔꯨ".to_string()));
                }
                other => panic!("expected call, got {other:?}"),
            },
            other => panic!("expected call, got {other:?}"),
        }
    }

    #[test]
    fn for_loop_parses() {
        let prog = parse("fn main() { for i in 0..5 { print(i); } }").expect("parse failed");
        match &prog.fns[0].body[0] {
            Stmt::For { var, start, end, body } => {
                assert_eq!(var, "i");
                assert_eq!(start.kind, ExprKind::Int(0));
                assert_eq!(end.kind, ExprKind::Int(5));
                assert_eq!(body.len(), 1);
            }
            other => panic!("expected for, got {other:?}"),
        }
    }

    #[test]
    fn meitei_mayek_for_parses() {
        let prog = parse("fn main() { ꯀꯥ ꏏ ꯅꯤ 0..3 { ꯑꯔꯨꯅꯥ(ꏏ); } }").expect("parse failed");
        match &prog.fns[0].body[0] {
            Stmt::For { var, start, end, .. } => {
                assert_eq!(var, "ꏏ");
                assert_eq!(start.kind, ExprKind::Int(0));
                assert_eq!(end.kind, ExprKind::Int(3));
            }
            other => panic!("expected for, got {other:?}"),
        }
    }

    #[test]
    fn array_literal_parses() {
        let prog = parse("fn main() { let a = [1, 2, 3]; }").expect("parse failed");
        match &prog.fns[0].body[0] {
            Stmt::Let { init, .. } => {
                let expected = ExprKind::Array(vec![
                    Expr::new(Span::ZERO, ExprKind::Int(1)),
                    Expr::new(Span::ZERO, ExprKind::Int(2)),
                    Expr::new(Span::ZERO, ExprKind::Int(3)),
                ]);
                assert_eq!(init.kind, expected);
            }
            other => panic!("expected let, got {other:?}"),
        }
    }

    #[test]
    fn index_expression_parses() {
        let prog = parse("fn main() { print(a[0] + a[1]); }").expect("parse failed");
        match &prog.fns[0].body[0] {
            Stmt::Expr(expr) => match &expr.kind {
                ExprKind::Call { args, .. } => match &args[0].kind {
                    ExprKind::Binary { lhs, rhs, .. } => {
                        assert_eq!(lhs.kind, ExprKind::Index { base: Box::new(Expr::new(Span::ZERO, ExprKind::Ident("a".into()))), index: Box::new(Expr::new(Span::ZERO, ExprKind::Int(0))) });
                        assert_eq!(rhs.kind, ExprKind::Index { base: Box::new(Expr::new(Span::ZERO, ExprKind::Ident("a".into()))), index: Box::new(Expr::new(Span::ZERO, ExprKind::Int(1))) });
                    }
                    other => panic!("expected binary, got {other:?}"),
                },
                other => panic!("expected call, got {other:?}"),
            },
            other => panic!("expected call, got {other:?}"),
        }
    }

    #[test]
    fn index_assign_parses() {
        let prog = parse("fn main() { a[2] = 5; }").expect("parse failed");
        match &prog.fns[0].body[0] {
            Stmt::Assign { name, index, value } => {
                assert_eq!(name, "a");
                assert_eq!(index.as_ref().map(|e| e.kind.clone()), Some(ExprKind::Int(2)));
                assert_eq!(value.kind, ExprKind::Int(5));
            }
            other => panic!("expected assign, got {other:?}"),
        }
    }

    #[test]
    fn meitei_mayek_array_parses() {
        let prog = parse("fn main() { let ꯑꯔꯤꯕ = [10, 20]; ꯑꯔꯤꯕ[1] = 30; ꯑꯔꯨꯅꯥ(ꯑꯔꯤꯕ[1]); }").expect("parse failed");
        match &prog.fns[0].body[1] {
            Stmt::Assign { name, index, .. } => {
                assert_eq!(name, "ꯑꯔꯤꯕ");
                assert_eq!(index.as_ref().map(|e| e.kind.clone()), Some(ExprKind::Int(1)));
            }
            other => panic!("expected index assign, got {other:?}"),
        }
        match &prog.fns[0].body[2] {
            Stmt::Expr(expr) => match &expr.kind {
                ExprKind::Call { args, .. } => {
                    assert_eq!(args[0].kind, ExprKind::Index { base: Box::new(Expr::new(Span::ZERO, ExprKind::Ident("ꯑꯔꯤꯕ".into()))), index: Box::new(Expr::new(Span::ZERO, ExprKind::Int(1))) });
                }
                other => panic!("expected call, got {other:?}"),
            },
            other => panic!("expected call, got {other:?}"),
        }
    }

    #[test]
    fn struct_decl_parses() {
        let prog = parse("struct Point { x: int, y: int, } fn main() {}").expect("parse failed");
        assert_eq!(prog.structs.len(), 1);
        assert_eq!(prog.structs[0].name, "Point");
        assert_eq!(prog.structs[0].fields.len(), 2);
        assert_eq!(prog.structs[0].fields[0].name, "x");
        assert_eq!(prog.structs[0].fields[0].ty, "int");
        assert_eq!(prog.structs[0].fields[1].name, "y");
        assert_eq!(prog.structs[0].fields[1].ty, "int");
    }

    #[test]
    fn struct_literal_and_field_access_parses() {
        let prog = parse("fn main() { let p = Point { x: 10, y: 20 }; print(p.x); }").expect("parse failed");
        match &prog.fns[0].body[0] {
            Stmt::Let { name, init, .. } => {
                assert_eq!(name, "p");
                match &init.kind {
                    ExprKind::StructLit { name, fields } => {
                        assert_eq!(name, "Point");
                        assert_eq!(fields.len(), 2);
                        assert_eq!(fields[0].0, "x");
                        assert_eq!(fields[0].1.kind, ExprKind::Int(10));
                        assert_eq!(fields[1].0, "y");
                        assert_eq!(fields[1].1.kind, ExprKind::Int(20));
                    }
                    other => panic!("expected struct lit, got {other:?}"),
                }
            }
            other => panic!("expected let, got {other:?}"),
        }
        match &prog.fns[0].body[1] {
            Stmt::Expr(expr) => match &expr.kind {
                ExprKind::Call { args, .. } => {
                    assert_eq!(
                        args[0].kind,
                        ExprKind::Field {
                            base: Box::new(Expr::new(Span::ZERO, ExprKind::Ident("p".into()))),
                            field: "x".into()
                        }
                    );
                }
                other => panic!("expected call, got {other:?}"),
            },
            other => panic!("expected call, got {other:?}"),
        }
    }

    #[test]
    fn field_assign_parses() {
        let prog = parse("fn main() { p.x = 99; }").expect("parse failed");
        match &prog.fns[0].body[0] {
            Stmt::FieldAssign { name, field, value } => {
                assert_eq!(name, "p");
                assert_eq!(field, "x");
                assert_eq!(value.kind, ExprKind::Int(99));
            }
            other => panic!("expected field assign, got {other:?}"),
        }
    }

    #[test]
    fn meitei_mayek_struct_parses() {
        let prog = parse("ꯀꯨꯝꯍꯧ ꯃꯄꯨ { ꯃꯤꯡ: str, } fn main() { let m = ꯃꯄꯨ { ꯃꯤꯡ: \"ꯍꯦꯝ\" }; print(m.ꯃꯤꯡ); }").expect("parse failed");
        assert_eq!(prog.structs.len(), 1);
        assert_eq!(prog.structs[0].name, "ꯃꯄꯨ");
        assert_eq!(prog.structs[0].fields[0].name, "ꯃꯤꯡ");
        assert_eq!(prog.structs[0].fields[0].ty, "str");
    }

    #[test]
    fn enum_decl_parses() {
        let prog = parse("enum Shape { Circle, Square } fn main() {}").expect("parse failed");
        assert_eq!(prog.enums.len(), 1);
        assert_eq!(prog.enums[0].name, "Shape");
        assert_eq!(
            prog.enums[0].variants,
            vec![
                Variant { name: "Circle".into(), payload_tys: Vec::new() },
                Variant { name: "Square".into(), payload_tys: Vec::new() },
            ]
        );
    }

    #[test]
    fn meitei_mayek_enum_decl_parses() {
        let prog = parse("ꯆꯩꯐꯥ ꯀꯨꯝ { ꯃꯆꯥ, ꯑꯍꯦꯝ, } fn main() {}").expect("parse failed");
        assert_eq!(prog.enums.len(), 1);
        assert_eq!(prog.enums[0].name, "ꯀꯨꯝ");
        assert_eq!(
            prog.enums[0].variants,
            vec![
                Variant { name: "ꯃꯆꯥ".into(), payload_tys: Vec::new() },
                Variant { name: "ꯑꯍꯦꯝ".into(), payload_tys: Vec::new() },
            ]
        );
    }

    #[test]
    fn variant_path_parses() {
        let prog = parse("fn main() { let s = Shape::Circle; }").expect("parse failed");
        match &prog.fns[0].body[0] {
            Stmt::Let { init, .. } => {
                assert_eq!(init.kind, ExprKind::VariantPath { enum_name: "Shape".into(), variant: "Circle".into() });
            }
            other => panic!("expected variant path, got {other:?}"),
        }
    }

    #[test]
    fn match_expression_parses() {
        let prog = parse("fn main() { let x = match s { Shape::Circle => 1, Shape::Square => 2, _ => 0 }; }").expect("parse failed");
        match &prog.fns[0].body[0] {
            Stmt::Let { init, .. } => match &init.kind {
                ExprKind::Match { scrutinee, arms } => {
                    assert_eq!(scrutinee.kind, ExprKind::Ident("s".into()));
                    assert_eq!(arms.len(), 3);
                    assert_eq!(arms[0].pattern, Pattern::Variant { enum_name: "Shape".into(), variant: "Circle".into(), binding: None });
                    assert_eq!(arms[0].body.kind, ExprKind::Int(1));
                    assert_eq!(arms[1].pattern, Pattern::Variant { enum_name: "Shape".into(), variant: "Square".into(), binding: None });
                    assert_eq!(arms[2].pattern, Pattern::Wildcard);
                    assert_eq!(arms[2].body.kind, ExprKind::Int(0));
                }
                other => panic!("expected match, got {other:?}"),
            },
            other => panic!("expected match, got {other:?}"),
        }
    }

    #[test]
    fn meitei_mayek_match_parses() {
        let prog = parse("fn main() { let x = ꯃꯆꯨꯡ ꯈ { ꯀꯨꯝ::ꯃꯆꯥ => 1, _ => 0 }; }").expect("parse failed");
        match &prog.fns[0].body[0] {
            Stmt::Let { init, .. } => match &init.kind {
                ExprKind::Match { scrutinee, arms } => {
                    assert_eq!(scrutinee.kind, ExprKind::Ident("ꯈ".into()));
                    assert_eq!(arms.len(), 2);
                    assert_eq!(arms[0].pattern, Pattern::Variant { enum_name: "ꯀꯨꯝ".into(), variant: "ꯃꯆꯥ".into(), binding: None });
                    assert_eq!(arms[0].body.kind, ExprKind::Int(1));
                    assert_eq!(arms[1].pattern, Pattern::Wildcard);
                }
                other => panic!("expected match, got {other:?}"),
            },
            other => panic!("expected match, got {other:?}"),
        }
    }

    #[test]
    fn payload_enum_decl_parses() {
        let prog = parse("enum Option { Some(int), None } fn main() {}").expect("parse failed");
        assert_eq!(
            prog.enums[0].variants,
            vec![
                Variant { name: "Some".into(), payload_tys: vec!["int".into()] },
                Variant { name: "None".into(), payload_tys: Vec::new() },
            ]
        );
    }

    #[test]
    fn binding_pattern_parses() {
        let prog = parse("fn main() { let x = match o { Option::Some(v) => v * 2, Option::None => 0 }; }").expect("parse failed");
        match &prog.fns[0].body[0] {
            Stmt::Let { init, .. } => match &init.kind {
                ExprKind::Match { arms, .. } => {
                    assert_eq!(arms[0].pattern, Pattern::Variant { enum_name: "Option".into(), variant: "Some".into(), binding: Some("v".into()) });
                    assert_eq!(arms[1].pattern, Pattern::Variant { enum_name: "Option".into(), variant: "None".into(), binding: None });
                }
                other => panic!("expected match, got {other:?}"),
            },
            other => panic!("expected let, got {other:?}"),
        }
    }

    #[test]
    fn variant_constructor_parses() {
        let prog = parse("fn main() { let o = Option::Some(42); }").expect("parse failed");
        match &prog.fns[0].body[0] {
            Stmt::Let { init, .. } => {
                assert_eq!(
                    init.kind,
                    ExprKind::VariantConstr {
                        enum_name: "Option".into(),
                        variant: "Some".into(),
                        value: Box::new(Expr::new(Span::ZERO, ExprKind::Int(42)))
                    }
                );
            }
            other => panic!("expected variant constructor, got {other:?}"),
        }
    }

    #[test]
    fn meitei_mayek_payload_enum_parses() {
        let prog = parse("ꯆꯩꯐꯥ ꯐꯜ { ꯏꯪꯉꯣꯟ(int), ꯆꯥꯡꯗ꯭ꯔꯥ } fn main() {}").expect("parse failed");
        assert_eq!(
            prog.enums[0].variants,
            vec![
                Variant { name: "ꯏꯪꯉꯣꯟ".into(), payload_tys: vec!["int".into()] },
                Variant { name: "ꯆꯥꯡꯗ꯭ꯔꯥ".into(), payload_tys: Vec::new() },
            ]
        );
    }
}
