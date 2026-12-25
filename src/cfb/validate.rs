//! A strict structural check of a compound file.

use std::cmp::Ordering;

use super::dir::{name_cmp, RED, TYPE_ROOT, TYPE_STORAGE, TYPE_STREAM};
use super::read::Compound;
use super::{
    u16_at, u32_at, Kind, Limits, DIFAT_SECTOR, END_OF_CHAIN, FAT_SECTOR, FREE, MAX_REGULAR,
};

/// How serious a [`Issue`] is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    /// The file is damaged or ambiguous; readers may disagree on its content.
    Error,
    /// The file is readable, but a strict reader may refuse it (for example a directory out
    /// of name order, which Excel and Word write).
    Warning,
}

/// One problem found by [`validate`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Issue {
    /// Error or warning.
    pub severity: Severity,
    /// A stable short key, such as `cross_link`, `cycle`, `dir_order`.
    pub code: &'static str,
    /// What is wrong, in English.
    pub message: String,
}

/// Every problem [`validate`] found. An empty report means a strict reader will accept the file.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ValidationReport {
    /// The problems, in the order they were found.
    pub issues: Vec<Issue>,
}

impl ValidationReport {
    /// No errors (warnings are allowed).
    pub fn ok(&self) -> bool {
        !self.issues.iter().any(|i| i.severity == Severity::Error)
    }

    /// No errors and no warnings.
    pub fn is_clean(&self) -> bool {
        self.issues.is_empty()
    }

    /// Whether an issue with this code was found.
    pub fn has(&self, code: &str) -> bool {
        self.issues.iter().any(|i| i.code == code)
    }

    fn push(&mut self, severity: Severity, code: &'static str, message: String) {
        self.issues.push(Issue {
            severity,
            code,
            message,
        });
    }
}

/// Checks the FAT chains (no cross-links, cycles or unterminated chains), stream sizes
/// against their chains, the mini stream, the directory tree (links, name order, colors) and
/// the sector counts of the header. Never panics, whatever the input.
pub fn validate(bytes: &[u8]) -> ValidationReport {
    let mut r = ValidationReport::default();
    let c = match Compound::open(bytes, &Limits::default()) {
        Ok(c) => c,
        Err(e) => {
            r.push(Severity::Error, "open", e.to_string());
            return r;
        }
    };
    header(&c, bytes, &mut r);
    chains(&c, &mut r);
    mini(&c, &mut r);
    tree(&c, &mut r);
    for e in c.entries().filter(|e| e.kind == Kind::Stream) {
        let _ = c.stream(&e.path);
    }
    for what in c.repairs() {
        r.push(
            Severity::Error,
            "repaired",
            format!("read leniently: {what}"),
        );
    }
    r
}

fn header(c: &Compound<'_>, bytes: &[u8], r: &mut ValidationReport) {
    if u16_at(bytes, 0x1C) != 0xFFFE {
        r.push(
            Severity::Error,
            "byte_order",
            "byte order mark is not 0xFFFE".into(),
        );
    }
    let major = u16_at(bytes, 0x1A);
    let expected = match major {
        3 => 9,
        4 => 12,
        _ => 0,
    };
    if c.shift != expected {
        r.push(
            Severity::Warning,
            "version",
            format!("major version {major} with sector shift {}", c.shift),
        );
    }
    let declared = u32_at(bytes, 0x2C) as usize;
    if declared != c.fat_sectors.len() {
        r.push(
            Severity::Error,
            "fat_count",
            format!(
                "header says {declared} FAT sectors, found {}",
                c.fat_sectors.len()
            ),
        );
    }
    let declared = u32_at(bytes, 0x48) as usize;
    if declared != c.difat_sectors.len() {
        r.push(
            Severity::Error,
            "difat_count",
            format!(
                "header says {declared} DIFAT sectors, found {}",
                c.difat_sectors.len()
            ),
        );
    }
    let minifat = u32_at(bytes, 0x40) as usize;
    let per = (1usize << c.shift) / 4;
    if c.mini_fat.len() != minifat * per {
        r.push(
            Severity::Error,
            "minifat_count",
            "mini FAT sector count".into(),
        );
    }
}

/// Who has each sector, by the place in a list of names, which are long for a stream.
struct Owners {
    names: Vec<String>,
    of: Vec<Option<u32>>,
}

/// Marks every sector of a chain in `owner`, reporting cross-links, cycles and bad ends.
/// Returns the number of sectors in the chain.
fn claim(
    c: &Compound<'_>,
    owner: &mut Owners,
    start: u32,
    who: &str,
    r: &mut ValidationReport,
) -> usize {
    let Owners { names, of } = owner;
    let me = names.len() as u32;
    names.push(who.to_string());
    let mut n = 0;
    let mut s = start;
    while s < MAX_REGULAR {
        let Some(slot) = of.get_mut(s as usize) else {
            r.push(
                Severity::Error,
                "sector_range",
                format!("{who}: sector {s} is outside the file"),
            );
            return n;
        };
        if let Some(other) = *slot {
            let (code, msg) = if other == me {
                ("cycle", format!("{who}: chain loops at sector {s}"))
            } else {
                let other = &names[other as usize];
                ("cross_link", format!("{who} and {other} share sector {s}"))
            };
            r.push(Severity::Error, code, msg);
            return n;
        }
        *slot = Some(me);
        n += 1;
        s = c.fat.get(s as usize).copied().unwrap_or(FREE);
    }
    if s != END_OF_CHAIN && n > 0 {
        r.push(
            Severity::Error,
            "chain_end",
            format!("{who}: chain does not end with ENDOFCHAIN"),
        );
    }
    n
}

fn chains(c: &Compound<'_>, r: &mut ValidationReport) {
    let mut owner = Owners {
        names: vec!["FAT".into(), "DIFAT".into()],
        of: vec![None; c.sectors],
    };
    for (me, (name, ids)) in (0..).zip([("FAT", &c.fat_sectors), ("DIFAT", &c.difat_sectors)]) {
        for &s in ids {
            if let Some(slot) = owner.of.get_mut(s as usize) {
                if slot.replace(me).is_some() {
                    r.push(
                        Severity::Error,
                        "cross_link",
                        format!("{name} sector {s} is used twice"),
                    );
                }
            }
            let want = if name == "FAT" {
                FAT_SECTOR
            } else {
                DIFAT_SECTOR
            };
            if c.fat.get(s as usize).copied() != Some(want) {
                r.push(
                    Severity::Error,
                    "fat_marker",
                    format!("{name} sector {s} is not marked in the FAT"),
                );
            }
        }
    }
    let sector = 1u64 << c.shift;
    claim(c, &mut owner, u32_at(c.data, 0x30), "directory", r);
    claim(c, &mut owner, u32_at(c.data, 0x3C), "mini FAT", r);
    if let Some(root) = c.dir.first() {
        let n = claim(c, &mut owner, root.start, "mini stream", r);
        if (n as u64) < root.size.div_ceil(sector) {
            r.push(
                Severity::Error,
                "stream_size",
                "root mini stream is shorter than its size".into(),
            );
        }
    }
    for (di, e) in &c.listing {
        let Some(raw) = c.dir.get(*di) else { continue };
        if e.kind != Kind::Stream || raw.size == 0 || raw.size < c.cutoff {
            continue;
        }
        let n = claim(c, &mut owner, raw.start, &e.path, r);
        let need = raw.size.div_ceil(sector);
        match (n as u64).cmp(&need) {
            Ordering::Less => r.push(
                Severity::Error,
                "stream_size",
                format!(
                    "{}: chain of {n} sectors is shorter than size {}",
                    e.path, raw.size
                ),
            ),
            Ordering::Greater => r.push(
                Severity::Warning,
                "stream_slack",
                format!("{}: chain is longer than its size", e.path),
            ),
            Ordering::Equal => {}
        }
    }
    // Sectors the FAT marks as in use that no chain claimed.
    for (s, w) in c.fat.iter().enumerate().take(c.sectors) {
        let claimed = owner.of.get(s).is_some_and(Option::is_some);
        if *w != FREE && !claimed {
            r.push(
                Severity::Warning,
                "orphan_sector",
                format!("sector {s} is allocated but unused"),
            );
            break;
        }
    }
}

fn mini(c: &Compound<'_>, r: &mut ValidationReport) {
    let unit = 1u64 << c.mini_shift;
    let mut taken = vec![false; c.mini_fat.len()];
    for (di, e) in &c.listing {
        let Some(raw) = c.dir.get(*di) else { continue };
        if e.kind != Kind::Stream || raw.size == 0 || raw.size >= c.cutoff {
            continue;
        }
        let (mut s, mut n) = (raw.start, 0u64);
        while s < MAX_REGULAR {
            let Some(slot) = taken.get_mut(s as usize) else {
                r.push(
                    Severity::Error,
                    "mini_range",
                    format!("{}: mini sector {s} is outside the mini FAT", e.path),
                );
                break;
            };
            if std::mem::replace(slot, true) {
                r.push(
                    Severity::Error,
                    "cross_link",
                    format!("{}: mini sector {s} is shared or loops", e.path),
                );
                break;
            }
            if (s as u64 + 1) * unit > c.mini_stream.len() as u64 {
                r.push(
                    Severity::Error,
                    "mini_range",
                    format!("{}: mini sector {s} is past the mini stream", e.path),
                );
                break;
            }
            n += 1;
            s = c.mini_fat.get(s as usize).copied().unwrap_or(FREE);
        }
        if n < raw.size.div_ceil(unit) && s != END_OF_CHAIN {
            r.push(
                Severity::Error,
                "stream_size",
                format!("{}: mini chain is shorter than size {}", e.path, raw.size),
            );
        }
    }
}

fn tree(c: &Compound<'_>, r: &mut ValidationReport) {
    let total = c.dir.len();
    let mut seen = vec![false; total];
    if let Some(s) = seen.first_mut() {
        *s = true;
    }
    if c.dir.first().map(|e| e.kind) != Some(TYPE_ROOT) {
        r.push(
            Severity::Error,
            "root",
            "first directory entry is not the root".into(),
        );
    }
    let mut subtrees = vec![c.dir.first().map(|e| e.child).unwrap_or(FREE)];
    while let Some(first) = subtrees.pop() {
        let mut stack: Vec<usize> = Vec::new();
        let mut cur = first;
        let mut prev: Option<usize> = None;
        loop {
            while (cur as usize) < total {
                let i = cur as usize;
                if std::mem::replace(&mut seen[i], true) {
                    r.push(
                        Severity::Error,
                        "dir_cycle",
                        format!("directory entry {i} is reached twice"),
                    );
                    break;
                }
                stack.push(i);
                cur = c.dir[i].left;
            }
            if cur != FREE && (cur as usize) >= total {
                r.push(
                    Severity::Error,
                    "dir_link",
                    format!("directory link {cur} is outside the directory"),
                );
            }
            let Some(i) = stack.pop() else { break };
            let e = &c.dir[i];
            if let Some(p) = prev {
                match name_cmp(&c.dir[p].name, &e.name) {
                    Ordering::Equal => r.push(
                        Severity::Error,
                        "dir_duplicate",
                        format!("two entries named {:?} in one storage", e.name_string()),
                    ),
                    Ordering::Greater => r.push(
                        Severity::Warning,
                        "dir_order",
                        format!("{:?} is out of name order", e.name_string()),
                    ),
                    Ordering::Less => {}
                }
            }
            prev = Some(i);
            if e.kind != TYPE_STORAGE && e.kind != TYPE_STREAM {
                r.push(
                    Severity::Warning,
                    "dir_kind",
                    format!("entry {i} has type {}", e.kind),
                );
            }
            if e.kind == TYPE_STORAGE {
                subtrees.push(e.child);
            }
            if e.color == RED {
                for k in [e.left, e.right] {
                    if c.dir.get(k as usize).is_some_and(|k| k.color == RED) {
                        r.push(
                            Severity::Warning,
                            "dir_color",
                            format!("red entry {i} has a red child"),
                        );
                    }
                }
            }
            cur = e.right;
            if cur != FREE && (cur as usize) >= total {
                r.push(
                    Severity::Error,
                    "dir_link",
                    format!("directory link {cur} is outside the directory"),
                );
                cur = FREE;
            }
        }
    }
    let orphans = c
        .dir
        .iter()
        .enumerate()
        .filter(|(i, e)| e.kind != 0 && !seen[*i])
        .count();
    if orphans > 0 {
        r.push(
            Severity::Warning,
            "dir_orphan",
            format!("{orphans} directory entries are not in the tree"),
        );
    }
}
