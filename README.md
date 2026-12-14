# Hem lang

**Hem** is a small, readable programming language that transpiles to Rust. It
supports two ways to write code:

- **English keywords** — `fn`, `let`, `if`, `else`, `while`, `for`, `in`,
  `return`, `struct`, `enum`, `match`, `true`, `false`
- **Meitei Mayek (Manipuri) keywords** — the same keywords in Manipuri script:
  `ꯐꯧ` (fn), `ꄥ` (let), `ꯑꯔꯥ` (if), `ꯑꯇꯣꯅꯥ` (else), `ꯂꯨꯞ` (while),
  `ꯀꯥ ꅪ ꅫ` (for … in), `ꯍꯜꯂꯨ` (return), `ꯀꯨꯝꯍꯧ` (struct),
  `ꯆꯩꯐꯥ` (enum), `ꯃꯆꯨꯡ` (match), `ꯃꯥꯟꯅ` (true), `ꯑꯆꯨꯕ` (false)

Identifiers can use Meitei Mayek letters too. The entry point is `main`
(English) or `ꯆꯨꯡꯃꯥꯢ` (Manipuri, *chumgay* — "inside the house").

## Toolchain

Hem is a self-contained Cargo workspace (nested inside a rustc checkout, but
it doesn't touch it — build it from `hem-lang/`):

```
hem-lang/
├── hem_lexer/    tokens (rustc_lexer-style cursor)
├── hem_parser/   recursive-descent parser → AST
├── hemc/         transpiler + driver
└── examples/     .hem sample programs
```

You need a working **Rust toolchain** (`rustc` + `cargo` ≥ 1.75) on your PATH:
Hem compiles its own crates with Cargo, then hands the generated `.rs` to
`rustc` directly.

## Install

```powershell
# from hem-lang/
cargo build --release
```

The binary lands at `target/release/hemc.exe`. Put it on your PATH, or call it
by full path / with `cargo run -p hemc --` from inside the workspace.

## Usage

```powershell
# compile a .hem file to Rust source (writes file.rs next to file.hem)
hemc build path\to\program.hem

# compile AND run it
hemc run path\to\program.hem
```

Run an example:

```powershell
cargo run -p hemc -- run examples\option.hem
```

## The language

- `let x = expr;` — variable (semicolons required after every statement;
  use `return expr;` to return, there is no bare trailing expression)
- `print(expr);` and `print_str(expr);` — output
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
    print_str("Hello from Hem!");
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

`hem_lexer` has 14 token tests and `hem_parser` has 24 AST tests (expressions,
control flow, functions, structs, enums, payload variants, binding patterns).

## Status / roadmap

Working today: lexer, parser, transpiler, regression suite.
Natural next steps: real type checking with good error messages, `Option`
prelude (no need to re-declare it), methods on structs, slices/`Vec` growth,
a REPL, and eventually self-hosting the compiler in Hem.

## License

MIT OR Apache-2.0 (this workspace is self-contained; the surrounding rustc
checkout keeps its own licensing).
