//! Hem playground — compiles the lexer/parser/checker/interpreter to WASM
//! so `hem run` works entirely in the browser.

use hem_parser::parse;
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
pub fn run_hem(src: &str) -> String {
    let program = match parse(src) {
        Ok(p) => p,
        Err(e) => return format_error("parse error", src, e.span.start, &e.message),
    };
    let errors = hem_check::check(&program);
    if let Some(e) = errors.first() {
        return format_error("type error", src, e.span.start, &e.message);
    }
    match hem_interp::run(&program, src) {
        Ok(out) => out,
        Err(e) => format_error("runtime error", src, offset_of(src, e.line, e.col), &e.message),
    }
}

fn offset_of(src: &str, line: usize, col: usize) -> usize {
    src.lines()
        .take(line.saturating_sub(1))
        .map(|l| l.len() + 1)
        .sum::<usize>()
        .saturating_add(col.saturating_sub(1))
        .min(src.len())
}

fn format_error(kind: &str, src: &str, offset: usize, message: &str) -> String {
    let (line_no, col_no, line_text) = locate(src, offset);
    let caret = format!("{}^", " ".repeat(col_no.saturating_sub(1)));
    format!(
        "{kind} at {line_no}:{col_no}\n{line_text}\n{caret}\n{message}\n"
    )
}

fn locate(src: &str, offset: usize) -> (usize, usize, String) {
    let mut line = 1usize;
    let mut line_start = 0usize;
    for (i, c) in src.char_indices() {
        if i >= offset {
            break;
        }
        if c == '\n' {
            line += 1;
            line_start = i + 1;
        }
    }
    let col = src[line_start..offset.min(src.len())].chars().count() + 1;
    let line_text = src[line_start..]
        .split('\n')
        .next()
        .unwrap_or("")
        .to_string();
    (line, col, line_text)
}
