//! Hem interpreter — runs Hem programs directly, no Rust toolchain needed.
//!
//! A tree-walking interpreter over the hem_parser AST. `hem check` runs first
//! at the CLI level, so the interpreter can assume well-typed programs and
//! panic on internal invariant violations rather than re-validating types.

use hem_parser::{Expr, ExprKind, Pattern, Program, Stmt};
use std::collections::HashMap;
use std::fmt;
use std::io::{self, BufRead};
use std::rc::Rc;

#[derive(Clone, Debug)]
pub enum Value {
    Int(i64),
    Float(f64),
    Bool(bool),
    Str(String),
    Array(Rc<Vec<Value>>),
    Struct(Rc<StructVal>),
    Variant(Rc<VariantVal>),
    Unit,
}

#[derive(Debug)]
pub struct StructVal {
    pub name: String,
    pub fields: HashMap<String, Value>,
}

#[derive(Debug)]
pub struct VariantVal {
    pub enum_name: String,
    pub variant: String,
    pub payload: Option<Value>,
}

impl Value {
    pub fn type_name(&self) -> &'static str {
        match self {
            Value::Int(_) => "int",
            Value::Float(_) => "float",
            Value::Bool(_) => "bool",
            Value::Str(_) => "str",
            Value::Array(_) => "array",
            Value::Struct(_) => "struct",
            Value::Variant(_) => "enum",
            Value::Unit => "()",
        }
    }
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Value::Int(v) => write!(f, "{v}"),
            Value::Float(v) => write!(f, "{v}"),
            Value::Bool(v) => write!(f, "{v}"),
            Value::Str(v) => write!(f, "{v}"),
            Value::Array(items) => {
                write!(f, "[")?;
                for (i, v) in items.iter().enumerate() {
                    if i > 0 {
                        write!(f, ", ")?;
                    }
                    write!(f, "{v}")?;
                }
                write!(f, "]")
            }
            Value::Struct(s) => {
                write!(f, "{} {{ ", s.name)?;
                for (i, (k, v)) in s.fields.iter().enumerate() {
                    if i > 0 {
                        write!(f, ", ")?;
                    }
                    write!(f, "{k}: {v}")?;
                }
                write!(f, " }}")
            }
            Value::Variant(v) => match &v.payload {
                Some(p) => write!(f, "{}::{}({p})", v.enum_name, v.variant),
                None => write!(f, "{}::{}", v.enum_name, v.variant),
            },
            Value::Unit => write!(f, "()"),
        }
    }
}

/// A runtime failure: unreachable in well-typed programs, but the interpreter
/// reports them gracefully instead of panicking.
#[derive(Debug)]
pub struct InterpError {
    pub message: String,
    pub line: usize,
    pub col: usize,
}

impl InterpError {
    fn new(message: impl Into<String>, span: hem_lexer::Span, src: &str) -> InterpError {
        let (line, col) = line_col(src, span.start);
        InterpError { message: message.into(), line, col }
    }
}

/// byte offset -> 1-based (line, col)
fn line_col(src: &str, offset: usize) -> (usize, usize) {
    let clamped = offset.min(src.len());
    let before = &src[..clamped];
    let line = before.matches('\n').count() + 1;
    let col = before.rfind('\n').map(|i| i + 1).unwrap_or(0);
    let col = src[col..clamped].chars().count() + 1;
    (line, col)
}

impl fmt::Display for InterpError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "runtime error at {}:{}: {}", self.line, self.col, self.message)
    }
}

struct Frame {
    vars: HashMap<String, Value>,
}

pub struct Interp<'src> {
    fns: HashMap<String, &'src hem_parser::FnDecl>,
    frames: Vec<Frame>,
    src: &'src str,
    out: String,
}

/// Runs the program's entry point and returns its full output.
///
/// The entry point is `main` (English) or its Meitei Mayek alias, matching
/// hemc's transpiler.
pub fn run(program: &Program, src: &str) -> Result<String, InterpError> {
    let mut interp = Interp::new(program, src);
    let entry = interp
        .fns
        .get("main")
        .or_else(|| interp.fns.get("ꯆꯨꯡꯃꯥꯢ"))
        .ok_or_else(|| InterpError {
            message: "no `main` function found".into(),
            line: 1,
            col: 1,
        })?;
    // take a copy of the name so the borrow of interp.fns ends here
    let entry_name = if interp.fns.contains_key("main") { "main" } else { "ꯆꯨꯡꯃꯥꯢ" };
    interp.call(entry_name, &[], entry, hem_lexer::Span::ZERO)?;
    Ok(std::mem::take(&mut interp.out))
}

/// Prints each value as it is produced by `print`/`print_str` builtins.
pub fn run_stdout(program: &Program, src: &str) -> Result<(), InterpError> {
    run(program, src).map(|out| print!("{out}"))
}

impl<'src> Interp<'src> {
    fn new(program: &'src Program, src: &'src str) -> Interp<'src> {
        let fns = program.fns.iter().map(|f| (f.name.clone(), f)).collect();
        Interp { fns, frames: vec![Frame { vars: HashMap::new() }], src, out: String::new() }
    }

    fn out(&mut self, s: &str) {
        self.out.push_str(s);
    }

    fn err(&self, message: impl Into<String>, span: hem_lexer::Span) -> InterpError {
        InterpError::new(message, span, self.src)
    }

    fn call(
        &mut self,
        name: &str,
        args: &[Value],
        decl: &'src hem_parser::FnDecl,
        span: hem_lexer::Span,
    ) -> Result<Value, InterpError> {
        if args.len() != decl.params.len() {
            return Err(self.err(
                format!(
                    "`{name}` expects {} argument{}, got {}",
                    decl.params.len(),
                    if decl.params.len() == 1 { "" } else { "s" },
                    args.len()
                ),
                span,
            ));
        }
        let mut frame = Frame { vars: HashMap::new() };
        for (p, v) in decl.params.iter().zip(args) {
            frame.vars.insert(p.name.clone(), v.clone());
        }
        self.frames.push(frame);
        let result = self.exec_block(&decl.body).map(|flow| match flow {
            Flow::Next => Value::Unit,
            Flow::Return(v) => v,
        });
        self.frames.pop();
        result
    }

    fn exec_block(&mut self, body: &[Stmt]) -> Result<Flow, InterpError> {
        for stmt in body {
            match self.exec_stmt(stmt)? {
                Flow::Next => {}
                ret => return Ok(ret),
            }
        }
        Ok(Flow::Next)
    }

    fn lookup(&self, name: &str, span: hem_lexer::Span) -> Result<Value, InterpError> {
        self.frames
            .last()
            .and_then(|f| f.vars.get(name))
            .cloned()
            .ok_or_else(|| self.err(format!("undefined variable `{name}`"), span))
    }

    fn assign(&mut self, name: &str, value: Value, span: hem_lexer::Span) -> Result<(), InterpError> {
        let frame = self.frames.last_mut().unwrap();
        if !frame.vars.contains_key(name) {
            return Err(self.err(format!("undefined variable `{name}`"), span));
        }
        frame.vars.insert(name.to_string(), value);
        Ok(())
    }

    fn exec_stmt(&mut self, stmt: &Stmt) -> Result<Flow, InterpError> {
        match stmt {
            Stmt::Let { name, init, .. } => {
                let v = self.eval(init)?;
                self.frames.last_mut().unwrap().vars.insert(name.clone(), v);
                Ok(Flow::Next)
            }
            Stmt::Assign { name, index, value, .. } => {
                if let Some(idx_expr) = index {
                    let idx = self.eval(idx_expr)?;
                    let v = self.eval(value)?;
                    let i = match idx {
                        Value::Int(i) => i,
                        other => {
                            return Err(self.err(
                                format!("array index must be `int`, got `{}`", other.type_name()),
                                idx_expr.span,
                            ))
                        }
                    };
                    let arr = match self.lookup(name, stmt_span(stmt))? {
                        Value::Array(items) => items,
                        other => {
                            return Err(self.err(
                                format!("cannot index `{}` (not an array)", other.type_name()),
                                stmt_span(stmt),
                            ))
                        }
                    };
                    if i < 0 || i as usize >= arr.len() {
                        return Err(self.err(
                            format!("index {i} out of bounds (length {})", arr.len()),
                            idx_expr.span,
                        ));
                    }
                    let mut items = arr.as_ref().clone();
                    items[i as usize] = v;
                    self.assign(name, Value::Array(Rc::new(items)), stmt_span(stmt))
                        .map(|_| Flow::Next)
                } else {
                    let v = self.eval(value)?;
                    self.assign(name, v, stmt_span(stmt)).map(|_| Flow::Next)
                }
            }
            Stmt::FieldAssign { name, field, value, .. } => {
                let v = self.eval(value)?;
                let cur = self.lookup(name, stmt_span(stmt))?;
                let sv = match cur {
                    Value::Struct(s) => s,
                    other => {
                        return Err(self.err(
                            format!("cannot assign field `{field}` on `{}` (not a struct)", other.type_name()),
                            stmt_span(stmt),
                        ))
                    }
                };
                if !sv.fields.contains_key(field) {
                    return Err(self.err(
                        format!("struct `{}` has no field `{field}`", sv.name),
                        stmt_span(stmt),
                    ));
                }
                let mut fields = sv.fields.clone();
                fields.insert(field.clone(), v);
                self.assign(
                    name,
                    Value::Struct(Rc::new(StructVal { name: sv.name.clone(), fields })),
                    stmt_span(stmt),
                )
                .map(|_| Flow::Next)
            }
            Stmt::Expr(e) => {
                self.eval(e)?;
                Ok(Flow::Next)
            }
            Stmt::Return(e) => Ok(Flow::Return(self.eval(e)?)),
            Stmt::While { cond, body } => {
                while matches!(self.eval(cond)?, Value::Bool(true)) {
                    match self.exec_block(body)? {
                        Flow::Next => {}
                        ret => return Ok(ret),
                    }
                }
                Ok(Flow::Next)
            }
            Stmt::If { cond, then_body, else_body, .. } => {
                if matches!(self.eval(cond)?, Value::Bool(true)) {
                    self.exec_block(then_body)
                } else if let Some(else_body) = else_body {
                    self.exec_block(else_body)
                } else {
                    Ok(Flow::Next)
                }
            }
            Stmt::For { var, start, end, body } => {
                let from = match self.eval(start)? {
                    Value::Int(i) => i,
                    other => {
                        return Err(self.err(
                            format!("range start must be `int`, got `{}`", other.type_name()),
                            start.span,
                        ))
                    }
                };
                let to = match self.eval(end)? {
                    Value::Int(i) => i,
                    other => {
                        return Err(self.err(
                            format!("range end must be `int`, got `{}`", other.type_name()),
                            end.span,
                        ))
                    }
                };
                for i in from..to {
                    self.frames.last_mut().unwrap().vars.insert(var.clone(), Value::Int(i));
                    match self.exec_block(body)? {
                        Flow::Next => {}
                        ret => return Ok(ret),
                    }
                }
                Ok(Flow::Next)
            }
        }
    }

    fn eval(&mut self, expr: &Expr) -> Result<Value, InterpError> {
        match &expr.kind {
            ExprKind::Int(v) => Ok(Value::Int(*v)),
            ExprKind::Float(v) => Ok(Value::Float(*v)),
            ExprKind::Bool(v) => Ok(Value::Bool(*v)),
            ExprKind::Str(s) => Ok(Value::Str(s.clone())),
            ExprKind::Ident(name) => self.lookup(name, expr.span),
            ExprKind::Binary { op, lhs, rhs } => self.eval_binary(*op, lhs, rhs),
            ExprKind::Unary { op, expr } => {
                let v = self.eval(expr)?;
                match (op, v) {
                    (hem_parser::UnOp::Neg, Value::Int(i)) => Ok(Value::Int(-i)),
                    (hem_parser::UnOp::Neg, Value::Float(f)) => Ok(Value::Float(-f)),
                    (hem_parser::UnOp::Not, Value::Bool(b)) => Ok(Value::Bool(!b)),
                    (op, v) => Err(self.err(
                        format!("cannot apply `{op:?}` to `{}`", v.type_name()),
                        expr.span,
                    )),
                }
            }
            ExprKind::Call { callee, args } => self.eval_call(callee, args),
            ExprKind::Array(items) => {
                let mut vals = Vec::with_capacity(items.len());
                for item in items {
                    vals.push(self.eval(item)?);
                }
                Ok(Value::Array(Rc::new(vals)))
            }
            ExprKind::Index { base, index } => {
                let b = self.eval(base)?;
                let idx = self.eval(index)?;
                let i = match idx {
                    Value::Int(i) => i,
                    other => {
                        return Err(self.err(
                            format!("array index must be `int`, got `{}`", other.type_name()),
                            index.span,
                        ))
                    }
                };
                match b {
                    Value::Array(items) => {
                        if i < 0 || i as usize >= items.len() {
                            Err(self.err(
                                format!("index {i} out of bounds (length {})", items.len()),
                                index.span,
                            ))
                        } else {
                            Ok(items[i as usize].clone())
                        }
                    }
                    Value::Str(s) => {
                        let chars: Vec<char> = s.chars().collect();
                        if i < 0 || i as usize >= chars.len() {
                            Err(self.err(
                                format!("index {i} out of bounds (length {})", chars.len()),
                                index.span,
                            ))
                        } else {
                            Ok(Value::Str(chars[i as usize].to_string()))
                        }
                    }
                    other => Err(self.err(
                        format!("cannot index `{}` (not an array)", other.type_name()),
                        base.span,
                    )),
                }
            }
            ExprKind::Field { base, field } => {
                let b = self.eval(base)?;
                match b {
                    Value::Struct(s) => s
                        .fields
                        .get(field)
                        .cloned()
                        .ok_or_else(|| self.err(format!("struct `{}` has no field `{field}`", s.name), expr.span)),
                    other => Err(self.err(
                        format!("cannot read field `{field}` on `{}` (not a struct)", other.type_name()),
                        base.span,
                    )),
                }
            }
            ExprKind::StructLit { name, fields } => {
                let mut map = HashMap::new();
                for (fname, fexpr) in fields {
                    map.insert(fname.clone(), self.eval(fexpr)?);
                }
                Ok(Value::Struct(Rc::new(StructVal { name: name.clone(), fields: map })))
            }
            ExprKind::VariantPath { enum_name, variant } => Ok(Value::Variant(Rc::new(VariantVal {
                enum_name: enum_name.clone(),
                variant: variant.clone(),
                payload: None,
            }))),
            ExprKind::VariantConstr { enum_name, variant, value } => {
                let v = self.eval(value)?;
                Ok(Value::Variant(Rc::new(VariantVal {
                    enum_name: enum_name.clone(),
                    variant: variant.clone(),
                    payload: Some(v),
                })))
            }
            ExprKind::Match { scrutinee, arms } => {
                let subject = self.eval(scrutinee)?;
                for arm in arms {
                    if let Some(bind) = self.matches(&arm.pattern, &subject) {
                        if let Some((name, val)) = bind {
                            self.frames.last_mut().unwrap().vars.insert(name, val);
                        }
                        return self.eval(&arm.body);
                    }
                }
                Err(self.err(
                    format!("no match arm matched `{}`", subject),
                    expr.span,
                ))
            }
        }
    }

    /// Returns `Some(Some((binding_name, payload)))`, `Some(None)` for a
    /// non-binding match, or `None` when the pattern does not match.
    fn matches(&self, pattern: &Pattern, value: &Value) -> Option<Option<(String, Value)>> {
        match pattern {
            Pattern::Wildcard => Some(None),
            Pattern::Variant { enum_name, variant, binding } => match value {
                Value::Variant(v) if &v.enum_name == enum_name && &v.variant == variant => {
                    match (&v.payload, binding) {
                        (Some(p), Some(b)) => Some(Some((b.clone(), p.clone()))),
                        (Some(_), None) | (None, Some(_)) => None,
                        (None, None) => Some(None),
                    }
                }
                _ => None,
            },
        }
    }

    fn eval_binary(&mut self, op: hem_parser::BinOp, lhs: &Expr, rhs: &Expr) -> Result<Value, InterpError> {
        use hem_parser::BinOp;
        // short-circuit: && and || must not evaluate the rhs eagerly
        match op {
            BinOp::And => {
                return match (self.eval(lhs)?, self.eval(rhs)?) {
                    (Value::Bool(a), Value::Bool(b)) => Ok(Value::Bool(a && b)),
                    (Value::Bool(_), other) => Err(self.err(
                        format!("`&&` needs `bool` on the right, got `{}`", other.type_name()),
                        rhs.span,
                    )),
                    (other, _) => Err(self.err(
                        format!("`&&` needs `bool` on the left, got `{}`", other.type_name()),
                        lhs.span,
                    )),
                }
            }
            BinOp::Or => {
                return match (self.eval(lhs)?, self.eval(rhs)?) {
                    (Value::Bool(a), Value::Bool(b)) => Ok(Value::Bool(a || b)),
                    (Value::Bool(_), other) => Err(self.err(
                        format!("`||` needs `bool` on the right, got `{}`", other.type_name()),
                        rhs.span,
                    )),
                    (other, _) => Err(self.err(
                        format!("`||` needs `bool` on the left, got `{}`", other.type_name()),
                        lhs.span,
                    )),
                }
            }
            _ => {}
        }
        let l = self.eval(lhs)?;
        let r = self.eval(rhs)?;
        match op {
            BinOp::Add => match (&l, &r) {
                (Value::Int(a), Value::Int(b)) => Ok(Value::Int(a + b)),
                (Value::Float(a), Value::Float(b)) => Ok(Value::Float(a + b)),
                (Value::Str(a), Value::Str(b)) => Ok(Value::Str(format!("{a}{b}"))),
                // One side is a string: the other coerces via display, matching
                // the transpiler's `format!` concat.
                (Value::Str(a), _) => Ok(Value::Str(format!("{a}{}", r))),
                (_, Value::Str(b)) => Ok(Value::Str(format!("{}{b}", l))),
                _ => Err(self.err(
                    format!("cannot apply `+` to `{}` and `{}`", l.type_name(), r.type_name()),
                    span_join(lhs, rhs),
                )),
            },
            BinOp::Sub => arith(l, r, |a, b| a - b, |a, b| a - b)
                .map_err(|e| self.err(e, span_join(lhs, rhs))),
            BinOp::Mul => arith(l, r, |a, b| a * b, |a, b| a * b)
                .map_err(|e| self.err(e, span_join(lhs, rhs))),
            BinOp::Div => match (&l, &r) {
                (Value::Int(_, ), Value::Int(0)) => {
                    Err(self.err("division by zero", span_join(lhs, rhs)))
                }
                (Value::Float(_), Value::Float(f)) if *f == 0.0 => {
                    Err(self.err("division by zero", span_join(lhs, rhs)))
                }
                _ => arith(l, r, |a, b| a / b, |a, b| a / b)
                    .map_err(|e| self.err(e, span_join(lhs, rhs))),
            },
            BinOp::Rem => match (&l, &r) {
                (Value::Int(_), Value::Int(0)) => {
                    Err(self.err("remainder by zero", span_join(lhs, rhs)))
                }
                _ => arith(l, r, |a, b| a % b, |a, b| a % b)
                    .map_err(|e| self.err(e, span_join(lhs, rhs))),
            },
            BinOp::Eq => Ok(Value::Bool(values_eq(&l, &r))),
            BinOp::Ne => Ok(Value::Bool(!values_eq(&l, &r))),
            BinOp::Lt => cmp(l, r, |ord| ord == std::cmp::Ordering::Less)
                .map_err(|e| self.err(e, span_join(lhs, rhs))),
            BinOp::Gt => cmp(l, r, |ord| ord == std::cmp::Ordering::Greater)
                .map_err(|e| self.err(e, span_join(lhs, rhs))),
            BinOp::Le => cmp(l, r, |ord| ord != std::cmp::Ordering::Greater)
                .map_err(|e| self.err(e, span_join(lhs, rhs))),
            BinOp::Ge => cmp(l, r, |ord| ord != std::cmp::Ordering::Less)
                .map_err(|e| self.err(e, span_join(lhs, rhs))),
            BinOp::And | BinOp::Or => unreachable!("handled above"),
        }
    }

    fn eval_call(&mut self, callee: &str, args: &[Expr]) -> Result<Value, InterpError> {
        let span = match args.first() {
            Some(a) => a.span,
            None => hem_lexer::Span::ZERO,
        };
        // builtins
        match callee {
            "print" | "print_str" if args.len() == 1 => {
                let v = self.eval(&args[0])?;
                let line = format!("{v}\n");
                self.out(&line);
                return Ok(Value::Unit);
            }
            "len" if args.len() == 1 => {
                let v = self.eval(&args[0])?;
                return match v {
                    Value::Array(items) => Ok(Value::Int(items.len() as i64)),
                    Value::Str(s) => Ok(Value::Int(s.chars().count() as i64)),
                    other => Err(self.err(
                        format!("`len()` expects an array or str, got `{}`", other.type_name()),
                        args[0].span,
                    )),
                };
            }
            "input" | "ꯍꯪꯕ" if args.len() == 1 => {
                let prompt = self.eval(&args[0])?;
                let prompt_str = match prompt {
                    Value::Str(s) => s,
                    other => {
                        return Err(self.err(
                            format!("`input()` expects a string prompt, got `{}`", other.type_name()),
                            args[0].span,
                        ));
                    }
                };
                print!("{prompt_str}");
                let stdin = io::stdin();
                let line = stdin.lock().lines().next().unwrap_or(Ok(String::new())).map_err(|e| {
                    self.err(format!("input error: {e}"), span)
                })?;
                return Ok(Value::Str(line));
            }
            "typeof" | "ꯃꯈꯜ" if args.len() == 1 => {
                let v = self.eval(&args[0])?;
                return Ok(Value::Str(v.type_name().to_string()));
            }
            _ => {}
        }
        let mut vals = Vec::with_capacity(args.len());
        for a in args {
            vals.push(self.eval(a)?);
        }
        match self.fns.get(callee) {
            Some(decl) => self.call(callee, &vals, decl, span),
            None => Err(self.err(format!("unknown function `{callee}`"), span)),
        }
    }
}

fn values_eq(l: &Value, r: &Value) -> bool {
    match (l, r) {
        (Value::Int(a), Value::Int(b)) => a == b,
        (Value::Float(a), Value::Float(b)) => a == b,
        (Value::Bool(a), Value::Bool(b)) => a == b,
        (Value::Str(a), Value::Str(b)) => a == b,
        (Value::Array(a), Value::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b.iter()).all(|(x, y)| values_eq(x, y))
        }
        (Value::Variant(a), Value::Variant(b)) => {
            a.enum_name == b.enum_name
                && a.variant == b.variant
                && match (&a.payload, &b.payload) {
                    (Some(x), Some(y)) => values_eq(x, y),
                    (None, None) => true,
                    _ => false,
                }
        }
        _ => false,
    }
}

fn arith(
    l: Value,
    r: Value,
    fi: fn(i64, i64) -> i64,
    ff: fn(f64, f64) -> f64,
) -> Result<Value, String> {
    match (l, r) {
        (Value::Int(a), Value::Int(b)) => Ok(Value::Int(fi(a, b))),
        (Value::Float(a), Value::Float(b)) => Ok(Value::Float(ff(a, b))),
        (l, r) => Err(format!(
            "cannot apply arithmetic to `{}` and `{}` — arithmetic needs `int` or `float`",
            l.type_name(),
            r.type_name()
        )),
    }
}

fn cmp(l: Value, r: Value, pred: fn(std::cmp::Ordering) -> bool) -> Result<Value, String> {
    let ord = match (l, r) {
        (Value::Int(a), Value::Int(b)) => a.cmp(&b),
        (Value::Float(a), Value::Float(b)) => {
            a.partial_cmp(&b).ok_or("cannot compare NaN")?
        }
        (Value::Str(a), Value::Str(b)) => a.cmp(&b),
        (l, r) => {
            return Err(format!(
                "cannot compare `{}` with `{}`",
                l.type_name(),
                r.type_name()
            ))
        }
    };
    Ok(Value::Bool(pred(ord)))
}

fn span_join(lhs: &Expr, rhs: &Expr) -> hem_lexer::Span {
    lhs.span.join(rhs.span)
}

fn stmt_span(stmt: &Stmt) -> hem_lexer::Span {
    match stmt {
        Stmt::Let { init, .. } => init.span,
        Stmt::Expr(e) => e.span,
        Stmt::Return(e) => e.span,
        Stmt::While { cond, .. } => cond.span,
        Stmt::If { cond, .. } => cond.span,
        Stmt::Assign { name, .. } | Stmt::FieldAssign { name, .. } => {
            hem_lexer::Span { start: name.len(), end: name.len() }
        }
        Stmt::For { start, .. } => start.span,
    }
}

enum Flow {
    Next,
    Return(Value),
}

#[cfg(test)]
mod tests {
    use super::*;
    use hem_check::check;
    use hem_parser::parse;

    fn run_src(src: &str) -> String {
        let program = parse(src).expect("parse failed");
        let errors = check(&program);
        assert!(errors.is_empty(), "check errors: {errors:?}");
        run(&program, src).expect("run failed")
    }

    #[test]
    fn hello_world() {
        let out = run_src(r#"fn main() { print("Hello, Hem!"); print(42); print(1.5); print(true); }"#);
        assert_eq!(out, "Hello, Hem!\n42\n1.5\ntrue\n");
    }

    #[test]
    fn string_concat() {
        let out = run_src(r#"fn main() { let name = "Hem"; print("hi, " + name + "!"); }"#);
        assert_eq!(out, "hi, Hem!\n");
    }

    #[test]
    fn while_and_if() {
        let out = run_src(
            r#"
            fn main() {
                let i = 0;
                while i < 5 {
                    if i % 2 == 0 {
                        print(i);
                    } else {
                        print_str("odd");
                    }
                    i = i + 1;
                }
            }
        "#,
        );
        assert_eq!(out, "0\nodd\n2\nodd\n4\n");
    }

    #[test]
    fn functions_and_recursion() {
        let out = run_src(
            r#"
            fn fib(n: int) -> int {
                if n < 2 { return n; }
                return fib(n - 1) + fib(n - 2);
            }
            fn main() {
                print(fib(10));
            }
        "#,
        );
        assert_eq!(out, "55\n");
    }

    #[test]
    fn arrays() {
        let out = run_src(
            r#"
            fn main() {
                let a = [1, 2, 3];
                a[1] = 20;
                print(a[1]);
                print(len(a));
            }
        "#,
        );
        assert_eq!(out, "20\n3\n");
    }

    #[test]
    fn structs() {
        let out = run_src(
            r#"
            struct Point { x: int, y: int }
            fn main() {
                let p = Point { x: 1, y: 2 };
                p.x = 10;
                print(p.x + p.y);
            }
        "#,
        );
        assert_eq!(out, "12\n");
    }

    #[test]
    fn enums_and_match() {
        let out = run_src(
            r#"
            enum Option { Some(int), None }
            fn main() {
                let o = Option::Some(21);
                let x = match o {
                    Option::Some(v) => v * 2,
                    Option::None => 0,
                };
                print(x);
            }
        "#,
        );
        assert_eq!(out, "42\n");
    }

    #[test]
    fn for_loop() {
        let out = run_src(
            r#"
            fn main() {
                for i in 0..3 {
                    print(i);
                }
            }
        "#,
        );
        assert_eq!(out, "0\n1\n2\n");
    }

    #[test]
    fn meitei_mayek_entry_point() {
        let out = run_src(
            r#"
            ꯐꯧ ꯆꯨꯡꯃꯥꯢ() {
                print("ꯍꯦꯝ");
            }
        "#,
        );
        assert_eq!(out, "ꯍꯦꯝ\n");
    }

    #[test]
    fn return_stops_function() {
        let out = run_src(
            r#"
            fn f(n: int) -> int {
                if n > 0 { return 1; }
                return 2;
            }
            fn main() {
                print(f(5));
            }
        "#,
        );
        assert_eq!(out, "1\n");
    }

    #[test]
    fn division_by_zero_is_runtime_error() {
        let program = parse("fn main() { let x = 1 / 0; }").expect("parse failed");
        assert!(check(&program).is_empty());
        let err = run(&program, "fn main() { let x = 1 / 0; }").unwrap_err();
        assert!(err.message.contains("division by zero"), "{err}");
    }

    #[test]
    fn index_out_of_bounds_is_runtime_error() {
        let src = "fn main() { let a = [1]; print(a[5]); }";
        let program = parse(src).expect("parse failed");
        assert!(check(&program).is_empty());
        let err = run(&program, src).unwrap_err();
        assert!(err.message.contains("out of bounds"), "{err}");
    }
}
