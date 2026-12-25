//! List numbering (`numbering.xml`): abstract definitions with up to nine levels, numbering
//! instances (`w:num`) with start overrides, counters in document order, and the label text
//! (`%1.%2.` level text, legal style, decimal, letters, roman numerals, bullets).

use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

use crate::verifier::xml::El;

use super::props::{attr, child_val, num, on_off};

/// What follows a list label.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Suffix {
    /// A tab to the next stop (Word's default).
    #[default]
    Tab,
    Space,
    Nothing,
}

/// One level of a list definition.
#[derive(Clone, Debug, Default)]
pub(crate) struct Level {
    pub start: i64,
    pub fmt: String,
    pub text: String,
    pub suffix: Suffix,
    pub ppr: Option<El>,
    pub rpr: Option<El>,
    /// Restart after a level up to this 1-based level is used; `Some(0)` never restarts;
    /// `None` restarts after any higher level.
    pub restart: Option<u32>,
    pub legal: bool,
    /// The sign is a picture (`w:lvlPicBulletId`); the text may be empty then.
    pub picture: bool,
}

impl Level {
    fn of(e: &El) -> Level {
        Level {
            start: child_val(e, "start")
                .and_then(num)
                .map(|v| v as i64)
                .unwrap_or(0)
                .clamp(-1, 1_000_000),
            fmt: child_val(e, "numFmt").unwrap_or("decimal").to_string(),
            text: child_val(e, "lvlText").unwrap_or("").to_string(),
            suffix: match child_val(e, "suff") {
                Some("space") => Suffix::Space,
                Some("nothing") => Suffix::Nothing,
                _ => Suffix::Tab,
            },
            ppr: e.child("pPr").cloned(),
            rpr: e.child("rPr").cloned(),
            restart: child_val(e, "lvlRestart").and_then(|v| v.parse().ok()),
            legal: e.child("isLgl").is_some_and(on_off),
            picture: e.child("lvlPicBulletId").is_some(),
        }
    }
}

#[derive(Clone, Debug, Default)]
struct Instance {
    abstract_id: String,
    /// Level overrides: a whole level and/or a start value.
    levels: HashMap<u32, Level>,
    starts: HashMap<u32, i64>,
}

/// A list label for one paragraph.
#[derive(Clone, Debug)]
pub(crate) struct Label {
    pub text: String,
    pub suffix: Suffix,
    pub ppr: Option<El>,
    pub rpr: Option<El>,
    pub bullet: bool,
}

/// Numbering definitions plus the counters of one story (body, or a header/footer).
#[derive(Clone, Debug, Default)]
pub(crate) struct Numbering {
    abstracts: Arc<HashMap<String, [Option<Level>; 9]>>,
    instances: Arc<HashMap<String, Instance>>,
    /// Counters per abstract definition: instances of one definition continue each other
    /// unless an instance overrides a start value.
    counters: HashMap<String, [Option<i64>; 9]>,
    started: BTreeSet<String>,
}

impl Numbering {
    /// Reads `w:numbering` (may be absent).
    pub(crate) fn new(root: Option<&El>) -> Numbering {
        let mut n = Numbering::default();
        let Some(root) = root else { return n };
        for a in root.els().filter(|e| e.local() == "abstractNum") {
            let Some(id) = attr(a, "abstractNumId") else {
                continue;
            };
            let mut levels: [Option<Level>; 9] = Default::default();
            for l in a.els().filter(|l| l.local() == "lvl") {
                if let Some(i) = attr(l, "ilvl")
                    .and_then(|v| v.parse::<usize>().ok())
                    .filter(|i| *i < 9)
                {
                    levels[i] = Some(Level::of(l));
                }
            }
            Arc::make_mut(&mut n.abstracts).insert(id.to_string(), levels);
        }
        for e in root.els().filter(|e| e.local() == "num") {
            let (Some(id), Some(abs)) = (attr(e, "numId"), child_val(e, "abstractNumId")) else {
                continue;
            };
            let mut inst = Instance {
                abstract_id: abs.to_string(),
                ..Instance::default()
            };
            for o in e.els().filter(|o| o.local() == "lvlOverride") {
                let Some(i) = attr(o, "ilvl")
                    .and_then(|v| v.parse::<u32>().ok())
                    .filter(|i| *i < 9)
                else {
                    continue;
                };
                if let Some(s) = o
                    .child("startOverride")
                    .and_then(|s| attr(s, "val"))
                    .and_then(num)
                {
                    inst.starts.insert(i, s as i64);
                }
                if let Some(l) = o.child("lvl") {
                    inst.levels.insert(i, Level::of(l));
                }
            }
            Arc::make_mut(&mut n.instances).insert(id.to_string(), inst);
        }
        n
    }

    /// A copy with the same definitions and fresh counters (for another story).
    pub(crate) fn fresh(&self) -> Numbering {
        Numbering {
            abstracts: self.abstracts.clone(),
            instances: self.instances.clone(),
            ..Numbering::default()
        }
    }

    /// The level definition of `num_id` at `ilvl`, overrides applied.
    pub(crate) fn level(&self, num_id: &str, ilvl: u32) -> Option<&Level> {
        let inst = self.instances.get(num_id)?;
        if let Some(l) = inst.levels.get(&ilvl) {
            return Some(l);
        }
        self.abstracts
            .get(&inst.abstract_id)?
            .get(ilvl as usize)?
            .as_ref()
    }

    /// The first number of a level: the instance's start override, else the level's start.
    fn start_of(&self, num_id: &str, ilvl: u32) -> i64 {
        let over = self.instances.get(num_id).and_then(|i| i.starts.get(&ilvl));
        over.copied()
            .or_else(|| self.level(num_id, ilvl).map(|l| l.start))
            .unwrap_or(1)
    }

    /// Takes new list definitions from `w:numbering`; the counters stay.
    pub(crate) fn define(&mut self, root: &El) {
        let new = Numbering::new(Some(root));
        self.abstracts = new.abstracts;
        self.instances = new.instances;
    }

    /// The abstract definition list `num_id` counts with.
    pub(crate) fn definition(&self, num_id: &str) -> Option<&str> {
        self.instances.get(num_id).map(|i| i.abstract_id.as_str())
    }

    /// Whether list `num_id` has not begun yet and has a number of its own to begin a level with.
    pub(crate) fn waits(&self, num_id: &str) -> bool {
        let own = self.instances.get(num_id);
        !self.started.contains(num_id) && own.is_some_and(|i| !i.starts.is_empty())
    }

    /// Whether list `num_id` has not begun yet and will begin at its own number.
    pub(crate) fn begins_anew(&self, num_id: &str) -> bool {
        let own = self.instances.get(num_id);
        !self.started.contains(num_id) && own.is_some_and(|i| i.starts.contains_key(&0))
    }

    /// The number the next paragraph of list `num_id` at level `ilvl` gets; nothing is counted.
    pub(crate) fn peek(&self, num_id: &str, ilvl: u32) -> Option<i64> {
        self.level(num_id, ilvl)?;
        let inst = self.instances.get(num_id)?;
        let count = self.counters.get(&inst.abstract_id);
        let count = count.and_then(|c| c.get(ilvl as usize).copied().flatten());
        let begins = !self.started.contains(num_id) && inst.starts.keys().any(|l| *l <= ilvl);
        Some(match count {
            Some(v) if !begins => v.saturating_add(1),
            _ => self.start_of(num_id, ilvl),
        })
    }

    /// Advances the counters for a paragraph of list `num_id` at level `ilvl` and returns its
    /// label; `None` when the list or level is not defined (or numId is 0, "no list").
    pub(crate) fn next(&mut self, num_id: &str, ilvl: u32) -> Option<Label> {
        if num_id == "0" || ilvl > 8 {
            return None;
        }
        let level = self.level(num_id, ilvl)?.clone();
        let inst = self.instances.get(num_id)?.clone();
        let key = inst.abstract_id.clone();
        let mut counts = self.counters.get(&key).copied().unwrap_or([None; 9]);
        if self.started.insert(num_id.to_string()) {
            // An overridden level starts over: its next number (and, before any item of it, the
            // number its sub-levels show for it) is the override (`start_of`).
            for &l in inst.starts.keys() {
                for c in counts.iter_mut().skip(l as usize) {
                    *c = None;
                }
            }
        }
        let i = ilvl as usize;
        counts[i] = Some(match counts[i] {
            None => self.start_of(num_id, ilvl),
            Some(v) => v.saturating_add(1),
        });
        for (k, c) in counts.iter_mut().enumerate().skip(i + 1) {
            let restart = self.level(num_id, k as u32).and_then(|l| l.restart);
            let resets = match restart {
                Some(0) => false,
                Some(n) => (ilvl as usize) < n as usize,
                None => true,
            };
            if resets {
                *c = None;
            }
        }
        self.counters.insert(key, counts);

        let bullet = level.fmt == "bullet";
        let text = if bullet {
            level.text.clone()
        } else {
            let mut out = String::new();
            let mut chars = level.text.chars().peekable();
            while let Some(c) = chars.next() {
                if c == '%' {
                    if let Some(d) = chars
                        .peek()
                        .and_then(|d| d.to_digit(10))
                        .filter(|d| (1..=9).contains(d))
                    {
                        chars.next();
                        let k = d as usize - 1;
                        let value = counts[k].unwrap_or_else(|| self.start_of(num_id, k as u32));
                        let fmt = if level.legal && k != i {
                            "decimal".to_string()
                        } else if k == i {
                            level.fmt.clone()
                        } else {
                            self.level(num_id, k as u32)
                                .map(|l| l.fmt.clone())
                                .unwrap_or_else(|| "decimal".into())
                        };
                        out.push_str(&format_number(value, &fmt));
                        continue;
                    }
                }
                out.push(c);
            }
            out
        };
        Some(Label {
            text,
            suffix: level.suffix,
            ppr: level.ppr,
            rpr: level.rpr,
            bullet,
        })
    }
}

/// A counter value in a numbering format (`decimal`, `lowerLetter`, `upperRoman`, ...).
/// Formats without a rule here fall back to decimal.
pub(crate) fn format_number(n: i64, fmt: &str) -> String {
    match fmt {
        "none" | "bullet" => String::new(),
        "decimalZero" if (0..10).contains(&n) => format!("0{n}"),
        "lowerLetter" => letters(n, false),
        "upperLetter" => letters(n, true),
        "lowerRoman" => roman(n).to_lowercase(),
        "upperRoman" => roman(n),
        _ => super::number_formats::format(n, fmt).unwrap_or_else(|| n.to_string()),
    }
}

/// Word's letter numbering: a … z, then aa … zz, aaa ...
fn letters(n: i64, upper: bool) -> String {
    if n < 1 {
        return n.to_string();
    }
    let n = (n - 1) as usize;
    let c = (b'a' + (n % 26) as u8) as char;
    let c = if upper { c.to_ascii_uppercase() } else { c };
    std::iter::repeat_n(c, (n / 26 + 1).min(50)).collect()
}

fn roman(n: i64) -> String {
    if !(1..4000).contains(&n) {
        return n.to_string();
    }
    const TABLE: [(i64, &str); 13] = [
        (1000, "M"),
        (900, "CM"),
        (500, "D"),
        (400, "CD"),
        (100, "C"),
        (90, "XC"),
        (50, "L"),
        (40, "XL"),
        (10, "X"),
        (9, "IX"),
        (5, "V"),
        (4, "IV"),
        (1, "I"),
    ];
    let mut n = n;
    let mut s = String::new();
    for (v, r) in TABLE {
        while n >= v {
            s.push_str(r);
            n -= v;
        }
    }
    s
}

/// The Unicode character for a bullet written in a symbol font's private-use area (Symbol,
/// Wingdings), so it draws with an ordinary text face.
pub(crate) fn bullet_char(c: char) -> char {
    match c as u32 {
        0xF0B7 | 0x00B7 => '•',
        0xF0A7 | 0xF06E => '▪',
        0xF0A8 | 0xF071 | 0xF06F => '□',
        0xF0D8 => '➢',
        0xF076 => '❖',
        0xF0FC => '✓',
        0xF0E0 => '→',
        0xF02D => '-',
        0xF000..=0xF0FF => '•',
        _ => c,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats() {
        assert_eq!(format_number(4, "lowerRoman"), "iv");
        assert_eq!(format_number(14, "upperRoman"), "XIV");
        assert_eq!(format_number(2, "lowerLetter"), "b");
        assert_eq!(format_number(28, "upperLetter"), "BB");
        assert_eq!(format_number(7, "decimalZero"), "07");
        assert_eq!(format_number(7, "ordinalText"), "Seventh");
        assert_eq!(format_number(7, "hebrew2"), "7");
        assert_eq!(bullet_char('\u{F0B7}'), '•');
    }

    fn defs() -> Numbering {
        let xml = r#"<w:numbering xmlns:w="w"><w:abstractNum w:abstractNumId="0"><w:lvl w:ilvl="0"><w:start w:val="1"/><w:numFmt w:val="decimal"/><w:lvlText w:val="%1."/></w:lvl><w:lvl w:ilvl="1"><w:start w:val="1"/><w:numFmt w:val="lowerLetter"/><w:lvlText w:val="%1.%2"/></w:lvl><w:lvl w:ilvl="2"><w:start w:val="3"/><w:lvlRestart w:val="0"/><w:numFmt w:val="upperRoman"/><w:lvlText w:val="%3"/></w:lvl></w:abstractNum><w:num w:numId="1"><w:abstractNumId w:val="0"/></w:num><w:num w:numId="2"><w:abstractNumId w:val="0"/></w:num><w:num w:numId="3"><w:abstractNumId w:val="0"/><w:lvlOverride w:ilvl="0"><w:startOverride w:val="10"/></w:lvlOverride></w:num></w:numbering>"#;
        Numbering::new(Some(
            &crate::verifier::xml::parse(xml.as_bytes()).unwrap().root,
        ))
    }

    #[test]
    fn counters_restart_continue_and_override() {
        let mut n = defs();
        let mut next = |id: &str, l: u32| n.next(id, l).map(|l| l.text).unwrap_or_default();
        assert_eq!(next("1", 0), "1.");
        assert_eq!(next("1", 1), "1.a");
        assert_eq!(next("1", 1), "1.b");
        assert_eq!(next("1", 2), "III");
        assert_eq!(next("1", 0), "2.");
        // Level 1 restarts after level 0; level 2 never restarts (lvlRestart 0).
        assert_eq!(next("1", 1), "2.a");
        assert_eq!(next("1", 2), "IV");
        // Another instance of the same definition continues it...
        assert_eq!(next("2", 0), "3.");
        // ...unless it overrides the start.
        assert_eq!(next("3", 0), "10.");
        assert_eq!(next("3", 0), "11.");
        assert_eq!(next("0", 0), "");
        assert_eq!(next("9", 0), "");
    }

    #[test]
    fn an_overridden_list_begun_at_a_sub_level_shows_the_start_for_its_parent() {
        let mut n = defs();
        // Word shows 10.a, not 9.a, for a first item at level 1 of a list restarted at 10.
        assert_eq!(n.next("3", 1).map(|l| l.text).unwrap_or_default(), "10.a");
        assert_eq!(n.next("3", 0).map(|l| l.text).unwrap_or_default(), "10.");
    }
}
