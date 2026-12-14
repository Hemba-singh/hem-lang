use hem_parser::{parse, Expr, FnDecl, Program, Stmt};
use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    match args.first().map(|s| s.as_str()) {
        Some("build") => handle_build(args.get(1).map(|s| s.as_str())),
        Some("run") => handle_run(args.get(1).map(|s| s.as_str())),
        _ => print_usage(),
    }
}

fn print_usage() {
    eprintln!("usage: hemc build <file.hem> | hemc run <file.hem>");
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
    let program = parse(&src).map_err(|e| format!("{}: {} (near `{}`)", path, e.message, e.token_text))?;
    let rust_src = transpile(&program);

    let out = PathBuf::from(path).with_extension("rs");
    fs::write(&out, rust_src).map_err(|e| format!("cannot write {}: {e}", out.display()))?;
    Ok(out)
}

fn transpile(program: &Program) -> String {
    let mut out = String::new();
    out.push_str(
        "fn print<T: std::fmt::Display>(x: T) { println!(\"{}\", x); }\n\n\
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
    match e {
        Expr::Str(_) => true,
        // nested string concat like ("a" + x) + "b"
        Expr::Binary { op: hem_parser::BinOp::Add, lhs, rhs } => {
            is_stringy(lhs) || is_stringy(rhs)
        }
        _ => false,
    }
}

fn transpile_expr(out: &mut String, e: &Expr) {
    match e {
        Expr::Int(v) => out.push_str(&v.to_string()),
        Expr::Float(v) => out.push_str(&v.to_string()),
        Expr::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Expr::Str(s) => {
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
        Expr::Ident(name) => out.push_str(name),
        Expr::Field { base, field } => {
            out.push('(');
            transpile_expr(out, base);
            out.push_str(&format!(".{field})"));
        }
        Expr::StructLit { name, fields } => {
            out.push_str(name);
            out.push_str(" { ");
            for (i, (fname, value)) in fields.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                out.push_str(fname);
                out.push_str(": ");
                transpile_expr(out, value);
                if matches!(value, Expr::Str(_)) {
                    out.push_str(".to_string()");
                }
            }
            out.push_str(" }");
        }
        Expr::Binary { op, lhs, rhs } => {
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
        Expr::Unary { op, expr } => {
            let op_str = match op {
                hem_parser::UnOp::Neg => "-",
                hem_parser::UnOp::Not => "!",
            };
            out.push('(');
            out.push_str(op_str);
            transpile_expr(out, expr);
            out.push(')');
        }
        Expr::Array(items) => {
            out.push_str("vec![");
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                transpile_expr(out, item);
            }
            out.push(']');
        }
        Expr::Index { base, index } => {
            out.push('(');
            transpile_expr(out, base);
            out.push_str("[(");
            transpile_expr(out, index);
            out.push_str(") as usize])");
        }
        Expr::Call { callee, args } => {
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
                if matches!(a, Expr::Str(_)) {
                    out.push_str(".to_string()");
                }
            }
            out.push(')');
        }
        Expr::VariantPath { enum_name, variant } => {
            out.push_str(&format!("{enum_name}::{variant}"));
        }
        Expr::VariantConstr {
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
        Expr::Match { scrutinee, arms } => {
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
                if matches!(arm.body, Expr::Str(_)) {
                    out.push_str(".to_string()");
                }
                out.push_str(",\n");
            }
            indent(out, 1);
            out.push_str("} }");
        }
    }
}
