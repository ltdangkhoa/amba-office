//! A1 formula text to BIFF8 parsed tokens (`rgce`, [MS-XLS] 2.5.198), the inverse of
//! [`super::formula::decode`]. Only edited cells are compiled; untouched formulas keep their
//! original bytes.
//!
//! Covered: numbers, strings, booleans, error literals, cell and area references (with `$`,
//! whole rows and columns), references to other sheets that already have an EXTERNSHEET
//! entry, defined names, the arithmetic, text and comparison operators, `%`, unary `+`/`-`,
//! parentheses (kept as `ptgParen`, as Excel stores them), missing arguments, and every
//! function in [`super::functions`]. Anything else (a function newer than Excel 2003,
//! unions, intersections, array constants, references beyond `IV65536`, a sheet without an
//! EXTERNSHEET entry) is refused with a reason; nothing is guessed.
//!
//! Token classes follow a simple rule: operands of operators and the formula result are
//! value class, references passed to functions are reference class.

use super::functions;
use super::globals::{Book, SupBook};

/// What the compiler needs from the workbook.
pub struct Ctx<'a> {
    pub book: &'a Book,
    pub sheet_names: &'a [String],
    /// Zero-based index of the sheet the formula is in (for sheet-level names).
    pub sheet: usize,
    /// The token layout and grid to compile for.
    pub biff: Biff,
}

/// The record format a formula is compiled for: BIFF8 (`.xls`, grid `IV65536`, 16-bit rows)
/// or BIFF12 (`.xlsb`, grid `XFD1048576`, 32-bit rows and UTF-16 string constants).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Biff {
    V8,
    V12,
}

impl Biff {
    fn max_row(self) -> u32 {
        match self {
            Biff::V8 => 65_535,
            Biff::V12 => 1_048_575,
        }
    }

    fn max_col(self) -> u32 {
        match self {
            Biff::V8 => 255,
            Biff::V12 => 16_383,
        }
    }

    fn max_rgce(self) -> usize {
        match self {
            Biff::V8 => 1800,
            Biff::V12 => 16_384,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
enum Node {
    Num(f64),
    Int(u16),
    Str(String),
    Bool(bool),
    Err(u8),
    Missing,
    Ref(Option<String>, Cell),
    Area(Option<String>, Cell, Cell),
    Name(String),
    Func(String, Vec<Node>),
    Unary(u8, Box<Node>),
    Percent(Box<Node>),
    Paren(Box<Node>),
    Bin(u8, Box<Node>, Box<Node>),
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Cell {
    row: u32,
    col: u32,
    row_rel: bool,
    col_rel: bool,
}

/// Compiles `text` (with or without the leading `=`) for a cell of sheet `ctx.sheet`.
pub fn compile(text: &str, ctx: &Ctx) -> Result<Vec<u8>, String> {
    let text = text.strip_prefix('=').unwrap_or(text);
    let mut p = Parser {
        s: text.chars().collect(),
        i: 0,
        biff: ctx.biff,
    };
    let node = p.expr(0)?;
    p.ws();
    if p.i < p.s.len() {
        return Err(format!("unexpected `{}`", p.s[p.i]));
    }
    let mut out = Vec::new();
    emit(&node, false, ctx, &mut out)?;
    if out.len() > ctx.biff.max_rgce() {
        return Err("formula too long".into());
    }
    Ok(out)
}

struct Parser {
    s: Vec<char>,
    i: usize,
    biff: Biff,
}

/// Binary operators by precedence level (low to high) with their ptg id.
const LEVELS: [&[(&str, u8)]; 4] = [
    &[
        ("<>", 0x0E),
        ("<=", 0x0A),
        (">=", 0x0C),
        ("<", 0x09),
        (">", 0x0D),
        ("=", 0x0B),
    ],
    &[("&", 0x08)],
    &[("+", 0x03), ("-", 0x04)],
    &[("*", 0x05), ("/", 0x06)],
];

impl Parser {
    fn ws(&mut self) {
        while self.s.get(self.i).is_some_and(|c| c.is_whitespace()) {
            self.i += 1;
        }
    }

    fn peek(&self) -> Option<char> {
        self.s.get(self.i).copied()
    }

    fn eat(&mut self, lit: &str) -> bool {
        self.ws();
        let n = lit.chars().count();
        if self.s.len() >= self.i + n && self.s[self.i..self.i + n].iter().copied().eq(lit.chars())
        {
            self.i += n;
            true
        } else {
            false
        }
    }

    fn expr(&mut self, level: usize) -> Result<Node, String> {
        if level == LEVELS.len() {
            return self.power();
        }
        let mut lhs = self.expr(level + 1)?;
        'outer: loop {
            for &(lit, id) in LEVELS[level] {
                if self.eat(lit) {
                    let rhs = self.expr(level + 1)?;
                    lhs = Node::Bin(id, Box::new(lhs), Box::new(rhs));
                    continue 'outer;
                }
            }
            return Ok(lhs);
        }
    }

    fn power(&mut self) -> Result<Node, String> {
        let mut lhs = self.unary()?;
        while self.eat("^") {
            let rhs = self.unary()?;
            lhs = Node::Bin(0x07, Box::new(lhs), Box::new(rhs));
        }
        Ok(lhs)
    }

    fn unary(&mut self) -> Result<Node, String> {
        if self.eat("-") {
            return Ok(Node::Unary(0x13, Box::new(self.unary()?)));
        }
        if self.eat("+") {
            return Ok(Node::Unary(0x12, Box::new(self.unary()?)));
        }
        let mut n = self.primary()?;
        while self.eat("%") {
            n = Node::Percent(Box::new(n));
        }
        Ok(n)
    }

    fn primary(&mut self) -> Result<Node, String> {
        self.ws();
        let c = self.peek().ok_or("formula ends early")?;
        if c == '(' {
            self.i += 1;
            let inner = self.expr(0)?;
            if !self.eat(")") {
                return Err("missing `)`".into());
            }
            return Ok(Node::Paren(Box::new(inner)));
        }
        if c == '"' {
            return self.string();
        }
        if c == '#' {
            return self.error();
        }
        if c == '{' {
            return Err("array constants are not supported yet".into());
        }
        if let Some(rows) = self.row_range(None) {
            return Ok(rows);
        }
        if c.is_ascii_digit() || c == '.' {
            return self.number();
        }
        self.reference_or_name()
    }

    fn string(&mut self) -> Result<Node, String> {
        self.i += 1;
        let mut out = String::new();
        loop {
            match self.peek() {
                None => return Err("unterminated string".into()),
                Some('"') if self.s.get(self.i + 1) == Some(&'"') => {
                    out.push('"');
                    self.i += 2;
                }
                Some('"') => {
                    self.i += 1;
                    return Ok(Node::Str(out));
                }
                Some(ch) => {
                    out.push(ch);
                    self.i += 1;
                }
            }
        }
    }

    fn error(&mut self) -> Result<Node, String> {
        const ERRORS: [(&str, u8); 7] = [
            ("#NULL!", 0x00),
            ("#DIV/0!", 0x07),
            ("#VALUE!", 0x0F),
            ("#REF!", 0x17),
            ("#NAME?", 0x1D),
            ("#NUM!", 0x24),
            ("#N/A", 0x2A),
        ];
        for (lit, code) in ERRORS {
            if self.eat(lit) {
                return Ok(Node::Err(code));
            }
        }
        Err("unknown error literal".into())
    }

    fn number(&mut self) -> Result<Node, String> {
        let start = self.i;
        while self.peek().is_some_and(|c| c.is_ascii_digit() || c == '.') {
            self.i += 1;
        }
        if matches!(self.peek(), Some('e' | 'E')) {
            let save = self.i;
            self.i += 1;
            if matches!(self.peek(), Some('+' | '-')) {
                self.i += 1;
            }
            if self.peek().is_some_and(|c| c.is_ascii_digit()) {
                while self.peek().is_some_and(|c| c.is_ascii_digit()) {
                    self.i += 1;
                }
            } else {
                self.i = save;
            }
        }
        let text: String = self.s[start..self.i].iter().collect();
        let v: f64 = text.parse().map_err(|_| format!("bad number `{text}`"))?;
        if text.chars().all(|c| c.is_ascii_digit()) && v <= 65535.0 {
            return Ok(Node::Int(v as u16));
        }
        Ok(Node::Num(v))
    }

    fn word(&mut self) -> String {
        let start = self.i;
        while self
            .peek()
            .is_some_and(|c| c.is_alphanumeric() || matches!(c, '_' | '.' | '$' | '\\'))
        {
            self.i += 1;
        }
        self.s[start..self.i].iter().collect()
    }

    /// `1:3` or `$1:$3`: whole rows.
    fn row_range(&mut self, sheet: Option<String>) -> Option<Node> {
        let save = self.i;
        let a = self.row_part();
        if a.is_some() && self.peek() == Some(':') {
            self.i += 1;
            if let (Some((r1, rel1)), Some((r2, rel2))) = (a, self.row_part()) {
                let left = Cell {
                    row: r1,
                    col: 0,
                    row_rel: rel1,
                    col_rel: false,
                };
                let right = Cell {
                    row: r2,
                    col: self.biff.max_col(),
                    row_rel: rel2,
                    col_rel: false,
                };
                return Some(Node::Area(sheet, left, right));
            }
        }
        self.i = save;
        None
    }

    fn row_part(&mut self) -> Option<(u32, bool)> {
        let abs = self.peek() == Some('$');
        if abs {
            self.i += 1;
        }
        let start = self.i;
        while self.peek().is_some_and(|c| c.is_ascii_digit()) {
            self.i += 1;
        }
        let n: u32 = self.s[start..self.i]
            .iter()
            .collect::<String>()
            .parse()
            .ok()?;
        (1..=self.biff.max_row() + 1)
            .contains(&n)
            .then(|| (n - 1, !abs))
    }

    fn reference_or_name(&mut self) -> Result<Node, String> {
        let mut sheet = None;
        if self.peek() == Some('\'') {
            self.i += 1;
            let mut name = String::new();
            loop {
                match self.peek() {
                    None => return Err("unterminated sheet name".into()),
                    Some('\'') if self.s.get(self.i + 1) == Some(&'\'') => {
                        name.push('\'');
                        self.i += 2;
                    }
                    Some('\'') => {
                        self.i += 1;
                        break;
                    }
                    Some(ch) => {
                        name.push(ch);
                        self.i += 1;
                    }
                }
            }
            if self.peek() != Some('!') {
                return Err("missing `!` after sheet name".into());
            }
            self.i += 1;
            sheet = Some(name);
        }
        if sheet.is_some() {
            if let Some(rows) = self.row_range(sheet.clone()) {
                return Ok(rows);
            }
        }
        let start = self.i;
        let mut w = self.word();
        if sheet.is_none() && self.peek() == Some('!') {
            self.i += 1;
            sheet = Some(w);
            if let Some(rows) = self.row_range(sheet.clone()) {
                return Ok(rows);
            }
            w = self.word();
        }
        if w.is_empty() {
            return Err(format!("unexpected `{}`", self.peek().unwrap_or(' ')));
        }
        if sheet.is_none() && self.peek() == Some('(') {
            self.i += 1;
            return self.call(w);
        }
        if let Some(a) = cell(&w, self.biff) {
            if self.peek() == Some(':') {
                let save = self.i;
                self.i += 1;
                if let Some(b) = cell(&self.word(), self.biff) {
                    return Ok(Node::Area(sheet, a, b));
                }
                self.i = save;
            }
            return Ok(Node::Ref(sheet, a));
        }
        if let Some((c1, rel1)) = col_part(&w, self.biff) {
            if self.peek() == Some(':') {
                self.i += 1;
                if let Some((c2, rel2)) = col_part(&self.word(), self.biff) {
                    let left = Cell {
                        row: 0,
                        col: c1,
                        row_rel: false,
                        col_rel: rel1,
                    };
                    let right = Cell {
                        row: self.biff.max_row(),
                        col: c2,
                        row_rel: false,
                        col_rel: rel2,
                    };
                    return Ok(Node::Area(sheet, left, right));
                }
            }
        }
        if sheet.is_some() {
            return Err("unsupported sheet reference".into());
        }
        match w.to_ascii_uppercase().as_str() {
            "TRUE" => return Ok(Node::Bool(true)),
            "FALSE" => return Ok(Node::Bool(false)),
            _ => {}
        }
        if w.contains('$') || w.starts_with(|c: char| c.is_ascii_digit()) {
            self.i = start;
            return Err(format!("bad reference `{w}`"));
        }
        Ok(Node::Name(w))
    }

    fn call(&mut self, name: String) -> Result<Node, String> {
        let mut args = Vec::new();
        if self.eat(")") {
            return Ok(Node::Func(name, args));
        }
        loop {
            self.ws();
            if matches!(self.peek(), Some(',' | ')')) {
                args.push(Node::Missing);
            } else {
                args.push(self.expr(0)?);
            }
            if self.eat(",") {
                continue;
            }
            if self.eat(")") {
                return Ok(Node::Func(name, args));
            }
            return Err("missing `)` after arguments".into());
        }
    }
}

fn col_part(w: &str, biff: Biff) -> Option<(u32, bool)> {
    let (abs, letters) = match w.strip_prefix('$') {
        Some(rest) => (true, rest),
        None => (false, w),
    };
    let longest = if biff == Biff::V8 { 2 } else { 3 };
    if letters.is_empty()
        || letters.len() > longest
        || !letters.chars().all(|c| c.is_ascii_alphabetic())
    {
        return None;
    }
    let col = letters.chars().fold(0u32, |n, c| {
        n * 26 + (c.to_ascii_uppercase() as u32 - 'A' as u32 + 1)
    }) - 1;
    (col <= biff.max_col()).then_some((col, !abs))
}

/// `$A$1`, `B2`, `A$3` within the grid of `biff`.
fn cell(w: &str, biff: Biff) -> Option<Cell> {
    let split = w
        .char_indices()
        .skip(1)
        .find(|&(_, c)| c == '$' || c.is_ascii_digit())
        .map(|(i, _)| i)?;
    let (col_text, row_text) = w.split_at(split);
    let (col, col_rel) = col_part(col_text, biff)?;
    let (abs_row, digits) = match row_text.strip_prefix('$') {
        Some(rest) => (true, rest),
        None => (false, row_text),
    };
    if digits.is_empty() || !digits.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let row: u32 = digits.parse().ok()?;
    (1..=biff.max_row() + 1).contains(&row).then(|| Cell {
        row: row - 1,
        col,
        row_rel: !abs_row,
        col_rel,
    })
}

/// Function index and fixed argument count (`None` = variable) by name.
fn function(name: &str, biff: Biff) -> Option<(u16, Option<u8>)> {
    let upper = name.to_ascii_uppercase();
    match biff {
        Biff::V8 => (0u16..=400).find_map(|i| {
            let (n, argc) = functions::lookup(i)?;
            (n == upper).then_some((i, argc))
        }),
        Biff::V12 => (0u16..=484).find_map(|i| {
            let (n, argc) = crate::xlsb::ptg12::lookup(i)?;
            (n == upper).then_some((i, argc))
        }),
    }
}

fn col_bits(c: &Cell) -> u16 {
    (c.col as u16) | if c.col_rel { 0x4000 } else { 0 } | if c.row_rel { 0x8000 } else { 0 }
}

fn ixti(sheet: &str, ctx: &Ctx) -> Result<u16, String> {
    let index = ctx
        .sheet_names
        .iter()
        .position(|n| n.eq_ignore_ascii_case(sheet))
        .ok_or_else(|| format!("no sheet named `{sheet}`"))? as i16;
    ctx.book
        .externsheets
        .iter()
        .position(|&(book, first, last)| {
            matches!(ctx.book.supbooks.get(book as usize), Some(SupBook::Own))
                && first == index
                && last == index
        })
        .map(|i| i as u16)
        .ok_or_else(|| format!("a new reference to sheet `{sheet}` is not supported yet"))
}

/// A row field: 16 bits in BIFF8, 32 in BIFF12.
fn put_row(out: &mut Vec<u8>, row: u32, biff: Biff) {
    match biff {
        Biff::V8 => out.extend((row as u16).to_le_bytes()),
        Biff::V12 => out.extend(row.to_le_bytes()),
    }
}

/// `class` is the token class for references: `false` value, `true` reference.
fn emit(node: &Node, as_ref: bool, ctx: &Ctx, out: &mut Vec<u8>) -> Result<(), String> {
    let class = |base: u8| if as_ref { base } else { base + 0x20 };
    match node {
        Node::Int(v) => {
            out.push(0x1E);
            out.extend(v.to_le_bytes());
        }
        Node::Num(v) => {
            out.push(0x1F);
            out.extend(v.to_le_bytes());
        }
        Node::Str(s) => {
            let units: Vec<u16> = s.encode_utf16().collect();
            if units.len() > 255 {
                return Err("text constant longer than 255 characters".into());
            }
            if ctx.biff == Biff::V12 {
                out.push(0x17);
                out.extend((units.len() as u16).to_le_bytes());
                out.extend(units.iter().flat_map(|u| u.to_le_bytes()));
                return Ok(());
            }
            out.extend([0x17, units.len() as u8]);
            if units.iter().all(|&u| u < 0x100) {
                out.push(0);
                out.extend(units.iter().map(|&u| u as u8));
            } else {
                out.push(1);
                out.extend(units.iter().flat_map(|u| u.to_le_bytes()));
            }
        }
        Node::Bool(b) => out.extend([0x1D, *b as u8]),
        Node::Err(code) => out.extend([0x1C, *code]),
        Node::Missing => out.push(0x16),
        Node::Ref(sheet, c) => {
            if let Some(s) = sheet {
                out.push(class(0x3A));
                out.extend(ixti(s, ctx)?.to_le_bytes());
            } else {
                out.push(class(0x24));
            }
            put_row(out, c.row, ctx.biff);
            out.extend(col_bits(c).to_le_bytes());
        }
        Node::Area(sheet, a, b) => {
            if let Some(s) = sheet {
                out.push(class(0x3B));
                out.extend(ixti(s, ctx)?.to_le_bytes());
            } else {
                out.push(class(0x25));
            }
            put_row(out, a.row, ctx.biff);
            put_row(out, b.row, ctx.biff);
            out.extend(col_bits(a).to_le_bytes());
            out.extend(col_bits(b).to_le_bytes());
        }
        Node::Name(name) => {
            let local = ctx.sheet as u16 + 1;
            let found = |sheet: u16| {
                ctx.book
                    .names
                    .iter()
                    .position(|n| n.sheet == sheet && n.name.eq_ignore_ascii_case(name))
            };
            let index = found(local)
                .or_else(|| found(0))
                .ok_or_else(|| format!("unknown name `{name}`"))?;
            out.push(class(0x23));
            out.extend((index as u32 + 1).to_le_bytes());
        }
        Node::Func(name, args) => {
            let (index, fixed) = function(name, ctx.biff)
                .ok_or_else(|| format!("function `{name}` cannot be saved in this format"))?;
            if args.len() > 30 {
                return Err("more than 30 arguments".into());
            }
            for a in args {
                emit(a, true, ctx, out)?;
            }
            match fixed {
                Some(n) if n as usize == args.len() => {
                    out.push(0x41);
                    out.extend(index.to_le_bytes());
                }
                Some(n) => return Err(format!("{name} takes {n} arguments")),
                None => {
                    out.extend([0x42, args.len() as u8]);
                    out.extend(index.to_le_bytes());
                }
            }
        }
        Node::Unary(id, a) => {
            emit(a, false, ctx, out)?;
            out.push(*id);
        }
        Node::Percent(a) => {
            emit(a, false, ctx, out)?;
            out.push(0x14);
        }
        Node::Paren(a) => {
            emit(a, as_ref, ctx, out)?;
            out.push(0x15);
        }
        Node::Bin(id, a, b) => {
            emit(a, false, ctx, out)?;
            emit(b, false, ctx, out)?;
            out.push(*id);
        }
    }
    Ok(())
}
