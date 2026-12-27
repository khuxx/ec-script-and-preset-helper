//! JSXBIN (ExtendScript's compiled scripts, 1.0 / 2.0) back to readable JSX.
//!
//! Format handling ported from jsxbin-to-jsx-converter, MIT, see ATTRIBUTION.md
//! (<https://github.com/codecopy/jsxbin-to-jsx-converter>). The printer (operator precedence, declarations, layout) is new.
//! Behaves as the Python version it was first written in, so some comments name Python.
//!
//! Decode a purchased script only with its author's written permission.

use std::collections::{HashMap, HashSet};

type R<T> = Result<T, String>;
type Opt = Option<Box<Node>>;

const UPPER: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdef";
const LOWER: &str = "ghijklmn";
const IND: &str = "    ";
/// Node nesting the reader takes; Python's recursion limit stops the original before this.
const MAX_DEPTH: usize = 500;
/// Lone UTF-16 surrogates (a Python str holds them) are kept as these private-use chars.
// shortcut: real chars U+10F800..U+10FFFF in a script are refused; map differently if one shows up.
const SURROGATE: u32 = 0x10_F800;
const RESERVED: &[&str] = &[
    "break",
    "case",
    "catch",
    "continue",
    "default",
    "delete",
    "do",
    "else",
    "finally",
    "for",
    "function",
    "if",
    "in",
    "instanceof",
    "new",
    "return",
    "switch",
    "this",
    "throw",
    "try",
    "typeof",
    "var",
    "void",
    "while",
    "with",
    "class",
    "const",
    "enum",
    "export",
    "extends",
    "import",
    "super",
    "true",
    "false",
    "null",
    "abstract",
    "boolean",
    "byte",
    "char",
    "double",
    "final",
    "float",
    "goto",
    "implements",
    "int",
    "interface",
    "long",
    "native",
    "package",
    "private",
    "protected",
    "public",
    "short",
    "static",
    "synchronized",
    "throws",
    "transient",
    "volatile",
    "debugger",
];

/// JSXBIN text (`@JSXBIN@ES@…`, or `eval("@JSXBIN@…")`) -> JSX source.
pub fn decode(text: &str) -> R<String> {
    no_surrogates(decode_raw(text)?)
}

/// `src` with every `eval("@JSXBIN@…")` replaced by its decoded code, to any depth. A blob that
/// does not decode is left as it is.
pub fn unwrap(src: &str) -> R<String> {
    let mut text = src.to_string();
    loop {
        let (new, n) = sub_blobs(&text);
        if n == 0 || new == text {
            return no_surrogates(new);
        }
        text = new;
    }
}

/// Python only fails when it writes a lone surrogate out (a name printed as it is).
fn no_surrogates(s: String) -> R<String> {
    match s.chars().any(|c| c as u32 >= SURROGATE) {
        true => Err("a name holds a lone UTF-16 surrogate".into()),
        false => Ok(s),
    }
}

/// Python's `str.isspace`.
fn py_space(c: char) -> bool {
    c.is_whitespace() || ('\x1c'..='\x1f').contains(&c)
}

fn decode_raw(text: &str) -> R<String> {
    // Deep scripts recurse deeply: a big stack, not the caller's.
    std::thread::scope(|s| {
        std::thread::Builder::new()
            .stack_size(64 << 20)
            .spawn_scoped(s, || decode_here(text))
            .map_err(|e| e.to_string())?
            .join()
            .map_err(|_| "the decoder stopped".to_string())?
    })
}

fn decode_here(text: &str) -> R<String> {
    let mut r = Reader::new(text)?;
    let root = r.node()?;
    if r.i != r.s.len() {
        return Err(format!("{} characters left after the script", r.s.len() - r.i));
    }
    let root = root.filter(|n| n.t == 'M').ok_or("JSXBIN does not start with a script node")?;
    let fun = Printer::default().function(&root, false)?;
    Ok(match (root.kind == 1, root.name.is_empty()) {
        // `#script "name"` is a file-level line for a whole script only.
        (true, false) => format!("#script \"{}\"\n{fun}\n", root.name),
        (true, true) => format!("{fun}\n"),
        (false, true) => format!("({})\n", fun.trim_end_matches(py_space)),
        (false, false) => format!("{fun}\n"),
    })
}

/// `text` with one pass of `eval\s*\(\s*"(@JSXBIN@ES@[^@]+@[A-Za-z0-9]+)"\s*\)` replaced, and the match count.
fn sub_blobs(text: &str) -> (String, usize) {
    let (mut out, mut n, mut rest) = (String::new(), 0, text);
    while let Some(at) = rest.find("eval") {
        let (before, tail) = rest.split_at(at);
        out.push_str(before);
        match eval_blob(tail) {
            Some((len, blob)) => {
                n += 1;
                let whole = tail.get(..len).unwrap_or("");
                match decode_raw(blob) {
                    Ok(inner) => {
                        // `#script "Name"` is a file-level directive; inlined it means nothing.
                        let inner = match inner.starts_with("#script") {
                            true => inner.split_once('\n').map_or("", |x| x.1),
                            false => &inner,
                        };
                        out.push_str(inner.trim_matches('\n'));
                        out.push('\n');
                    }
                    Err(_) => out.push_str(whole),
                }
                rest = tail.get(len..).unwrap_or("");
            }
            None => {
                out.push_str("eval");
                rest = tail.get(4..).unwrap_or("");
            }
        }
    }
    out.push_str(rest);
    (out, n)
}

/// The length of the `eval("…")` call at the start of `s` and its blob.
fn eval_blob(s: &str) -> Option<(usize, &str)> {
    let r = s.strip_prefix("eval")?.trim_start_matches(py_space).strip_prefix('(')?;
    let r = r.trim_start_matches(py_space).strip_prefix('"')?;
    let version = r.strip_prefix("@JSXBIN@ES@")?;
    let at = version.find('@').filter(|&a| a > 0)?;
    let body = version.get(at + 1..)?;
    let len = body.find(|c: char| !c.is_ascii_alphanumeric()).unwrap_or(body.len());
    if len == 0 {
        return None;
    }
    let end = body.get(len..)?.strip_prefix('"')?.trim_start_matches(py_space).strip_prefix(')')?;
    let (start, stop) = (s.len() - r.len(), s.len() - body.len() + len);
    Some((s.len() - end.len(), s.get(start..stop)?))
}

// ---------------------------------------------------------------------------------------------
// Reader: JSXBIN text -> node tree.
// ---------------------------------------------------------------------------------------------

/// A number literal: JSXBIN stores small ones as ints, the rest as doubles.
#[derive(Clone, Copy, Debug)]
enum Num {
    I(i64),
    F(f64),
}

impl Default for Num {
    fn default() -> Self {
        Num::I(0)
    }
}

impl Num {
    fn f(self) -> f64 {
        match self {
            Num::I(i) => i as f64,
            Num::F(f) => f,
        }
    }
    fn neg(self) -> Num {
        match self {
            Num::I(i) => Num::I(-i),
            Num::F(f) => Num::F(-f),
        }
    }
}

/// Inline literal ("variant").
#[derive(Clone, Debug)]
enum Lit {
    Undef,
    Null,
    Bool(bool),
    Num(Num),
    Str(String),
}

/// (line number, body statement, labels); the line's sign is layout too.
#[derive(Debug, Default)]
struct Li {
    line: i64,
    body: Opt,
    labels: Vec<String>,
}

/// One node; `t` is its marker and only that marker's fields are set (as in the Python version).
#[derive(Debug, Default)]
struct Node {
    t: char,
    li: Option<Li>,
    target: Opt,
    expr: Opt,
    l: Opt,
    r: Opt,
    fn_: Opt,
    args: Opt,
    test: Opt,
    alt: Opt,
    init: Opt,
    upd: Opt,
    var: Opt,
    obj: Opt,
    index: Opt,
    end: Opt,
    fin: Opt,
    yes: Opt,
    no: Opt,
    lit: Option<Lit>,
    lv: Option<Lit>,
    rv: Option<Lit>,
    v: Option<Lit>,
    op: String,
    name: String,
    label: String,
    src: String,
    flags: String,
    ref_: (String, bool),
    compound: bool,
    brk: bool,
    new: bool,
    each: bool,
    post: bool,
    comma: bool,
    decl: bool,
    kind: i64,
    delta: Num,
    start: Num,
    step: Num,
    params: Vec<(String, i64)>,
    items: Option<Vec<Opt>>,
    funcs: Vec<Opt>,
    stmts: Vec<Opt>,
    cases: Vec<Opt>,
    bodies: Vec<Opt>,
    props: Vec<(String, Opt)>,
    catches: Vec<(String, Opt, Opt)>,
    parts: Vec<(Opt, i64)>,
}

struct Reader {
    s: Vec<char>,
    i: usize,
    /// Zeros still owed by a run-length coded zero run.
    zeros: i64,
    syms: HashMap<i64, String>,
    /// JSXBIN 2.0 stores a few extra flags.
    v2: bool,
    depth: usize,
}

impl Reader {
    fn new(text: &str) -> R<Self> {
        let mut text = text.trim_start_matches('\u{feff}').trim_matches(py_space);
        if let Some(rest) = text.strip_prefix("eval(\"") {
            // shipped wrapped: eval("@JSXBIN@...");
            text = rest.split('"').next().unwrap_or("");
        }
        let rest = text.strip_prefix("@JSXBIN@ES@").ok_or("not a JSXBIN file (no @JSXBIN@ES@ header)")?;
        let (version, body) = rest.split_once('@').unwrap_or((rest, ""));
        Ok(Reader { s: body.chars().filter(|&c| !py_space(c) && c != '\\').collect(), i: 0, zeros: 0, syms: HashMap::new(), v2: version != "1.0", depth: 0 })
    }

    fn peek(&self) -> Option<char> {
        self.s.get(self.i).copied()
    }

    fn raw(&mut self) -> R<char> {
        let c = self.peek().ok_or_else(|| format!("unexpected end of data at offset {} (of {})", self.i, self.s.len()))?;
        self.i += 1;
        Ok(c)
    }

    /// 'A' is one zero, '0'+c is a run of ord(c)-0x3F zeros (another run follows when > 27).
    fn zero_run(&mut self) -> R<i64> {
        let mut total = 0;
        loop {
            match self.peek() {
                Some('A') => {
                    self.i += 1;
                    return Ok(total + 1);
                }
                Some('0') => {
                    let c = self.s.get(self.i + 1).ok_or("unexpected end of data in a zero run")?;
                    let n = *c as i64 - 0x3F;
                    self.i += 2;
                    total += n;
                    if n <= 0x1B {
                        return Ok(total);
                    }
                }
                _ => return Ok(total),
            }
        }
    }

    fn in_zero_run(&mut self) -> R<bool> {
        if self.zeros == 0 {
            self.zeros = self.zero_run()?;
        }
        if self.zeros != 0 {
            self.zeros -= 1;
            return Ok(true);
        }
        Ok(false)
    }

    fn byte(&mut self) -> R<u8> {
        if self.in_zero_run()? {
            return Ok(0);
        }
        let c = self.raw()?;
        if c.is_ascii_uppercase() {
            return Ok(c as u8 - b'A');
        }
        let n = LOWER.chars().position(|x| x == c);
        let second = self.raw()?;
        match (n, UPPER.chars().position(|x| x == second)) {
            // n < 8 and rest < 32: fits a byte
            (Some(n), Some(rest)) => Ok((n * 32 + rest) as u8),
            _ => Err(format!("bad byte at {}", self.i - 2)),
        }
    }

    fn int(&mut self) -> R<i64> {
        if self.in_zero_run()? {
            return Ok(0);
        }
        let neg = self.peek() == Some('y');
        if neg {
            self.i += 1;
        }
        let v = match self.peek() {
            // 4 bytes are a signed int32 (-2**31 is stored without the 'y' sign), 2 bytes unsigned
            Some('4') => {
                self.i += 1;
                i64::from(i32::from_le_bytes([self.byte()?, self.byte()?, self.byte()?, self.byte()?]))
            }
            Some('2') => {
                self.i += 1;
                i64::from(u16::from_le_bytes([self.byte()?, self.byte()?]))
            }
            _ => i64::from(self.byte()?),
        };
        Ok(if neg { -v } else { v })
    }

    fn string(&mut self) -> R<String> {
        let k = self.int()?;
        (0..k).map(|_| py_chr(self.int()?)).collect()
    }

    fn bool(&mut self) -> R<bool> {
        match self.raw()? {
            't' => Ok(true),
            'f' => Ok(false),
            c => Err(format!("expected bool at {}, got {c:?}", self.i - 1)),
        }
    }

    /// A flag only JSXBIN 2.0 stores.
    fn flag2(&mut self) -> R<bool> {
        if self.v2 { self.bool() } else { Ok(false) }
    }

    fn number(&mut self) -> R<Num> {
        if self.peek() == Some('8') {
            self.i += 1;
            let mut b = [0u8; 8];
            for x in &mut b {
                *x = self.byte()?;
            }
            return Ok(Num::F(f64::from_le_bytes(b)));
        }
        Ok(Num::I(self.int()?))
    }

    fn id(&mut self) -> R<String> {
        let p = self.i;
        let n = if self.peek() == Some('z') {
            self.i += 1;
            let name = self.string()?;
            let n = self.int()?;
            self.syms.insert(n, name);
            n
        } else {
            self.int()?
        };
        self.syms.get(&n).cloned().ok_or_else(|| format!("unknown symbol {n} at {p}"))
    }

    fn ref_(&mut self) -> R<(String, bool)> {
        Ok((self.id()?, self.flag2()?))
    }

    fn variant(&mut self) -> R<Option<Lit>> {
        if self.peek() == Some('n') {
            self.i += 1;
            return Ok(None);
        }
        self.variant_core().map(Some)
    }

    fn variant_core(&mut self) -> R<Lit> {
        Ok(match self.raw()? {
            'a' => Lit::Undef,
            'b' => Lit::Null,
            'c' => Lit::Bool(self.bool()?),
            'd' => Lit::Num(self.number()?),
            'e' => Lit::Str(self.string()?),
            t => return Err(format!("unexpected literal type {t:?} at {}", self.i - 1)),
        })
    }

    fn lineinfo(&mut self) -> R<Option<Li>> {
        let line = self.int()?;
        let body = self.node()?;
        let k = self.count()?;
        let labels = (0..k).map(|_| self.id()).collect::<R<_>>()?;
        Ok(Some(Li { line, body, labels }))
    }

    fn count(&mut self) -> R<i64> {
        Ok(self.int()?.abs())
    }

    fn nodes(&mut self) -> R<Vec<Opt>> {
        let k = self.count()?;
        (0..k).map(|_| self.node()).collect()
    }

    fn node(&mut self) -> R<Opt> {
        let p = self.i;
        let m = self.raw()?;
        if m == 'n' {
            return Ok(None);
        }
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return Err(format!("nested too deeply at {p}"));
        }
        let mut n = self.layout(m).map_err(|e| if e.is_empty() { format!("unknown node marker {m:?} at {p}") } else { e })?;
        self.depth -= 1;
        n.t = m;
        Ok(Some(Box::new(n)))
    }

    /// Node layouts, by marker (unused fields are read and dropped).
    fn layout(&mut self, m: char) -> R<Node> {
        let d = Node::default;
        Ok(match m {
            // [items]
            'A' => Node { args: self.node()?, ..d() },
            // target = expr (member, index or global target)
            'B' => Node { target: self.node()?, expr: self.node()?, lit: self.variant()?, compound: self.bool()?, ..d() },
            // binary operator / && ||; a literal operand sits in lv / rv
            'C' | 'U' => Node { op: self.id()?, l: self.node()?, r: self.node()?, lv: self.variant()?, rv: self.variant()?, ..d() },
            // break / continue
            'D' => Node { li: self.lineinfo()?, label: self.id()?, brk: self.bool()?, ..d() },
            // call / new
            'E' => Node { fn_: self.node()?, args: self.node()?, new: self.bool()?, ..d() },
            'F' => Node { v: Some(self.variant_core()?), ..d() },
            // const name = value
            'G' => {
                let name = self.id()?;
                self.int()?;
                let n = Node { name, expr: self.node()?, lit: self.variant()?, ..d() };
                self.bool()?;
                self.bool()?;
                n
            }
            // debugger
            'H' => Node { li: self.lineinfo()?, ..d() },
            // do body while (test); while; expression statement; return; throw
            'I' | 'l' => Node { li: self.lineinfo()?, test: self.node()?, ..d() },
            'J' | 'Z' | 'f' => Node { li: self.lineinfo()?, expr: self.node()?, ..d() },
            'K' => Node { li: self.lineinfo()?, init: self.node()?, test: self.node()?, upd: self.node()?, ..d() },
            // for (each) (var in obj)
            'L' => {
                let n = Node { li: self.lineinfo()?, var: self.node()?, obj: self.node()?, ..d() };
                self.int()?;
                self.id()?;
                Node { each: self.flag2()?, ..n }
            }
            // function: slots, counts of params / vars / consts, name, kind (0 decl, 1 script, 2 expression), end line
            'M' => {
                let li = self.lineinfo()?;
                let k = self.count()?;
                let params = (0..k).map(|_| Ok((self.id()?, self.int()?))).collect::<R<_>>()?;
                for _ in 0..3 {
                    self.int()?;
                }
                let n = Node { li, params, name: self.id()?, kind: self.int()?, ..d() };
                self.int()?;
                n
            }
            // function expression (wraps M)
            'N' => Node { li: self.lineinfo()?, fn_: self.node()?, ..d() },
            'O' => Node { li: self.lineinfo()?, test: self.node()?, alt: self.node()?, ..d() },
            // ++ / -- on a member, index or global
            'P' => Node { target: self.node()?, delta: Num::I(self.int()?), post: self.bool()?, ..d() },
            'Q' => Node { ref_: self.ref_()?, obj: self.node()?, index: self.node()?, ..d() },
            // argument list; comma: comma expression
            'R' => Node { items: Some(self.nodes()?), comma: self.bool()?, ..d() },
            // name = expr, for a declared local / script var
            'S' => {
                let name = self.id()?;
                self.int()?;
                Node { name, expr: self.node()?, lit: self.variant()?, compound: self.bool()?, decl: self.bool()?, ..d() }
            }
            // ++ / -- on a local
            'T' => {
                let name = self.id()?;
                self.int()?;
                Node { name, delta: self.number()?, post: self.bool()?, ..d() }
            }
            'V' => {
                let n = Node { ref_: self.ref_()?, ..d() };
                self.int()?;
                n
            }
            // { key: value }
            'W' => {
                self.id()?;
                let k = self.count()?;
                Node { props: (0..k).map(|_| Ok((self.id()?, self.node()?))).collect::<R<_>>()?, ..d() }
            }
            'X' => Node { ref_: self.ref_()?, obj: self.node()?, ..d() },
            'Y' => Node { src: self.string()?, flags: self.string()?, ..d() },
            // for (var = start; var op end; var += step)
            'a' => {
                let n = Node { li: self.lineinfo()?, var: self.node()?, start: self.number()?, end: self.node()?, step: self.number()?, ..d() };
                self.int()?;
                Node { op: self.id()?, ..n }
            }
            // block: hoisted function declarations, then statements
            'b' => Node { li: self.lineinfo()?, funcs: self.nodes()?, stmts: self.nodes()?, ..d() },
            'c' => Node { li: self.lineinfo()?, test: self.node()?, cases: self.nodes()?, bodies: self.nodes()?, ..d() },
            'd' => Node { test: self.node()?, yes: self.node()?, no: self.node()?, ..d() },
            'e' => Node { ref_: self.ref_()?, ..d() },
            // try
            'g' => {
                let li = self.lineinfo()?;
                let k = self.count()?;
                let fin = self.node()?;
                let catches = (0..k).map(|_| Ok((self.id()?, self.node()?, self.node()?))).collect::<R<_>>()?;
                Node { li, fin, catches, ..d() }
            }
            // unary - + ! ~ void, typeof / delete
            'h' | 'i' => Node { op: self.id()?, expr: self.node()?, ..d() },
            'j' => {
                let n = Node { name: self.id()?, ..d() };
                self.flag2()?;
                n
            }
            // default xml namespace = x
            'k' => Node { expr: self.node()?, ..d() },
            'm' => Node { li: self.lineinfo()?, obj: self.node()?, ..d() },
            // XML literal: (part, kind) with kind 0 text, 1 tag, 2 attribute, 3 content
            'o' => {
                let k = self.count()?;
                Node { parts: (0..k).map(|_| Ok((self.node()?, self.int()?))).collect::<R<_>>()?, ..d() }
            }
            // obj.ns::name, obj..name
            'p' | 'q' => {
                let n = Node { ref_: self.ref_()?, obj: self.node()?, ..d() };
                self.node()?;
                self.node()?;
                if m == 'p' { Node { name: self.id()?, ..n } } else { n }
            }
            // obj.(filter)
            'r' => Node { ref_: self.ref_()?, obj: self.node()?, expr: self.node()?, ..d() },
            // unknown in the reference decoder too
            's' => Node { name: self.id()?, expr: self.node()?, ..d() },
            _ => return Err(String::new()),
        })
    }
}

/// Python's `chr`, with lone surrogates kept as private-use chars.
fn py_chr(c: i64) -> R<char> {
    let u = u32::try_from(c).map_err(|_| format!("character {c} out of range"))?;
    match u {
        0xD800..=0xDFFF => char::from_u32(u - 0xD800 + SURROGATE),
        SURROGATE..=0x10_FFFF => None,
        _ => char::from_u32(u),
    }
    .ok_or_else(|| format!("character {c} out of range"))
}

// ---------------------------------------------------------------------------------------------
// Printer: node tree -> JSX text with brackets wherever precedence needs them.
// ---------------------------------------------------------------------------------------------

fn binary(op: &str) -> R<i32> {
    Ok(match op {
        "*" | "/" | "%" => 14,
        "+" | "-" => 13,
        "<<" | ">>" | ">>>" => 12,
        "<" | ">" | "<=" | ">=" | "instanceof" | "in" => 11,
        "==" | "!=" | "===" | "!==" => 10,
        "&" => 9,
        "^" => 8,
        "|" => 7,
        "&&" => 6,
        "||" => 5,
        _ => return Err(format!("unknown operator {op:?}")),
    })
}

/// ExtendScript's own parser (found by experiment): & ^ | share one level, && || share one level,
/// all left-associative. Output must parse the same under both tables.
fn extendscript(op: &str) -> R<i32> {
    match op {
        "&" | "^" | "|" => Ok(8),
        "&&" | "||" => Ok(5),
        _ => binary(op),
    }
}

fn family(op: &str) -> Option<&'static str> {
    match op {
        "&" | "^" | "|" => Some("bit"),
        "&&" | "||" => Some("logic"),
        _ => None,
    }
}

fn is_ident(s: &str) -> bool {
    let mut c = s.chars();
    c.next().is_some_and(|f| f.is_ascii_alphabetic() || f == '_' || f == '$')
        && c.all(|x| x.is_ascii_alphanumeric() || x == '_' || x == '$')
        && !RESERVED.contains(&s)
}

/// Names printed as a[1] / {1: ...}.
fn is_index(s: &str) -> bool {
    s == "0" || (s.len() <= 9 && s.starts_with(|c: char| ('1'..='9').contains(&c)) && s.bytes().all(|b| b.is_ascii_digit()))
}

fn js_string(s: &str) -> String {
    let mut out = String::from("\"");
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\x08' => out.push_str("\\b"),
            '\x0c' => out.push_str("\\f"),
            ' '..='~' => out.push(ch),
            // control and non-ASCII characters as \uXXXX keep the file pure ASCII
            _ if ch as u32 >= SURROGATE => out.push_str(&format!("\\u{:04x}", ch as u32 - SURROGATE + 0xD800)),
            _ => out.push_str(&format!("\\u{:04x}", ch as u32)),
        }
    }
    out.push('"');
    out
}

/// Every prefix of `digits`, read as an integer, is exactly a double (Python's `float(n) == n`).
fn exact_prefixes(digits: &str) -> bool {
    let mut n: Vec<u32> = vec![];
    for d in digits.bytes() {
        let mut carry = u64::from(d - b'0');
        for limb in &mut n {
            let x = u64::from(*limb) * 10 + carry;
            *limb = x as u32;
            carry = x >> 32;
        }
        if carry > 0 {
            n.push(carry as u32);
        }
        let Some(top) = n.last() else { continue };
        let bits = n.len() as u32 * 32 - top.leading_zeros();
        let tz = n.iter().position(|&l| l != 0).map_or(0, |i| i as u32 * 32 + n.get(i).map_or(0, |l| l.trailing_zeros()));
        if bits - tz > 53 || bits > 1024 {
            return false;
        }
    }
    true
}

/// Number text that ExtendScript reads back to the very same double, and its precedence.
///
/// ExtendScript's own number parser is not exact (found by experiment on 3,800 values): it reads
/// the digits into a double and divides by 10**k, keeping about 17 digits. A plain decimal is
/// used when that is exact; otherwise mantissa / 2**k (or * 2**k), which the encoder folds back
/// into the same literal bit for bit.
fn js_number(v: Num) -> (String, i32) {
    let v = match v {
        Num::I(i) => return (i.to_string(), if i < 0 { 15 } else { 20 }),
        Num::F(f) => f,
    };
    if v.is_nan() {
        return ("0 / 0".into(), 14);
    }
    if v.is_infinite() {
        return (if v > 0.0 { "1 / 0" } else { "-1 / 0" }.into(), 14);
    }
    let sign = if v.is_sign_negative() { "-" } else { "" };
    // Rust prints the shortest round-trip digits without an exponent, as Python's Decimal(repr(v)) "f".
    let text = v.abs().to_string();
    let (whole, frac) = text.split_once('.').unwrap_or((&text, ""));
    let frac = frac.trim_end_matches('0');
    if exact_prefixes(&format!("{}{frac}", whole.trim_start_matches('0'))) && frac.len() <= 17 {
        let dot = if frac.is_empty() { String::new() } else { format!(".{frac}") };
        return (format!("{sign}{whole}{dot}"), if sign.is_empty() { 20 } else { 15 });
    }
    let bits = v.abs().to_bits();
    let (exp, man) = ((bits >> 52) as i64, bits & ((1 << 52) - 1));
    let (mut m, mut e) = if exp == 0 { (man, -1074) } else { (man | 1 << 52, exp - 1075) };
    let tz = m.trailing_zeros();
    m >>= tz;
    e += i64::from(tz);
    let mut parts = vec![format!("{sign}{m}")];
    let mut k = e.unsigned_abs();
    while k > 0 {
        let s = k.min(32);
        parts.push((1u64 << s).to_string());
        k -= s;
    }
    (parts.join(if e > 0 { " * " } else { " / " }), 14)
}

fn need(n: &Opt) -> R<&Node> {
    n.as_deref().ok_or_else(|| "a node is missing".to_string())
}

fn li(n: &Node) -> R<&Li> {
    n.li.as_ref().ok_or_else(|| format!("node {:?} has no line info", n.t))
}

/// A block keeps braces; anything else is a bare statement.
fn braced(s: Option<&Node>) -> R<bool> {
    match s {
        None => Ok(true),
        Some(n) => Ok(n.t == 'b' && li(n)?.labels.is_empty()),
    }
}

fn wrap(text: String, q: i32, p: i32) -> String {
    if q < p { format!("({text})") } else { text }
}

/// Current function: locals by index / name, declared names.
struct Ctx {
    names: Vec<String>,
    index: HashMap<String, usize>,
    done: HashSet<String>,
}

#[derive(Default)]
struct Printer {
    ind: usize,
    ctx: Option<Ctx>,
    /// Locals to declare before the loop statement being printed.
    pending: Vec<String>,
}

impl Printer {
    fn pad(&self) -> String {
        IND.repeat(self.ind)
    }

    // -- declarations: bare `var x;` leaves no node, only the slot order in the function

    /// Mark local `name` declared here; return earlier undeclared locals to declare first.
    fn declare(&mut self, name: &str) -> R<Option<Vec<String>>> {
        let c = self.ctx.as_mut().ok_or("a declaration outside a function")?;
        let Some(&k) = c.index.get(name) else { return Ok(None) };
        if c.done.contains(name) {
            return Ok(None);
        }
        let before: Vec<String> = c.names.iter().take(k).filter(|n| !c.done.contains(*n)).cloned().collect();
        c.done.extend(before.iter().cloned());
        c.done.insert(name.to_string());
        Ok(Some(before))
    }

    /// 'var ' when a for / for-in loop variable is declared here.
    fn loop_var(&mut self, var: &Opt) -> R<&'static str> {
        let Some(v) = var.as_deref().filter(|v| v.t == 'V') else { return Ok("") };
        match self.declare(&v.ref_.0)? {
            None => Ok(""),
            Some(before) => {
                self.pending.extend(before);
                Ok("var ")
            }
        }
    }

    fn function(&mut self, m: &Node, expr: bool) -> R<String> {
        if m.t != 'M' {
            return Err(format!("node {:?} is not a function", m.t));
        }
        let slots = |kind: i64| {
            let mut v: Vec<(i64, String)> = m.params.iter().filter(|(_, v)| v >> 29 == kind).map(|(n, v)| (v & 0x1FFF_FFFF, n.clone())).collect();
            v.sort();
            v.into_iter().map(|x| x.1).collect::<Vec<_>>()
        };
        let (params, names) = (slots(1), slots(2));
        let index = names.iter().enumerate().map(|(i, n)| (n.clone(), i)).collect();
        let outer = self.ctx.replace(Ctx { names, index, done: HashSet::new() });
        let script = m.kind == 1;
        if !script {
            self.ind += 1;
        }
        let mut lines = self.stmts(li(m)?.body.as_deref())?;
        let c = self.ctx.take().ok_or("lost the function context")?;
        let rest: Vec<String> = c.names.iter().filter(|n| !c.done.contains(*n)).cloned().collect();
        if !rest.is_empty() {
            lines.push(format!("{}var {};", self.pad(), rest.join(", ")));
        }
        self.ctx = outer;
        if script {
            return Ok(lines.join("\n"));
        }
        self.ind -= 1;
        let name = if !m.name.is_empty() {
            format!(" {}", m.name)
        } else if expr {
            " ".into()
        } else {
            String::new()
        };
        let head = format!("function{name}({}) ", params.join(", "));
        if lines.is_empty() {
            return Ok(head + "{}");
        }
        Ok(format!("{head}{{\n{}\n{}}}", lines.join("\n"), self.pad()))
    }

    // -- statements

    /// Lines of a block's statements at self.ind; hoisted functions go back by line.
    fn stmts(&mut self, b: Option<&Node>) -> R<Vec<String>> {
        let Some(b) = b else { return Ok(vec![]) };
        if b.t != 'b' {
            return Ok(vec![self.pad() + &self.stmt(b)?]);
        }
        let (mut order, mut fi) = (vec![], 0);
        for s in &b.stmts {
            while let Some(f) = b.funcs.get(fi) {
                if li(need(f)?)?.line.abs() > li(need(s)?)?.line.abs() {
                    break;
                }
                order.push(f);
                fi += 1;
            }
            order.push(s);
        }
        order.extend(b.funcs.iter().skip(fi));
        let mut out = vec![];
        for s in order {
            out.push(self.pad() + &self.stmt(need(s)?)?);
        }
        Ok(out)
    }

    fn block(&mut self, b: Option<&Node>) -> R<String> {
        self.ind += 1;
        let lines = self.stmts(b)?;
        self.ind -= 1;
        Ok(if lines.is_empty() { "{}".into() } else { format!("{{\n{}\n{}}}", lines.join("\n"), self.pad()) })
    }

    /// Body of if / loops / with: a block keeps braces, a single statement stays bare.
    fn body(&mut self, s: Option<&Node>) -> R<String> {
        if braced(s)? {
            return Ok(format!(" {}", self.block(s)?));
        }
        self.ind += 1;
        let text = format!("\n{}{}", self.pad(), self.stmt(s.ok_or("a node is missing")?)?);
        self.ind -= 1;
        Ok(text)
    }

    /// Text that follows a body ("else", "while"): on a new line after a bare statement.
    fn tail(&self, s: Option<&Node>, text: &str) -> R<String> {
        Ok(if braced(s)? { format!(" {text}") } else { format!("\n{}{text}", self.pad()) })
    }

    /// `var a = 1, b = 2;` is stored as a block of 2+ statements; `{var a = 1;}` stays a block.
    fn is_var_list(b: &Node) -> R<bool> {
        if !b.funcs.is_empty() || b.stmts.len() <= 1 || !li(b)?.labels.is_empty() {
            return Ok(false);
        }
        for s in &b.stmts {
            let s = need(s)?;
            if !(s.t == 'J' && li(s)?.labels.is_empty() && s.expr.as_deref().is_some_and(|e| e.t == 'S' && e.decl)) {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// Skipped `var x;` declarations go into the list right before the next declared slot.
    fn var_items(&mut self, s: &Node) -> R<Vec<String>> {
        let mut out = self.declare(&s.name)?.unwrap_or_default();
        if s.expr.is_none() && s.lit.is_none() {
            out.push(s.name.clone());
        } else {
            let v = self.value(&s.expr, &s.lit, 3)?;
            out.push(format!("{} = {v}", s.name));
        }
        Ok(out)
    }

    /// A `for (var …)` init whose bare declarators are stored as plain `V` names: one `var` clause.
    fn var_list_init(&mut self, items: &[Opt]) -> R<String> {
        let mut parts = vec![];
        for i in items {
            let i = need(i)?;
            if i.t == 'V' {
                parts.extend(self.declare(&i.ref_.0)?.unwrap_or_default());
                parts.push(i.ref_.0.clone());
            } else {
                parts.extend(self.var_items(i)?);
            }
        }
        Ok(format!("var {}", parts.join(", ")))
    }

    fn stmt(&mut self, s: &Node) -> R<String> {
        let outer = std::mem::take(&mut self.pending);
        let labels: String = s.li.as_ref().map(|l| l.labels.iter().map(|x| format!("{x}: ")).collect()).unwrap_or_default();
        let text = labels
            + &match s.t {
                'J' => self.s_expr(s)?,
                'b' if Self::is_var_list(s)? => {
                    let mut items = vec![];
                    for j in &s.stmts {
                        items.extend(self.var_items(need(&need(j)?.expr)?)?);
                    }
                    format!("var {};", items.join(", "))
                }
                'b' => self.block(Some(s))?,
                'M' => self.function(s, false)?,
                'O' => self.s_if(s)?,
                'l' => self.s_while(s)?,
                'I' => {
                    let body = li(s)?.body.as_deref();
                    let b = self.body(body)?;
                    let w = format!("while ({});", self.ex(&s.test, 0)?);
                    format!("do{b}{}", self.tail(body, &w)?)
                }
                'K' => self.s_for(s)?,
                'a' => self.s_for_range(s)?,
                'L' => {
                    let var = self.loop_var(&s.var)?;
                    let v = self.ex(&s.var, 19)?;
                    let o = self.ex(&s.obj, 0)?;
                    let b = self.body(li(s)?.body.as_deref())?;
                    format!("for{} ({var}{v} in {o}){b}", if s.each { " each" } else { "" })
                }
                'c' => self.s_switch(s)?,
                'g' => self.s_try(s)?,
                'f' => format!("throw {};", self.ex(&s.expr, 0)?),
                'Z' => match s.expr {
                    Some(_) => format!("return {};", self.ex(&s.expr, 0)?),
                    None => "return;".into(),
                },
                'D' => {
                    let label = if s.label.is_empty() { String::new() } else { format!(" {}", s.label) };
                    format!("{}{label};", if s.brk { "break" } else { "continue" })
                }
                'H' => "debugger;".into(),
                'm' => {
                    let o = self.ex(&s.obj, 0)?;
                    format!("with ({o}){}", self.body(li(s)?.body.as_deref())?)
                }
                t => return Err(format!("node {t:?} cannot be a statement")),
            };
        let mine = std::mem::replace(&mut self.pending, outer);
        Ok(if mine.is_empty() { text } else { format!("var {};\n{}{text}", mine.join(", "), self.pad()) })
    }

    fn s_expr(&mut self, s: &Node) -> R<String> {
        if s.expr.is_none() {
            return Ok(";".into());
        }
        let text = self.ex(&s.expr, 0)?;
        Ok(if text.starts_with('{') || text.starts_with("function") { format!("({text});") } else { format!("{text};") })
    }

    fn s_if(&mut self, s: &Node) -> R<String> {
        let body = li(s)?.body.as_deref();
        let test = self.ex(&s.test, 0)?;
        let mut text = format!("if ({test}){}", self.body(body)?);
        if let Some(alt) = s.alt.as_deref() {
            let e = if alt.t == 'O' { format!("else {}", self.stmt(alt)?) } else { format!("else{}", self.body(Some(alt))?) };
            text += &self.tail(body, &e)?;
        }
        Ok(text)
    }

    fn s_while(&mut self, s: &Node) -> R<String> {
        let body = li(s)?.body.as_deref();
        // found by experiment: while (true) stores no test, for (;;) stores the literal true
        if s.test.as_deref().is_some_and(|t| t.t == 'F' && matches!(t.v, Some(Lit::Bool(true)))) {
            return Ok(format!("for (;;){}", self.body(body)?));
        }
        let test = if s.test.is_some() { self.ex(&s.test, 0)? } else { "true".into() };
        Ok(format!("while ({test}){}", self.body(body)?))
    }

    fn s_for(&mut self, s: &Node) -> R<String> {
        let init = match s.init.as_deref() {
            None => String::new(),
            Some(i) if i.t == 'R' && i.comma => {
                let items = i.items.as_deref().unwrap_or_default();
                let decl = |x: &Opt| x.as_deref().is_some_and(|x| x.t == 'S' && x.decl);
                if items.iter().all(|x| decl(x) || x.as_deref().is_some_and(|x| x.t == 'V')) && items.iter().any(decl) {
                    self.var_list_init(items)?
                } else {
                    self.ex(&s.init, 0)?
                }
            }
            Some(i) if i.t == 'S' && i.decl => format!("var {}", self.var_items(i)?.join(", ")),
            Some(_) => self.ex(&s.init, 0)?,
        };
        let test = if s.test.is_some() { self.ex(&s.test, 0)? } else { String::new() };
        let upd = if s.upd.is_some() { self.ex(&s.upd, 0)? } else { String::new() };
        Ok(format!("for ({init}; {test}; {upd}){}", self.body(li(s)?.body.as_deref())?))
    }

    fn s_for_range(&mut self, s: &Node) -> R<String> {
        let var = self.loop_var(&s.var)?;
        let v = self.ex(&s.var, 19)?;
        let step = s.step.f();
        let upd = if step == 1.0 {
            format!("{v}++")
        } else if step == -1.0 {
            format!("{v}--")
        } else if step >= 0.0 {
            format!("{v} += {}", js_number(s.step).0)
        } else {
            format!("{v} -= {}", js_number(s.step.neg()).0)
        };
        let end = self.operand(&s.end, &None, &s.op, true)?;
        let body = self.body(li(s)?.body.as_deref())?;
        Ok(format!("for ({var}{v} = {}; {v} {} {end}; {upd}){body}", js_number(s.start).0, s.op))
    }

    fn s_switch(&mut self, s: &Node) -> R<String> {
        let mut lines = vec![format!("switch ({}) {{", self.ex(&s.test, 0)?)];
        self.ind += 1;
        for (i, case) in s.cases.iter().enumerate() {
            for item in need(case)?.items.as_deref().ok_or("a case without items")? {
                let text = if item.is_some() { format!("case {}:", self.ex(item, 0)?) } else { "default:".into() };
                lines.push(self.pad() + &text);
            }
            if let Some(body) = s.bodies.get(i) {
                self.ind += 1;
                lines.extend(self.stmts(body.as_deref())?);
                self.ind -= 1;
            }
        }
        self.ind -= 1;
        Ok(format!("{}\n{}}}", lines.join("\n"), self.pad()))
    }

    fn s_try(&mut self, s: &Node) -> R<String> {
        let mut text = format!("try {}", self.block(li(s)?.body.as_deref())?);
        for (name, cond, body) in &s.catches {
            let cond = if cond.is_some() { format!(" if {}", self.ex(cond, 0)?) } else { String::new() };
            text += &format!(" catch ({name}{cond}) {}", self.block(body.as_deref())?);
        }
        if s.fin.is_some() {
            text += &format!(" finally {}", self.block(s.fin.as_deref())?);
        }
        Ok(text)
    }

    // -- expressions: ex(node, p) brackets the node when it binds looser than p

    fn ex(&mut self, n: &Opt, p: i32) -> R<String> {
        let (text, q) = self.expr(need(n)?)?;
        Ok(wrap(text, q, p))
    }

    fn value(&mut self, n: &Opt, lit: &Option<Lit>, p: i32) -> R<String> {
        if n.is_some() {
            return self.ex(n, p);
        }
        let (text, q) = lit_text(lit.as_ref().ok_or("a value is missing")?);
        Ok(wrap(text, q, p))
    }

    fn member(&mut self, obj: &Opt, name: &str) -> R<String> {
        let o = self.obj(obj)?;
        let at_ident = name.strip_prefix('@').is_some_and(is_ident);
        Ok(if is_ident(name) || name == "*" || name == "@*" || at_ident {
            format!("{o}.{name}")
        } else if is_index(name) {
            format!("{o}[{name}]")
        } else {
            format!("{o}[{}]", js_string(name))
        })
    }

    /// Object of a member access / callee: brackets around numbers and function expressions.
    fn obj(&mut self, n: &Opt) -> R<String> {
        let node = need(n)?;
        if node.t == 'N' || (node.t == 'F' && matches!(node.v, Some(Lit::Num(_)))) {
            return Ok(format!("({})", self.expr(node)?.0));
        }
        self.ex(n, 19)
    }

    fn args(&mut self, r: &Opt) -> R<String> {
        let Some(r) = r.as_deref() else { return Ok(String::new()) };
        let mut out = vec![];
        for a in r.items.as_deref().ok_or("an argument list without items")? {
            out.push(if a.is_some() { self.ex(a, 3)? } else { String::new() });
        }
        Ok(out.join(", "))
    }

    fn compound(&mut self, target: String, c: &Opt) -> R<(String, i32)> {
        let c = need(c)?;
        if !matches!(c.t, 'C' | 'U') || c.l.is_some() || c.lv.is_some() {
            return Err("compound assignment with a left operand".into());
        }
        Ok((format!("{target} {}= {}", c.op, self.value(&c.r, &c.rv, 3)?), 3))
    }

    fn expr(&mut self, n: &Node) -> R<(String, i32)> {
        Ok(match n.t {
            'F' => lit_text(n.v.as_ref().ok_or("a literal is missing")?),
            'V' | 'e' => (n.ref_.0.clone(), 20),
            'j' => (n.name.clone(), 20),
            'X' => (self.member(&n.obj, &n.ref_.0)?, 19),
            'Q' => {
                let o = self.obj(&n.obj)?;
                (format!("{o}[{}]", self.ex(&n.index, 0)?), 19)
            }
            'E' => {
                let mut f = self.obj(&n.fn_)?;
                if n.new && has_call(&n.fn_) && !f.starts_with('(') {
                    f = format!("({f})");
                }
                (format!("{}{f}({})", if n.new { "new " } else { "" }, self.args(&n.args)?), 19)
            }
            'C' | 'U' => {
                let l = self.operand(&n.l, &n.lv, &n.op, false)?;
                let r = self.operand(&n.r, &n.rv, &n.op, true)?;
                (format!("{l} {} {r}", n.op), binary(&n.op)?)
            }
            'h' | 'i' => {
                let e = need(&n.expr)?;
                let mut op = n.op.clone();
                if !op.is_empty() && op.chars().all(char::is_alphabetic) {
                    op.push(' ');
                }
                // ExtendScript reads -a++ as (-a)++
                let arg = self.ex(&n.expr, if matches!(e.t, 'T' | 'P') && e.post { 17 } else { 15 })?;
                let first: String = arg.chars().take(1).collect();
                if "+-".contains(op.as_str()) && "+-".contains(first.as_str()) {
                    op.push(' ');
                }
                (op + &arg, 15)
            }
            'T' => incdec(n.name.clone(), n.delta, n.post),
            'P' => incdec(self.ex(&n.target, 19)?, n.delta, n.post),
            'S' if n.decl => (format!("var {}", self.var_items(n)?.join(", ")), 3),
            'S' if n.compound => self.compound(n.name.clone(), &n.expr)?,
            'S' => (format!("{} = {}", n.name, self.value(&n.expr, &n.lit, 3)?), 3),
            'B' => {
                let target = self.ex(&n.target, 19)?;
                if n.compound { self.compound(target, &n.expr)? } else { (format!("{target} = {}", self.value(&n.expr, &n.lit, 3)?), 3) }
            }
            'G' => (format!("const {} = {}", n.name, self.value(&n.expr, &n.lit, 3)?), 3),
            // ExtendScript groups a ? b : c ? d : e as (a ? b : c) ? d : e, so nested ?: get brackets
            'd' => {
                let t = self.ex(&n.test, 5)?;
                let y = self.ex(&n.yes, 5)?;
                (format!("{t} ? {y} : {}", self.ex(&n.no, 5)?), 4)
            }
            'R' => {
                let mut out = vec![];
                for a in n.items.as_deref().unwrap_or_default() {
                    out.push(self.ex(a, 3)?);
                }
                (out.join(", "), if n.comma { 1 } else { 3 })
            }
            'A' => {
                let mut items = self.args(&n.args)?;
                if n.args.as_deref().and_then(|a| a.items.as_deref()).and_then(<[Opt]>::last).is_some_and(Option::is_none) {
                    items.push(',');
                }
                (format!("[{items}]"), 20)
            }
            'W' => (self.object(n)?, 20),
            'Y' => (format!("/{}/{}", n.src, n.flags), 20),
            'N' => (self.function(need(&n.fn_)?, true)?, 20),
            'k' => {
                let e = need(&n.expr)?;
                if !matches!(e.t, 'A' | 'E') {
                    return Err("default xml namespace without arguments".into());
                }
                (format!("default xml namespace = {}", self.args(&e.args)?), 3)
            }
            'o' => {
                let mut out = String::new();
                for (part, kind) in &n.parts {
                    out += &self.xml_part(part, *kind)?;
                }
                (out, 20)
            }
            'p' => {
                let o = self.obj(&n.obj)?;
                (format!("{o}.{}{}::{}", if n.ref_.1 { "@" } else { "" }, n.ref_.0, n.name), 19)
            }
            'q' => (format!("{}..{}", self.obj(&n.obj)?, n.ref_.0), 19),
            'r' => {
                let o = self.obj(&n.obj)?;
                (format!("{o}.({})", self.ex(&n.expr, 0)?), 19)
            }
            t => return Err(format!("cannot print node {t:?}")),
        })
    }

    fn operand(&mut self, n: &Opt, lit: &Option<Lit>, op: &str, right: bool) -> R<String> {
        let r = i32::from(right);
        let Some(node) = n.as_deref().filter(|x| matches!(x.t, 'C' | 'U')) else {
            return self.value(n, lit, binary(op)? + r);
        };
        let c = node.op.as_str();
        let bracket = (c != op && family(c).is_some() && family(c) == family(op)) || binary(c)? < binary(op)? + r || extendscript(c)? < extendscript(op)? + r;
        let text = self.expr(node)?.0;
        Ok(if bracket { format!("({text})") } else { text })
    }

    fn props(&mut self, n: &Node) -> R<Vec<String>> {
        let mut out = vec![];
        for (k, v) in &n.props {
            let key = if is_ident(k) || is_index(k) { k.clone() } else { js_string(k) };
            out.push(format!("{key}: {}", self.ex(v, 3)?));
        }
        Ok(out)
    }

    fn object(&mut self, n: &Node) -> R<String> {
        if n.props.is_empty() {
            return Ok("{}".into());
        }
        let flat = format!("{{{}}}", self.props(n)?.join(", "));
        if flat.chars().count() <= 80 && !flat.contains('\n') {
            return Ok(flat);
        }
        self.ind += 1;
        let items = self.props(n)?;
        let pad = self.pad();
        self.ind -= 1;
        let items: Vec<String> = items.iter().map(|i| format!("{pad}{i}")).collect();
        Ok(format!("{{\n{}\n{}}}", items.join(",\n"), self.pad()))
    }

    fn xml_part(&mut self, part: &Opt, kind: i64) -> R<String> {
        let p = need(part)?;
        if kind == 0 {
            return match &p.v {
                Some(Lit::Str(s)) => Ok(s.clone()),
                _ => Err("XML text that is not a string".into()),
            };
        }
        let list: Vec<&Node> = if p.t == 'b' { p.stmts.iter().map(need).collect::<R<_>>()? } else { vec![p] };
        let mut out = vec![];
        for s in list {
            out.push(self.ex(&s.expr, 3)?);
        }
        Ok(format!("{{{}}}", out.join(", ")))
    }
}

fn lit_text(v: &Lit) -> (String, i32) {
    match v {
        Lit::Str(s) => (js_string(s), 20),
        Lit::Num(n) => js_number(*n),
        Lit::Bool(b) => (b.to_string(), 20),
        Lit::Null => ("null".into(), 20),
        Lit::Undef => ("undefined".into(), 20),
    }
}

fn has_call(n: &Opt) -> bool {
    let mut n = n.as_deref();
    while let Some(x) = n.filter(|x| matches!(x.t, 'X' | 'Q' | 'p' | 'q' | 'r')) {
        n = x.obj.as_deref();
    }
    n.is_some_and(|x| x.t == 'E')
}

fn incdec(target: String, delta: Num, post: bool) -> (String, i32) {
    let op = if delta.f() == 1.0 { "++" } else { "--" };
    if post { (target + op, 16) } else { (format!("{op}{target}"), 15) }
}

#[cfg(test)]
mod tests {
    use super::{Num, js_number, unwrap};

    #[test]
    fn numbers_read_back_exactly() {
        let cases = [
            (0.5, "0.5"),
            (-0.0, "-0"),
            (1e21, "1000000000000000000000"),
            (0.1, "0.1"),
            (1.0 / 3.0, "0.3333333333333333"),
            (123_456.789, "123456.789"),
            (1e-7, "0.0000001"),
            (2f64.powi(80), "1 * 4294967296 * 4294967296 * 65536"),
        ];
        for (v, want) in cases {
            assert_eq!(js_number(Num::F(v)).0, want);
        }
    }

    #[test]
    fn unwrap_leaves_bad_blobs_and_other_text() {
        let src = "a; eval(\"@JSXBIN@ES@2.0@zz\"); evaluate();";
        assert_eq!(unwrap(src).unwrap(), src);
    }
}
