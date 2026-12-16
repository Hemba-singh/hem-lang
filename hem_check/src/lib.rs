//! Hem type checker — symbol table, name resolution, and type inference.
//!
//! Produces friendly diagnostics with byte-offset spans so callers can render
//! file:line:col errors with source excerpts.

use hem_lexer::Span;
use hem_parser::{BinOp, Expr, ExprKind, FnDecl, Pattern, Program, Stmt, UnOp};

/// The primitive Hem types. Struct and enum names are stringly-typed (`Named`).
#[derive(Debug, Clone, PartialEq)]
pub enum Ty {
    Int,
    Float,
    Bool,
    Str,
    Array(Box<Ty>),
    Named(String),
    Unit,
}

impl Ty {
    fn display(&self) -> String {
        match self {
            Ty::Int => "int".into(),
            Ty::Float => "float".into(),
            Ty::Bool => "bool".into(),
            Ty::Str => "str".into(),
            Ty::Array(t) => format!("{}[]", t.display()),
            Ty::Named(n) => n.clone(),
            Ty::Unit => "()".into(),
        }
    }
}

/// A type error with the source span where it occurred.
#[derive(Debug, Clone)]
pub struct CheckError {
    pub message: String,
    pub span: Span,
}

impl CheckError {
    fn new(message: impl Into<String>, span: Span) -> CheckError {
        CheckError { message: message.into(), span }
    }
}

#[derive(Clone)]
struct StructInfo {
    fields: Vec<(String, Ty)>,
}

#[derive(Clone)]
struct EnumInfo {
    /// variant name -> payload types (0 or 1 payloads in Hem today)
    variants: Vec<(String, Vec<Ty>)>,
}

#[derive(Clone)]
struct FnInfo {
    params: Vec<(String, Ty)>,
    ret: Ty,
}

/// Symbol table for one program: top-level declarations plus a scope stack
/// of locals rebuilt per function body.
#[derive(Default)]
struct SymTable {
    structs: Vec<(String, StructInfo)>,
    enums: Vec<(String, EnumInfo)>,
    fns: Vec<(String, FnInfo)>,
    scopes: Vec<Vec<(String, Ty)>>,
}

impl SymTable {
    fn declare(&mut self, name: &str, ty: Ty) {
        self.scopes.last_mut().unwrap().push((name.to_string(), ty));
    }

    fn lookup(&self, name: &str) -> Option<&Ty> {
        self.scopes.iter().rev().flatten().find(|(n, _)| n == name).map(|(_, t)| t)
    }

    fn find_struct(&self, name: &str) -> Option<&StructInfo> {
        self.structs.iter().find(|(n, _)| n == name).map(|(_, s)| s)
    }

    fn find_enum(&self, name: &str) -> Option<&EnumInfo> {
        self.enums.iter().find(|(n, _)| n == name).map(|(_, e)| e)
    }

    fn find_fn(&self, name: &str) -> Option<&FnInfo> {
        self.fns.iter().find(|(n, _)| n == name).map(|(_, f)| f)
    }
}

pub fn check(program: &Program) -> Vec<CheckError> {
    Checker::new(program).run()
}

struct Checker<'p> {
    program: &'p Program,
    table: SymTable,
    errors: Vec<CheckError>,
    /// declared return type of the function being checked, for `return`
    current_ret: Ty,
}

impl<'p> Checker<'p> {
    fn new(program: &'p Program) -> Checker<'p> {
        Checker {
            program,
            table: SymTable::default(),
            errors: Vec::new(),
            current_ret: Ty::Unit,
        }
    }

    fn run(mut self) -> Vec<CheckError> {
        // Pass 1: collect top-level declarations.
        for s in &self.program.structs {
            let fields = s
                .fields
                .iter()
                .map(|f| (f.name.clone(), map_ty(&f.ty)))
                .collect();
            self.table.structs.push((s.name.clone(), StructInfo { fields }));
        }
        for e in &self.program.enums {
            let variants = e
                .variants
                .iter()
                .map(|v| (v.name.clone(), v.payload_tys.iter().map(|t| map_ty(t)).collect()))
                .collect();
            self.table
                .enums
                .push((e.name.clone(), EnumInfo { variants }));
        }
        for f in &self.program.fns {
            let params = f.params.iter().map(|p| (p.name.clone(), map_ty(&p.ty))).collect();
            let ret = f.ret_ty.as_deref().map(map_ty).unwrap_or(Ty::Unit);
            self.table.fns.push((f.name.clone(), FnInfo { params, ret }));
        }

        // Pass 2: check each function body.
        for f in &self.program.fns {
            self.check_fn(f);
        }
        self.errors
    }

    fn check_fn(&mut self, f: &FnDecl) {
        self.table.scopes.push(Vec::new());
        for p in &f.params {
            self.table.declare(&p.name, map_ty(&p.ty));
        }
        self.current_ret = f.ret_ty.as_deref().map(map_ty).unwrap_or(Ty::Unit);
        for stmt in &f.body {
            self.check_stmt(stmt);
        }
        self.table.scopes.pop();
    }

    fn check_stmt(&mut self, stmt: &Stmt) {
        match stmt {
            Stmt::Let { name, ty, init } => {
                let init_ty = self.infer(init);
                if let Some(declared) = ty {
                    let want = map_ty(declared);
                    if let Some(got) = &init_ty {
                        if got != &want && got != &Ty::Unit {
                            self.errors.push(CheckError::new(
                                format!(
                                    "type mismatch: variable `{name}` is declared as `{}` but its initializer has type `{}`",
                                    want.display(),
                                    got.display()
                                ),
                                init.span,
                            ));
                        }
                    }
                }
                self.table.declare(
                    name,
                    ty.as_deref()
                        .map(map_ty)
                        .unwrap_or_else(|| init_ty.clone().unwrap_or(Ty::Unit)),
                );
            }
            Stmt::Expr(e) => {
                self.infer(e);
            }
            Stmt::Return(e) => {
                let got = self.infer(e).unwrap_or(Ty::Unit);
                if self.current_ret != Ty::Unit && got != self.current_ret {
                    self.errors.push(CheckError::new(
                        format!(
                            "type mismatch: `return` gives `{}` but the function returns `{}`",
                            got.display(),
                            self.current_ret.display()
                        ),
                        e.span,
                    ));
                }
            }
            Stmt::While { cond, body } => {
                self.require_bool(cond, "`while` condition");
                self.check_block(body);
            }
            Stmt::For { var, start, end, body } => {
                if let Some(t) = self.infer(start) {
                    if t != Ty::Int {
                        self.errors.push(CheckError::new(
                            format!("`for` range start must be `int`, got `{}`", t.display()),
                            start.span,
                        ));
                    }
                }
                if let Some(t) = self.infer(end) {
                    if t != Ty::Int {
                        self.errors.push(CheckError::new(
                            format!("`for` range end must be `int`, got `{}`", t.display()),
                            end.span,
                        ));
                    }
                }
                self.table.scopes.push(Vec::new());
                self.table.declare(var, Ty::Int);
                self.check_block(body);
                self.table.scopes.pop();
            }
            Stmt::If { cond, then_body, else_body } => {
                self.require_bool(cond, "`if` condition");
                self.check_block(then_body);
                if let Some(else_body) = else_body {
                    self.check_block(else_body);
                }
            }
            Stmt::Assign { name, index, value } => {
                let lhs_ty = match self.table.lookup(name) {
                    Some(t) => t.clone(),
                    None => {
                        self.errors.push(CheckError::new(
                            format!("cannot find variable `{name}`"),
                            // closest span we have for a bare-name assignment
                            value.span,
                        ));
                        Ty::Unit
                    }
                };
                if let Some(idx) = index {
                    if let Some(it) = self.infer(idx) {
                        if it != Ty::Int {
                            self.errors.push(CheckError::new(
                                format!("array index must be `int`, got `{}`", it.display()),
                                idx.span,
                            ));
                        }
                    }
                }
                if let Some(vt) = self.infer(value) {
                    let target = if index.is_some() {
                        match &lhs_ty {
                            Ty::Array(elem) => (**elem).clone(),
                            Ty::Unit => Ty::Unit,
                            other => {
                                self.errors.push(CheckError::new(
                                    format!(
                                        "cannot index into `{}` — only arrays can be indexed",
                                        other.display()
                                    ),
                                    value.span,
                                ));
                                Ty::Unit
                            }
                        }
                    } else {
                        lhs_ty.clone()
                    };
                    if target != Ty::Unit && vt != target {
                        self.errors.push(CheckError::new(
                            format!(
                                "type mismatch: cannot assign `{}` to `{}`",
                                vt.display(),
                                target.display()
                            ),
                            value.span,
                        ));
                    }
                }
            }
            Stmt::FieldAssign { name, field, value } => {
                let struct_ty = match self.table.lookup(name) {
                    Some(Ty::Named(n)) => n.clone(),
                    Some(other) => {
                        self.errors.push(CheckError::new(
                            format!(
                                "cannot set field `{field}` on `{}` — it is not a struct",
                                other.display()
                            ),
                            value.span,
                        ));
                        return;
                    }
                    None => {
                        self.errors.push(CheckError::new(
                            format!("cannot find variable `{name}`"),
                            value.span,
                        ));
                        return;
                    }
                };
                let field_ty = match self.table.find_struct(&struct_ty) {
                    Some(info) => info
                        .fields
                        .iter()
                        .find(|(fname, _)| fname == field)
                        .map(|(_, t)| t.clone()),
                    None => {
                        self.errors.push(CheckError::new(
                            format!("cannot find struct `{struct_ty}`"),
                            value.span,
                        ));
                        return;
                    }
                };
                match field_ty {
                    Some(ft) => {
                        if let Some(vt) = self.infer(value) {
                            if vt != ft {
                                self.errors.push(CheckError::new(
                                    format!(
                                        "type mismatch: field `{struct_ty}.{field}` is `{}` but you are assigning `{}`",
                                        ft.display(),
                                        vt.display()
                                    ),
                                    value.span,
                                ));
                            }
                        }
                    }
                    None => self.errors.push(CheckError::new(
                        format!("struct `{struct_ty}` has no field named `{field}`"),
                        value.span,
                    )),
                }
            }
        }
    }

    fn check_block(&mut self, body: &[Stmt]) {
        for stmt in body {
            self.check_stmt(stmt);
        }
    }

    fn require_bool(&mut self, cond: &Expr, what: &str) {
        if let Some(t) = self.infer(cond) {
            if t != Ty::Bool {
                self.errors.push(CheckError::new(
                    format!("{what} must be `bool`, got `{}`", t.display()),
                    cond.span,
                ));
            }
        }
    }

    fn infer(&mut self, e: &Expr) -> Option<Ty> {
        match &e.kind {
            ExprKind::Int(_) => Some(Ty::Int),
            ExprKind::Float(_) => Some(Ty::Float),
            ExprKind::Bool(_) => Some(Ty::Bool),
            ExprKind::Str(_) => Some(Ty::Str),
            ExprKind::Ident(name) => match self.table.lookup(name) {
                Some(t) => Some(t.clone()),
                None => {
                    self.errors.push(CheckError::new(
                        format!("cannot find variable `{name}`"),
                        e.span,
                    ));
                    None
                }
            },
            ExprKind::Array(items) => {
                let first = items.first().and_then(|i| self.infer(i));
                // all elements must agree with the first
                if let (Some(first_ty), Some((_, rest))) = (first.clone(), items.split_first()) {
                    for item in rest {
                        if let Some(t) = self.infer(item) {
                            if t != first_ty {
                                self.errors.push(CheckError::new(
                                    format!(
                                        "array elements must all have the same type: expected `{}`, found `{}`",
                                        first_ty.display(),
                                        t.display()
                                    ),
                                    item.span,
                                ));
                            }
                        }
                    }
                }
                first.map(|t| Ty::Array(Box::new(t)))
            }
            ExprKind::Binary { op, lhs, rhs } => self.infer_binary(e.span, *op, lhs, rhs),
            ExprKind::Unary { op, expr } => {
                let t = self.infer(expr)?;
                match op {
                    UnOp::Neg => match t {
                        Ty::Int | Ty::Float => Some(t),
                        other => {
                            self.errors.push(CheckError::new(
                                format!(
                                    "cannot negate `{}` — expected `int` or `float`",
                                    other.display()
                                ),
                                e.span,
                            ));
                            None
                        }
                    },
                    UnOp::Not => match t {
                        Ty::Bool => Some(Ty::Bool),
                        other => {
                            self.errors.push(CheckError::new(
                                format!(
                                    "cannot apply `!` to `{}` — expected `bool`",
                                    other.display()
                                ),
                                e.span,
                            ));
                            None
                        }
                    },
                }
            }
            ExprKind::Call { callee, args } => {
                let info = self.table.find_fn(callee).cloned();
                match info {
                    Some(info) => {
                        if args.len() != info.params.len() {
                            self.errors.push(CheckError::new(
                                format!(
                                    "function `{callee}` takes {} argument{}, but {} {} given",
                                    info.params.len(),
                                    if info.params.len() == 1 { "" } else { "s" },
                                    args.len(),
                                    if args.len() == 1 { "was" } else { "were" },
                                ),
                                e.span,
                            ));
                        }
                        for (arg, (pname, pty)) in args.iter().zip(info.params.iter()) {
                            if let Some(at) = self.infer(arg) {
                                if at != *pty {
                                    self.errors.push(CheckError::new(
                                        format!(
                                            "type mismatch: argument `{pname}` of `{callee}` is `{}`, but `{}` was given",
                                            pty.display(),
                                            at.display()
                                        ),
                                        arg.span,
                                    ));
                                }
                            }
                        }
                        Some(info.ret.clone())
                    }
                    None => {
                        // `print`, `print_str`, `len`, `input`, `typeof` are builtins
                        if callee == "print" || callee == "print_str" {
                            for a in args {
                                self.infer(a);
                            }
                            Some(Ty::Unit)
                        } else if callee == "len" {
                            if args.len() == 1 {
                                self.infer(&args[0]);
                                Some(Ty::Int)
                            } else {
                                self.errors.push(CheckError::new(
                                    format!("`len` takes exactly 1 argument, but {} were given", args.len()),
                                    e.span,
                                ));
                                None
                            }
                        } else if callee == "input" {
                            if args.len() == 0 {
                                self.errors.push(CheckError::new(
                                    "input expects a prompt string argument".to_string(),
                                    e.span,
                                ));
                                None
                            } else {
                                self.infer(&args[0]);
                                Some(Ty::Str)
                            }
                        } else if callee == "typeof" || callee == "ꯃꯈꯜ" {
                            if args.len() == 1 {
                                self.infer(&args[0]);
                                Some(Ty::Str)
                            } else {
                                self.errors.push(CheckError::new(
                                    format!("`typeof` takes exactly 1 argument, but {} were given", args.len()),
                                    e.span,
                                ));
                                None
                            }
                        } else {
                            self.errors.push(CheckError::new(
                                format!("cannot find function `{callee}`"),
                                e.span,
                            ));
                            for a in args {
                                self.infer(a);
                            }
                            None
                        }
                    }
                }
            }
            ExprKind::Index { base, index } => {
                let base_ty = self.infer(base);
                if let Some(it) = self.infer(index) {
                    if it != Ty::Int {
                        self.errors.push(CheckError::new(
                            format!("array index must be `int`, got `{}`", it.display()),
                            index.span,
                        ));
                    }
                }
                match base_ty {
                    Some(Ty::Array(elem)) => Some(*elem),
                    Some(other) => {
                        self.errors.push(CheckError::new(
                            format!(
                                "cannot index into `{}` — only arrays can be indexed",
                                other.display()
                            ),
                            e.span,
                        ));
                        None
                    }
                    None => None,
                }
            }
            ExprKind::Field { base, field } => {
                let base_ty = self.infer(base);
                match base_ty {
                    Some(Ty::Named(n)) => {
                        let info = self.table.find_struct(&n);
                        match info.and_then(|i| i.fields.iter().find(|(fname, _)| fname == field)) {
                            Some((_, t)) => Some(t.clone()),
                            None => {
                                self.errors.push(CheckError::new(
                                    format!("struct `{n}` has no field named `{field}`"),
                                    e.span,
                                ));
                                None
                            }
                        }
                    }
                    Some(other) => {
                        self.errors.push(CheckError::new(
                            format!(
                                "cannot read field `{field}` on `{}` — it is not a struct",
                                other.display()
                            ),
                            e.span,
                        ));
                        None
                    }
                    None => None,
                }
            }
            ExprKind::StructLit { name, fields } => {
                let declared = self.table.find_struct(name).cloned();
                match declared {
                    Some(info) => {
                        for (fname, value) in fields {
                            let want = info
                                .fields
                                .iter()
                                .find(|(dn, _)| dn == fname)
                                .map(|(_, t)| t.clone());
                            let got = self.infer(value);
                            match (want, got) {
                                (None, _) => self.errors.push(CheckError::new(
                                    format!("struct `{name}` has no field named `{fname}`"),
                                    value.span,
                                )),
                                (Some(wt), Some(gt)) if wt != gt => {
                                    self.errors.push(CheckError::new(
                                        format!(
                                            "type mismatch: field `{name}.{fname}` is `{}`, but `{}` was given",
                                            wt.display(),
                                            gt.display()
                                        ),
                                        value.span,
                                    ))
                                }
                                _ => {}
                            }
                        }
                        for (dname, _) in &info.fields {
                            if !fields.iter().any(|(fname, _)| fname == dname) {
                                self.errors.push(CheckError::new(
                                    format!("missing field `{dname}` in struct literal `{name}`"),
                                    e.span,
                                ));
                            }
                        }
                        Some(Ty::Named(name.clone()))
                    }
                    None => {
                        self.errors.push(CheckError::new(
                            format!("cannot find struct `{name}`"),
                            e.span,
                        ));
                        for (_, value) in fields {
                            self.infer(value);
                        }
                        None
                    }
                }
            }
            ExprKind::VariantPath { enum_name, variant } => {
                match self.table.find_enum(enum_name) {
                    Some(info) => {
                        let found = info
                            .variants
                            .iter()
                            .find(|(vname, _)| vname == variant);
                        match found {
                            Some((_, payload)) if payload.is_empty() => {
                                Some(Ty::Named(enum_name.clone()))
                            }
                            Some((vname, payload)) => {
                                self.errors.push(CheckError::new(
                                    format!(
                                        "variant `{enum_name}::{vname}` carries a value of type `{}` — write `{enum_name}::{vname}(...)`",
                                        payload[0].display()
                                    ),
                                    e.span,
                                ));
                                None
                            }
                            None => {
                                self.errors.push(CheckError::new(
                                    format!("enum `{enum_name}` has no variant named `{variant}`"),
                                    e.span,
                                ));
                                None
                            }
                        }
                    }
                    None => {
                        self.errors.push(CheckError::new(
                            format!("cannot find enum `{enum_name}`"),
                            e.span,
                        ));
                        None
                    }
                }
            }
            ExprKind::VariantConstr { enum_name, variant, value } => {
                match self.table.find_enum(enum_name) {
                    Some(info) => {
                        let found = info
                            .variants
                            .iter()
                            .find(|(vname, _)| vname == variant)
                            .cloned();
                        match found {
                            Some((vname, payload)) if !payload.is_empty() => {
                                if let Some(vt) = self.infer(value) {
                                    if vt != payload[0] {
                                        self.errors.push(CheckError::new(
                                            format!(
                                                "type mismatch: variant `{enum_name}::{vname}` carries `{}`, but `{}` was given",
                                                payload[0].display(),
                                                vt.display()
                                            ),
                                            value.span,
                                        ));
                                    }
                                }
                                Some(Ty::Named(enum_name.clone()))
                            }
                            Some((vname, _)) => {
                                self.errors.push(CheckError::new(
                                    format!(
                                        "variant `{enum_name}::{vname}` carries no value — write `{enum_name}::{vname}`"
                                    ),
                                    e.span,
                                ));
                                self.infer(value);
                                None
                            }
                            None => {
                                self.errors.push(CheckError::new(
                                    format!("enum `{enum_name}` has no variant named `{variant}`"),
                                    e.span,
                                ));
                                self.infer(value);
                                None
                            }
                        }
                    }
                    None => {
                        self.errors.push(CheckError::new(
                            format!("cannot find enum `{enum_name}`"),
                            e.span,
                        ));
                        self.infer(value);
                        None
                    }
                }
            }
            ExprKind::Match { scrutinee, arms } => {
                let scrut_ty = self.infer(scrutinee);
                let scrut_name = match &scrut_ty {
                    Some(Ty::Named(n)) => Some(n.clone()),
                    Some(other) => {
                        self.errors.push(CheckError::new(
                            format!(
                                "cannot `match` on `{}` — match works on enum values",
                                other.display()
                            ),
                            scrutinee.span,
                        ));
                        None
                    }
                    None => None,
                };
                let enum_info: Option<EnumInfo> =
                    scrut_name.as_deref().and_then(|n| self.table.find_enum(n)).cloned();
                let mut arm_tys: Vec<(Ty, Span)> = Vec::new();
                for arm in arms {
                    // binding (name, payload type) to declare around the body,
                    // plus whether the pattern itself checked out
                    let mut bind: Option<(String, Ty)> = None;
                    let mut pattern_ok = true;
                    match &arm.pattern {
                        Pattern::Variant { enum_name: penum, variant, binding } => {
                            if let Some(en) = &scrut_name {
                                if penum != en {
                                    self.errors.push(CheckError::new(
                                        format!(
                                            "pattern `{penum}::{variant}` does not match the matched value of type `{en}`"
                                        ),
                                        arm.span,
                                    ));
                                    pattern_ok = false;
                                }
                            }
                            if let Some(info) = &enum_info {
                                match info
                                    .variants
                                    .iter()
                                    .find(|(vname, _)| vname == variant)
                                    .cloned()
                                {
                                    Some((_, payload)) => match (binding, payload.first()) {
                                        (Some(b), Some(pt)) => bind = Some((b.clone(), pt.clone())),
                                        (Some(_), None) => {
                                            self.errors.push(CheckError::new(
                                                format!(
                                                    "variant `{penum}::{variant}` carries no value — remove the binding"
                                                ),
                                                arm.span,
                                            ));
                                        }
                                        (None, Some(pt)) => {
                                            self.errors.push(CheckError::new(
                                                format!(
                                                    "variant `{penum}::{variant}` carries a `{}` value — bind it: `{penum}::{variant}(v) =>`",
                                                    pt.display()
                                                ),
                                                arm.span,
                                            ));
                                        }
                                        (None, None) => {}
                                    },
                                    None => {
                                        self.errors.push(CheckError::new(
                                            format!("enum `{penum}` has no variant named `{variant}`"),
                                            arm.span,
                                        ));
                                        pattern_ok = false;
                                    }
                                }
                            } else {
                                pattern_ok = false;
                            }
                        }
                        Pattern::Wildcard => {}
                    }
                    let body_ty = match bind {
                        Some((b, bt)) => {
                            self.table.scopes.push(Vec::new());
                            self.table.declare(&b, bt);
                            let t = self.infer(&arm.body);
                            self.table.scopes.pop();
                            t
                        }
                        None => self.infer(&arm.body),
                    };
                    let _ = pattern_ok;
                    if let Some(bt) = body_ty {
                        arm_tys.push((bt, arm.body.span));
                    }
                }
                // all arm bodies must agree
                if let Some((first, _)) = arm_tys.first() {
                    for (t, sp) in &arm_tys[1..] {
                        if t != first {
                            self.errors.push(CheckError::new(
                                format!(
                                    "`match` arms have different types: first arm is `{}`, this arm is `{}`",
                                    first.display(),
                                    t.display()
                                ),
                                *sp,
                            ));
                        }
                    }
                }
                arm_tys.first().map(|(t, _)| t.clone())
            }
        }
    }

    fn infer_binary(&mut self, span: Span, op: BinOp, lhs: &Expr, rhs: &Expr) -> Option<Ty> {
        use BinOp::*;
        let lt = self.infer(lhs);
        let rt = self.infer(rhs);
        let (lt, rt) = (lt?, rt?);
        match op {
            // String concat: any side being `str` coerces the other via display
            // (the transpiler emits `format!`, the interpreter stringifies).
            Add if lt == Ty::Str || rt == Ty::Str => Some(Ty::Str),
            Add | Sub | Mul | Div | Rem => {
                let ok = |t: &Ty| matches!(t, Ty::Int | Ty::Float);
                if !ok(&lt) || !ok(&rt) {
                    self.errors.push(CheckError::new(
                        format!(
                            "cannot apply `{}` to `{}` and `{}` — arithmetic needs `int` or `float`",
                            binop_str(op),
                            lt.display(),
                            rt.display()
                        ),
                        span,
                    ));
                    return None;
                }
                if lt != rt {
                    self.errors.push(CheckError::new(
                        format!(
                            "type mismatch: cannot apply `{}` to `{}` and `{}`",
                            binop_str(op),
                            lt.display(),
                            rt.display()
                        ),
                        span,
                    ));
                    return None;
                }
                Some(lt)
            }
            Eq | Ne => {
                if lt != rt {
                    self.errors.push(CheckError::new(
                        format!(
                            "cannot compare `{}` with `{}`",
                            lt.display(),
                            rt.display()
                        ),
                        span,
                    ));
                    return None;
                }
                Some(Ty::Bool)
            }
            Lt | Gt | Le | Ge => {
                let ok = |t: &Ty| matches!(t, Ty::Int | Ty::Float | Ty::Str);
                if !ok(&lt) || !ok(&rt) {
                    self.errors.push(CheckError::new(
                        format!(
                            "cannot order `{}` and `{}` — comparison needs `int`, `float` or `str`",
                            lt.display(),
                            rt.display()
                        ),
                        span,
                    ));
                    return None;
                }
                if lt != rt {
                    self.errors.push(CheckError::new(
                        format!(
                            "type mismatch: cannot order `{}` and `{}`",
                            lt.display(),
                            rt.display()
                        ),
                        span,
                    ));
                    return None;
                }
                Some(Ty::Bool)
            }
            And | Or => {
                if lt != Ty::Bool || rt != Ty::Bool {
                    self.errors.push(CheckError::new(
                        format!(
                            "`{}` needs two `bool` values, got `{}` and `{}`",
                            binop_str(op),
                            lt.display(),
                            rt.display()
                        ),
                        span,
                    ));
                    return None;
                }
                Some(Ty::Bool)
            }
        }
    }
}

fn binop_str(op: BinOp) -> &'static str {
    use BinOp::*;
    match op {
        Add => "+",
        Sub => "-",
        Mul => "*",
        Div => "/",
        Rem => "%",
        Eq => "==",
        Ne => "!=",
        Lt => "<",
        Gt => ">",
        Le => "<=",
        Ge => ">=",
        And => "&&",
        Or => "||",
    }
}

fn map_ty(ty: &str) -> Ty {
    match ty {
        "int" => Ty::Int,
        "float" => Ty::Float,
        "bool" => Ty::Bool,
        "str" => Ty::Str,
        // Type aliases (Meitei Mayek & ASCII)
        "num" | "ꯃꯁꯤꯡ" => Ty::Float,          // num/mashing: number (flexible, defaults to float)
        "list" | "ꯄꯔꯤꯡ" => Ty::Array(Box::new(Ty::Named("T".into()))), // list/paring: generic array
        "map" | "ꯄꯨꯟꯁꯤꯟꯕ" => Ty::Named("T".into()), // map/punshinba: generic map
        other => Ty::Named(other.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hem_parser::parse;

    fn errors_of(src: &str) -> Vec<String> {
        let program = parse(src).expect("parse should succeed in checker tests");
        check(&program).into_iter().map(|e| e.message).collect()
    }

    #[test]
    fn clean_program_has_no_errors() {
        let src = r#"
            fn add(a: int, b: int) -> int {
                return a + b;
            }
            fn main() {
                let x: int = add(1, 2);
                print(x);
            }
        "#;
        assert!(errors_of(src).is_empty(), "{:?}", errors_of(src));
    }

    #[test]
    fn undefined_variable_is_reported() {
        let errs = errors_of("fn main() { print(x); }");
        assert!(errs.iter().any(|m| m.contains("cannot find variable `x`")), "{errs:?}");
    }

    #[test]
    fn type_mismatch_in_let_is_reported() {
        let errs = errors_of("fn main() { let x: int = \"hello\"; }");
        assert!(
            errs.iter().any(|m| m.contains("declared as `int`") && m.contains("`str`")),
            "{errs:?}"
        );
    }

    #[test]
    fn arity_mismatch_is_reported() {
        let errs = errors_of(
            "fn add(a: int, b: int) -> int { return a + b; } fn main() { add(1); }",
        );
        assert!(
            errs.iter().any(|m| m.contains("takes 2 arguments, but 1 was given")),
            "{errs:?}"
        );
    }

    #[test]
    fn call_argument_type_mismatch_is_reported() {
        let errs = errors_of(
            "fn add(a: int, b: int) -> int { return a + b; } fn main() { add(1, \"x\"); }",
        );
        assert!(
            errs.iter().any(|m| m.contains("argument `b` of `add` is `int`, but `str` was given")),
            "{errs:?}"
        );
    }

    #[test]
    fn if_condition_must_be_bool() {
        let errs = errors_of("fn main() { if 1 { print(2); } }");
        assert!(errs.iter().any(|m| m.contains("`if` condition must be `bool`")), "{errs:?}");
    }

    #[test]
    fn struct_literal_field_checks() {
        let src = r#"
            struct Point { x: int, y: int }
            fn main() {
                let p = Point { x: 1, z: 2 };
            }
        "#;
        let errs = errors_of(src);
        assert!(errs.iter().any(|m| m.contains("no field named `z`")), "{errs:?}");
        assert!(errs.iter().any(|m| m.contains("missing field `y`")), "{errs:?}");
    }

    #[test]
    fn field_access_on_struct_works_and_unknown_field_fails() {
        let ok = r#"
            struct Point { x: int, y: int }
            fn main() {
                let p = Point { x: 1, y: 2 };
                print(p.x + p.y);
            }
        "#;
        assert!(errors_of(ok).is_empty());
        let bad = r#"
            struct Point { x: int, y: int }
            fn main() {
                let p = Point { x: 1, y: 2 };
                print(p.w);
            }
        "#;
        let errs = errors_of(bad);
        assert!(errs.iter().any(|m| m.contains("no field named `w`")), "{errs:?}");
    }

    #[test]
    fn match_arms_and_bindings_are_checked() {
        let ok = r#"
            enum Color { Red, Green, Blue }
            fn main() {
                let c = Color::Red;
                let name = match c {
                    Color::Red => "r",
                    Color::Green => "g",
                    Color::Blue => "b",
                };
                print(name);
            }
        "#;
        assert!(errors_of(ok).is_empty());
    }

    #[test]
    fn match_arm_type_mismatch_is_reported() {
        let src = r#"
            enum Color { Red, Green }
            fn main() {
                let c = Color::Red;
                let name = match c {
                    Color::Red => "r",
                    Color::Green => 1,
                };
                print(name);
            }
        "#;
        let errs = errors_of(src);
        assert!(errs.iter().any(|m| m.contains("match` arms have different types")), "{errs:?}");
    }

    #[test]
    fn variant_payload_type_is_checked() {
        let src = r#"
            enum Shape { Circle(int), Dot }
            fn main() {
                let s = Shape::Circle("big");
                print(s);
            }
        "#;
        let errs = errors_of(src);
        assert!(
            errs.iter().any(|m| m.contains("carries `int`, but `str` was given")),
            "{errs:?}"
        );
    }

    #[test]
    fn undefined_function_is_reported() {
        let errs = errors_of("fn main() { frobnicate(1); }");
        assert!(errs.iter().any(|m| m.contains("cannot find function `frobnicate`")), "{errs:?}");
    }

    #[test]
    fn return_type_is_checked() {
        let errs = errors_of("fn f() -> int { return \"no\"; } fn main() { print(f()); }");
        assert!(
            errs.iter().any(|m| m.contains("`return` gives `str` but the function returns `int`")),
            "{errs:?}"
        );
    }

    #[test]
    fn array_mixed_element_types_are_reported() {
        let errs = errors_of("fn main() { let a = [1, 2, \"three\"]; print(a); }");
        assert!(
            errs.iter().any(|m| m.contains("array elements must all have the same type")),
            "{errs:?}"
        );
    }

    #[test]
    fn error_spans_point_at_source() {
        let src = "fn main() { let x: int = true; }";
        let program = parse(src).unwrap();
        let errs = check(&program);
        assert_eq!(errs.len(), 1, "{errs:?}");
        assert_eq!(&src[errs[0].span.start..errs[0].span.end], "true");
    }
}
