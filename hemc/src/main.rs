use hem_parser::{parse, Expr, ExprKind, FnDecl, Program, Stmt};
use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::Command;

const VERSION: &str = env!("CARGO_PKG_VERSION");

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    match args.first().map(|s| s.as_str()) {
        Some("build") => handle_build(args.get(1).map(|s| s.as_str())),
        Some("run") => handle_run(args.get(1).map(|s| s.as_str())),
        Some("check") => handle_check(args.get(1).map(|s| s.as_str())),
        Some("new") => handle_new(args.get(1).map(|s| s.as_str())),
        Some("--version") | Some("-V") => println!("hemc {VERSION}"),
        Some("--help") | Some("-h") | Some("help") | None => print_usage(),
        Some(other) => {
            // `hemc foo.hem` is shorthand for `hemc run foo.hem`
            if other.ends_with(".hem") {
                handle_run(args.first().map(|s| s.as_str()));
            } else {
                eprintln!("error: unknown command `{other}`\n");
                print_usage();
                std::process::exit(1);
            }
        }
    }
}

fn print_usage() {
    println!(
        "hem {VERSION} — the Hem compiler

Usage: hem <command> [<file.hem>]

Commands:
  run <file.hem>     compile and run a Hem program
  build <file.hem>   compile to Rust source (writes <file>.rs next to <file>.hem)
  check <file.hem>   parse and type-check without compiling
  new <name>         create a new Hem project in <name>/ with a starter main.hem

Options:
  -h, --help         show this help
  -V, --version      show version

Tip: `hem hello.hem` is shorthand for `hem run hello.hem`.

Hem needs a Rust toolchain (rustc) on your PATH to compile programs.
Install it from https://rustup.rs if you don't have one."
    );
}

fn handle_check(path: Option<&str>) {
    let Some(path) = path else {
        print_usage();
        std::process::exit(1);
    };
    let src = match fs::read_to_string(path) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("error: cannot read {path}: {e}");
            std::process::exit(1);
        }
    };
    let program = match parse(&src) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("{}", render_parse_error(path, &src, &e));
            std::process::exit(1);
        }
    };
    let errors = hem_check::check(&program);
    if errors.is_empty() {
        println!("{path}: no errors found");
    } else {
        for e in &errors {
            eprintln!("{}", render_check_error(path, &src, e));
        }
        eprintln!("error: could not check `{path}` due to {} previous error{}", errors.len(), if errors.len() == 1 { "" } else { "s" });
        std::process::exit(1);
    }
}

fn handle_new(path: Option<&str>) {
    let Some(name) = path else {
        print_usage();
        std::process::exit(1);
    };
    if name.is_empty() || name.contains(['/', '\\', ':']) || name == ".." || name.starts_with('.') {
        eprintln!("error: invalid project name `{name}`");
        std::process::exit(1);
    }
    let dir = PathBuf::from(name);
    if dir.exists() {
        eprintln!("error: `{name}` already exists");
        std::process::exit(1);
    }
    let src_dir = dir.join("src");
    if let Err(e) = fs::create_dir_all(&src_dir) {
        eprintln!("error: cannot create {name}/: {e}");
        std::process::exit(1);
    }
    let main_hem = "fn main() {\n    print_str(\"Hello from Hem!\");\n}\n";
    if let Err(e) = fs::write(src_dir.join("main.hem"), main_hem) {
        eprintln!("error: cannot write {name}/src/main.hem: {e}");
        std::process::exit(1);
    }
    println!("created new Hem project in {name}/");
    println!();
    println!("run it with:");
    println!("  hem run {name}/src/main.hem");
}

fn handle_build(path: Option<&str>) {
    let Some(path) = path else {
        print_usage();
        std::process::exit(1);
    };
    match build(path) {
        Ok(out) => println!("wrote {}", out.display()),
        Err(e) => {
            eprintln!("error: {e}");
            std::process::exit(1);
        }
    }
}

fn handle_run(path: Option<&str>) {
    let Some(path) = path else {
        print_usage();
        std::process::exit(1);
    };
    let out = match build(path) {
        Ok(out) => out,
        Err(e) => {
            eprintln!("error: {e}");
            std::process::exit(1);
        }
    };
    let out = fs::canonicalize(&out).map_err(|e| format!("cannot resolve {}: {e}", out.display())).unwrap();
    let exe = out.with_extension("exe");
    let status = Command::new("rustc")
        .arg("-A")
        .arg("warnings")
        .arg(&out)
        .arg("-o")
        .arg(&exe)
        .status()
        .and_then(|s| {
            if s.success() {
                Command::new(&exe).status()
            } else {
                std::process::exit(1);
            }
        });
    if let Err(e) = status {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}

fn build(path: &str) -> Result<PathBuf, String> {
    let src = fs::read_to_string(path).map_err(|e| format!("cannot read {path}: {e}"))?;
    let program = parse(&src).map_err(|e| render_parse_error(path, &src, &e))?;
    let errors = hem_check::check(&program);
    if !errors.is_empty() {
        for e in &errors {
            eprintln!("{}", render_check_error(path, &src, e));
        }
        eprintln!("error: could not compile `{path}` due to {} previous error{}", errors.len(), if errors.len() == 1 { "" } else { "s" });
        std::process::exit(1);
    }
    let rust_src = transpile(&program);

    let out = PathBuf::from(path).with_extension("rs");
    fs::write(&out, rust_src).map_err(|e| format!("cannot write {}: {e}", out.display()))?;
    Ok(out)
}

/// Render a check error as rustc-style `file:line:col` output with a source excerpt.
fn render_check_error(path: &str, src: &str, e: &hem_check::CheckError) -> String {
    render_spanned_error(path, src, e.span, &e.message)
}

/// Render a parse error with its offending token highlighted.
fn render_parse_error(path: &str, src: &str, e: &hem_parser::ParseError) -> String {
    render_spanned_error(
        path,
        src,
        e.span,
        &format!("error: {} (near `{}`)", e.message, e.token_text),
    )
}

fn render_spanned_error(path: &str, src: &str, span: hem_lexer::Span, message: &str) -> String {
    let (line, col, line_start) = line_col(src, span.start);
    let line_text = src[line_start..]
        .split('\n')
        .next()
        .unwrap_or("")
        .trim_end_matches('\r');
    // caret underline under the span, clamped to the current line
    let col_end = {
        let span_end_in_line = (span.end.min(src.len()) - line_start).max(col.saturating_sub(1));
        span_end_in_line.max(col)
    };
    let width = (col_end - col.saturating_sub(1)).max(1);
    let caret = format!("{}{}", " ".repeat(col.saturating_sub(1)), "^".repeat(width));
    format!("{path}:{line}:{col}\n    {line_text}\n    {caret}\n    {message}")
}

/// byte offset -> 1-based (line, col, line_start_offset). Columns are chars, not bytes.
fn line_col(src: &str, offset: usize) -> (usize, usize, usize) {
    let clamped = offset.min(src.len());
    let before = &src[..clamped];
    let line = before.matches('\n').count() + 1;
    let line_start = before.rfind('\n').map(|i| i + 1).unwrap_or(0);
    let col = src[line_start..clamped].chars().count() + 1;
    (line, col, line_start)
}

fn transpile(program: &Program) -> String {
    let mut out = String::new();
    out.push_str(
        "fn print<T: std::fmt::Display>(x: T) { println!(\"{}\", x); }\n\n\
         fn print_str(x: String) { println!(\"{}\", x); }\n\n\
         fn len<T>(v: &Vec<T>) -> i64 { v.len() as i64 }\n\n",
    );
    for s in &program.structs {
        let fields = s
            .fields
            .iter()
            .map(|f| format!("    {}: {},", f.name, ty_map(&f.ty)))
            .collect::<Vec<_>>()
            .join("\n");
        out.push_str(&format!(
            "#[derive(Debug, Clone)]\nstruct {} {{\n{fields}\n}}\n\n",
            s.name
        ));
    }
    for e in &program.enums {
        let variants = e
            .variants
            .iter()
            .map(|v| {
                if v.payload_tys.is_empty() {
                    format!("    {},", v.name)
                } else {
                    let tys = v
                        .payload_tys
                        .iter()
                        .map(|t| ty_map(t))
                        .collect::<Vec<_>>()
                        .join(", ");
                    format!("    {}({}),", v.name, tys)
                }
            })
            .collect::<Vec<_>>()
            .join("\n");
        // payload variants are not Copy (String payloads), so derive per enum
        let copy = if e.variants.iter().all(|v| v.payload_tys.is_empty()) {
            ", Copy"
        } else {
            ""
        };
        out.push_str(&format!(
            "#[derive(Debug, Clone{copy}, PartialEq)]\nenum {} {{\n{variants}\n}}\n\n",
            e.name
        ));
    }
    for f in &program.fns {
        transpile_fn(&mut out, f);
        out.push('\n');
    }
    out
}

fn ty_map(ty: &str) -> &str {
    match ty {
        "int" => "i64",
        "float" => "f64",
        "bool" => "bool",
        "str" => "String",
        other => other,
    }
}

fn fn_name(name: &str) -> &str {
    match name {
        // Manipuri entry point: ꯆꯨꯡꯃꯥꯢ (chumgay) → Rust main
        "ꯆꯨꯡꯃꯥꯢ" => "main",
        other => other,
    }
}

fn transpile_fn(out: &mut String, f: &FnDecl) {
    let ret = match &f.ret_ty {
        Some(t) => format!(" -> {}", ty_map(t)),
        None => String::new(),
    };
    let params = f
        .params
        .iter()
        .map(|p| format!("{}: {}", p.name, ty_map(&p.ty)))
        .collect::<Vec<_>>()
        .join(", ");
    out.push_str(&format!("fn {}({params}){ret} {{\n", fn_name(&f.name)));
    for stmt in &f.body {
        transpile_stmt(out, stmt, 1);
    }
    out.push_str("}\n");
}

fn indent(out: &mut String, level: usize) {
    for _ in 0..level {
        out.push_str("    ");
    }
}

fn transpile_stmt(out: &mut String, stmt: &Stmt, level: usize) {
    match stmt {
        Stmt::Let { name, ty, init } => {
            indent(out, level);
            match ty {
                Some(t) => out.push_str(&format!("let mut {name}: {} = ", ty_map(t))),
                None => out.push_str(&format!("let mut {name} = ")),
            }
            transpile_expr(out, init);
            out.push_str(";\n");
        }
        Stmt::Assign { name, index, value } => {
            indent(out, level);
            out.push_str(name);
            if let Some(idx) = index {
                out.push('[');
                transpile_expr(out, idx);
                out.push(']');
            }
            out.push_str(" = ");
            transpile_expr(out, value);
            out.push_str(";\n");
        }
        Stmt::FieldAssign { name, field, value } => {
            indent(out, level);
            out.push_str(&format!("{name}.{field} = "));
            transpile_expr(out, value);
            out.push_str(";\n");
        }
        Stmt::Expr(e) => {
            indent(out, level);
            transpile_expr(out, e);
            out.push_str(";\n");
        }
        Stmt::Return(e) => {
            indent(out, level);
            out.push_str("return ");
            transpile_expr(out, e);
            out.push_str(";\n");
        }
        Stmt::While { cond, body } => {
            indent(out, level);
            out.push_str("while ");
            transpile_expr(out, cond);
            out.push_str(" {\n");
            for s in body {
                transpile_stmt(out, s, level + 1);
            }
            indent(out, level);
            out.push_str("}\n");
        }
        Stmt::For { var, start, end, body } => {
            indent(out, level);
            out.push_str(&format!("for {var} in "));
            transpile_expr(out, start);
            out.push_str("..");
            transpile_expr(out, end);
            out.push_str(" {\n");
            for s in body {
                transpile_stmt(out, s, level + 1);
            }
            indent(out, level);
            out.push_str("}\n");
        }
        Stmt::If { cond, then_body, else_body } => {
            indent(out, level);
            out.push_str("if ");
            transpile_expr(out, cond);
            out.push_str(" {\n");
            for s in then_body {
                transpile_stmt(out, s, level + 1);
            }
            indent(out, level);
            out.push_str("}\n");
            if let Some(else_body) = else_body {
                indent(out, level);
                out.push_str("else {\n");
                for s in else_body {
                    transpile_stmt(out, s, level + 1);
                }
                indent(out, level);
                out.push_str("}\n");
            }
        }
    }
}

fn is_stringy(e: &Expr) -> bool {
    match &e.kind {
        ExprKind::Str(_) => true,
        // nested string concat like ("a" + x) + "b"
        ExprKind::Binary { op: hem_parser::BinOp::Add, lhs, rhs } => {
            is_stringy(lhs) || is_stringy(rhs)
        }
        _ => false,
    }
}

fn transpile_expr(out: &mut String, e: &Expr) {
    match &e.kind {
        ExprKind::Int(v) => out.push_str(&v.to_string()),
        ExprKind::Float(v) => out.push_str(&v.to_string()),
        ExprKind::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        ExprKind::Str(s) => {
            out.push('"');
            for c in s.chars() {
                match c {
                    '"' => out.push_str("\\\""),
                    '\\' => out.push_str("\\\\"),
                    '\n' => out.push_str("\\n"),
                    '\t' => out.push_str("\\t"),
                    other => out.push(other),
                }
            }
            out.push('"');
        }
        ExprKind::Ident(name) => out.push_str(name),
        ExprKind::Field { base, field } => {
            out.push('(');
            transpile_expr(out, base);
            out.push_str(&format!(".{field})"));
        }
        ExprKind::StructLit { name, fields } => {
            out.push_str(name);
            out.push_str(" { ");
            for (i, (fname, value)) in fields.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                out.push_str(fname);
                out.push_str(": ");
                transpile_expr(out, value);
                if matches!(&value.kind, ExprKind::Str(_)) {
                    out.push_str(".to_string()");
                }
            }
            out.push_str(" }");
        }
        ExprKind::Binary { op, lhs, rhs } => {
            let op_str = match op {
                hem_parser::BinOp::Add => "+",
                hem_parser::BinOp::Sub => "-",
                hem_parser::BinOp::Mul => "*",
                hem_parser::BinOp::Div => "/",
                hem_parser::BinOp::Rem => "%",
                hem_parser::BinOp::Eq => "==",
                hem_parser::BinOp::Ne => "!=",
                hem_parser::BinOp::Lt => "<",
                hem_parser::BinOp::Gt => ">",
                hem_parser::BinOp::Le => "<=",
                hem_parser::BinOp::Ge => ">=",
                hem_parser::BinOp::And => "&&",
                hem_parser::BinOp::Or => "||",
            };
            out.push('(');
            if *op == hem_parser::BinOp::Add && (is_stringy(lhs) || is_stringy(rhs)) {
                out.push_str("format!(\"{}{}\", ");
                transpile_expr(out, lhs);
                out.push_str(", ");
                transpile_expr(out, rhs);
                out.push(')');
            } else {
                transpile_expr(out, lhs);
                out.push(' ');
                out.push_str(op_str);
                out.push(' ');
                transpile_expr(out, rhs);
            }
            out.push(')');
        }
        ExprKind::Unary { op, expr } => {
            let op_str = match op {
                hem_parser::UnOp::Neg => "-",
                hem_parser::UnOp::Not => "!",
            };
            out.push('(');
            out.push_str(op_str);
            transpile_expr(out, expr);
            out.push(')');
        }
        ExprKind::Array(items) => {
            out.push_str("vec![");
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                transpile_expr(out, item);
            }
            out.push(']');
        }
        ExprKind::Index { base, index } => {
            out.push('(');
            transpile_expr(out, base);
            out.push_str("[(");
            transpile_expr(out, index);
            out.push_str(") as usize])");
        }
        ExprKind::Call { callee, args } => {
            // len() takes the array by reference
            if callee == "len" && args.len() == 1 {
                out.push_str("len(&(");
                transpile_expr(out, &args[0]);
                out.push_str("))");
                return;
            }
            out.push_str(callee);
            out.push('(');
            for (i, a) in args.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                transpile_expr(out, a);
                // Hem str is Rust String, so bare literals passed as
                // arguments need to be owned
                if matches!(&a.kind, ExprKind::Str(_)) {
                    out.push_str(".to_string()");
                }
            }
            out.push(')');
        }
        ExprKind::VariantPath { enum_name, variant } => {
            out.push_str(&format!("{enum_name}::{variant}"));
        }
        ExprKind::VariantConstr {
            enum_name,
            variant,
            value,
        } => {
            out.push_str(&format!("{enum_name}::{variant}("));
            if is_stringy(value) {
                out.push_str("String::from(");
                transpile_expr(out, value);
                out.push(')');
            } else {
                transpile_expr(out, value);
            }
            out.push(')');
        }
        ExprKind::Match { scrutinee, arms } => {
            // clone the scrutinee so payload bindings are owned values
            out.push_str("{ match ");
            transpile_expr(out, scrutinee);
            out.push_str(".clone() {\n");
            for arm in arms {
                indent(out, 2);
                match &arm.pattern {
                    hem_parser::Pattern::Variant {
                        enum_name,
                        variant,
                        binding,
                    } => match binding {
                        Some(b) => out.push_str(&format!("{enum_name}::{variant}({b})")),
                        None => out.push_str(&format!("{enum_name}::{variant}")),
                    },
                    hem_parser::Pattern::Wildcard => out.push('_'),
                }
                out.push_str(" => ");
                transpile_expr(out, &arm.body);
                // Hem str is Rust String, so bare literal arm bodies need ownership
                if matches!(&arm.body.kind, ExprKind::Str(_)) {
                    out.push_str(".to_string()");
                }
                out.push_str(",\n");
            }
            indent(out, 1);
            out.push_str("} }");
        }
    }
}
