# Hem lang

**Hem** is a small, readable programming language. It runs directly via a
built-in interpreter (`hem run` — no Rust toolchain needed) and can also
transpile to Rust (`hem build`). It supports two ways to write code:

- **English keywords** — `fn`, `let`, `if`, `else`, `while`, `for`, `in`,
  `return`, `struct`, `enum`, `match`, `true`, `false`
- **Meitei Mayek (Manipuri) keywords** — the same keywords in Manipuri script:
  `ꯐꯧ` (fn), `ꄥ` (let), `ꯑꯔꯥ` (if), `ꯑꯇꯣꯅꯥ` (else), `ꯂꯨꯞ` (while),
  `ꯀꯥ ꅪ ꅫ` (for … in), `ꯍꯜꯂꯨ` (return), `ꯀꯨꯝꯍꯧ` (struct),
  `ꯆꯩꯐꯥ` (enum), `ꯃꯆꯨꯡ` (match), `ꯃꯥꯟꯅ` (true), `ꯑꯆꯨꯕ` (false)

Identifiers can use Meitei Mayek letters too. The entry point is `main`
(English) or `ꯆꯨꯡꯃꯥꯢ` (Manipuri, *chumgay* — "inside the house").

## Quick start

Install Hem with one command (prebuilt binaries — **no Rust toolchain needed
to run Hem programs**):

**Windows (PowerShell):**

```powershell
irm https://raw.githubusercontent.com/Hemba-singh/hem-lang/main/install.ps1 | iex
```

**macOS / Linux:**

```sh
curl -fsSL https://raw.githubusercontent.com/Hemba-singh/hem-lang/main/install.sh | sh
```

Or grab a binary by hand from the
[releases page](https://github.com/Hemba-singh/hem-lang/releases) and put
`hemc` on your PATH.

**From source** (needs Rust ≥ 1.75):

```sh
git clone https://github.com/Hemba-singh/hem-lang.git
cd hem-lang
cargo build --release
# binary: target/release/hemc (or hemc.exe on Windows)
```

### Your first program

```sh
hemc new hello          # creates hello/src/main.hem
hemc run hello/src/main.hem
# Hello from Hem!
```

## Requirements

**None for running programs.** `hem run` executes Hem directly with a
built-in tree-walking interpreter — a single static binary, no Rust
toolchain, no external tools.

Optionally, `hem build` transpiles `.hem` files to Rust source
(`<file>.rs`). To compile that output into a native binary yourself, you
need a Rust toolchain (`rustc` ≥ 1.75) — install it from
[rustup.rs](https://rustup.rs).

```
hem-lang/
├── hem_lexer/    tokens (rustc_lexer-style cursor, spans)
├── hem_parser/   recursive-descent parser → AST
├── hem_check/    symbol table + type checker
├── hem_interp/   tree-walking interpreter (powers `hem run`)
├── hemc/         transpiler + driver (the `hemc` binary)
└── examples/     .hem sample programs
```

## Usage

```
hem 0.2.0 — the Hem compiler

Usage: hem <command> [<file.hem>]

Commands:
  run <file.hem>     run a Hem program directly (built-in interpreter)
  build <file.hem>   transpile to Rust source (writes <file>.rs next to <file>.hem)
  check <file.hem>   parse and type-check without running
  new <name>         create a new Hem project in <name>/ with a starter main.hem
```

Tips:
- `hemc hello.hem` is shorthand for `hemc run hello.hem`
- errors point at the exact spot: `file:line:col`, the source line, and a
  `^^^^` caret underneath — both for parse errors and type errors
- `hemc check` is handy in an editor/CI: it validates without running

Run an example from a checkout:

```powershell
cargo run -p hemc -- run examples\option.hem
```

## The language

- `let x = expr;` — variable (semicolons required after every statement;
  use `return expr;` to return, there is no bare trailing expression)
- `print(expr);` — output (any printable value)
- `if cond { ... } else { ... }`, `while cond { ... }`
- `for i in start..end { ... }` — half-open range
- Arrays with `.len()` and indexing `a[i]`
- Strings: `"…"`, `+` concatenation, comparison
- `struct` — named field records, construct with `Name { field: value, … }`,
  access with `.field`
- `enum` — variants may be fieldless (`None`) or carry data (`Some(int)`),
  constructed as `Name::Variant(value)` and matched with
  `match value { Name::Variant(b) => …, _ => … }`

Types: `int` (i64), `float` (f64), `bool`, `str` (String).

### Hello, world

```hem
fn main() {
    print("Hello from Hem!");
}
```

### Option-style enum with pattern matching

```hem
enum Option {
    Some(int),
    None,
}

fn double_if_present(v: Option) -> int {
    return match v {
        Option::Some(n) => n * 2,
        _ => 0,
    };
}

fn main() {
    print(double_if_present(Option::Some(5)));
    print(double_if_present(Option::None));
}
```

### Manipuri

```hem
fn ꯆꯨꯡꯃꯥꯢ() {
    ꄥ ꯆꯤꯇ꯭ꯔꯥ = 3;
    ꯐꯧ ꯆꯤꯇ꯭ꯔꯥ + ꯆꯤꯇ꯭ꯔꯥ;
}
```

## Examples

All runnable with `cargo run -p hemc -- run examples/<name>.hem`:

| example   | shows                                   |
|-----------|-----------------------------------------|
| `hello`   | basics, if/else, while                  |
| `manipuri`| the same in Meitei Mayek                |
| `strings` | string literals, concatenation          |
| `loops`   | while + for loops                       |
| `arrays`  | arrays, indexing, `.len()`              |
| `structs` | struct declarations and field access    |
| `enums`   | fieldless enums with match              |
| `option`  | data-carrying enums, binding patterns   |

## Tests

```powershell
cargo test --workspace
```

`hem_lexer` has 14 token tests, `hem_parser` has 24 AST tests (expressions,
control flow, functions, structs, enums, payload variants, binding patterns),
`hem_check` has 15 type-checker tests (name resolution, arity, type
mismatches, match arms, spans), and `hem_interp` has 12 interpreter tests
covering the full language, including runtime errors with `file:line:col`.

## Status / roadmap

Working today: lexer, parser, type checker with rustc-style spanned errors,
built-in interpreter (runs programs with zero external tools), transpiler,
CLI (`run`/`build`/`check`/`new`), release pipeline.
Natural next steps: `Option` prelude (no need to re-declare it), methods on
structs, slices/`Vec` growth, a REPL, and eventually self-hosting the
compiler in Hem.

## License

MIT OR Apache-2.0 (this workspace is self-contained; the surrounding rustc
checkout keeps its own licensing).
