//! Font classes: what a missing family is replaced with, by its name (class alias table and
//! name hints), by a loaded family whose name it contains, or by the class the document's font
//! table gives it.

/// Class aliases: common families with no bundled metric twin, mapped to a bundled family of
/// the same class (serif to Liberation Serif, sans-serif to Liberation Sans, monospace to
/// Liberation Mono; Cambria Math to Caladea, Cambria's twin), so a serif document whose font
/// is missing still draws serif instead of falling back to Noto Sans. The widths differ from
/// the original's, so line breaks come close to Office's but are not exact.
///
/// Unlike [`DEFAULT_ALIASES`](super::DEFAULT_ALIASES), a class alias applies only when the
/// requested family itself is not loaded: an installed Georgia or Tahoma is used as itself. A
/// family missing from this table is classified by its name ([`class_substitute`]) before the fallback families apply.
/// The Vietnamese legacy encodings (TCVN3 `.Vn…`, VNI `VNI-…`) are listed too; their text is
/// drawn as stored, as Word does when the font is missing.
pub const CLASS_ALIASES: &[(&str, &str)] = &[
    // Serif.
    ("Georgia", "Liberation Serif"),
    ("Garamond", "Liberation Serif"),
    ("Book Antiqua", "Liberation Serif"),
    ("Palatino Linotype", "Liberation Serif"),
    ("Palatino", "Liberation Serif"),
    ("Constantia", "Liberation Serif"),
    ("Century", "Liberation Serif"),
    ("Century Schoolbook", "Liberation Serif"),
    ("Bookman Old Style", "Liberation Serif"),
    ("Tms Rmn", "Liberation Serif"),
    ("MS Serif", "Liberation Serif"),
    ("Cambria Math", "Caladea"),
    (".VnTime", "Liberation Serif"),
    (".VnTimeH", "Liberation Serif"),
    ("VNI-Times", "Liberation Serif"),
    ("VNtimes new roman", "Liberation Serif"),
    // Sans-serif.
    ("Tahoma", "Liberation Sans"),
    ("Verdana", "Liberation Sans"),
    ("Segoe UI", "Liberation Sans"),
    ("Aptos", "Liberation Sans"),
    ("Aptos Display", "Liberation Sans"),
    ("Candara", "Liberation Sans"),
    ("Corbel", "Liberation Sans"),
    ("Trebuchet MS", "Liberation Sans"),
    ("Century Gothic", "Liberation Sans"),
    ("Arial Narrow", "Liberation Sans"),
    ("Helv", "Liberation Sans"),
    ("MS Sans Serif", "Liberation Sans"),
    (".VnArial", "Liberation Sans"),
    (".VnArialH", "Liberation Sans"),
    ("VNI-Helve", "Liberation Sans"),
    // Monospace.
    ("Consolas", "Liberation Mono"),
    ("Lucida Console", "Liberation Mono"),
    ("Cascadia Code", "Liberation Mono"),
    ("Cascadia Mono", "Liberation Mono"),
    ("Menlo", "Liberation Mono"),
    ("Monaco", "Liberation Mono"),
    (".VnCourier", "Liberation Mono"),
    ("VNI-Courier", "Liberation Mono"),
];

/// Name fragments of [`class_substitute`], per class (lower case).
const MONO_HINTS: &[&str] = &["courier", "consol", "typewriter", "menlo", "monaco"];
const SANS_HINTS: &[&str] = &[
    "arial",
    "helve",
    "sans",
    "gothic",
    "verdana",
    "tahoma",
    "segoe",
    "aptos",
    "trebuchet",
    "grotesk",
];
const SERIF_HINTS: &[&str] = &[
    "time",
    "roman",
    "serif",
    "garamond",
    "georgia",
    "palatino",
    "antiqua",
    "bookman",
    "century",
    "baskerville",
    "caslon",
    "didot",
    "bodoni",
    "mincho",
];

/// The class substitute of a family missing from [`CLASS_ALIASES`], guessed from its name:
/// Liberation Mono for monospace names (`Courier`, `Consol…`, `…Typewriter`, a word ending in
/// `mono`), Liberation Sans for sans-serif ones (`Arial`, `Helve…`, `Sans`, `Gothic`, …),
/// Liberation Serif for serif ones (`Time…`, `Roman`, `Serif`, `Garamond`, `Antiqua`, …),
/// checked in that order, so "Microsoft Sans Serif" is sans and "Lucida Sans Typewriter" mono.
/// The Vietnamese legacy prefixes `.Vn`, `VNI-` and `VN` are skipped (".VnTimeH" reads as
/// "TimeH"). `None` when the name says nothing; the fallback families then apply.
pub fn class_substitute(family: &str) -> Option<&'static str> {
    let lower = family.trim().to_lowercase();
    let name = [".vn", "vni-", "vni ", "vn"]
        .iter()
        .find_map(|p| lower.strip_prefix(p))
        .filter(|rest| rest.starts_with(|c: char| c.is_ascii_alphabetic()))
        .unwrap_or(&lower);
    let has = |keys: &[&str]| keys.iter().any(|k| name.contains(k));
    let mono_word = name
        .split(|c: char| !c.is_alphanumeric())
        .any(|w| w.ends_with("mono") || w == "monospace");
    if mono_word || has(MONO_HINTS) {
        Some("Liberation Mono")
    } else if has(SANS_HINTS) {
        Some("Liberation Sans")
    } else if has(SERIF_HINTS) {
        Some("Liberation Serif")
    } else {
        None
    }
}

/// Words that never name a family on their own (vendor tags, styles, scripts).
const GENERIC_WORDS: &[&str] = &[
    "sans",
    "serif",
    "mono",
    "std",
    "pro",
    "ms",
    "mt",
    "bt",
    "ps",
    "lt",
    "new",
    "regular",
    "normal",
    "light",
    "bold",
    "book",
    "medium",
    "condensed",
    "narrow",
    "italic",
    "unicode",
    "cyr",
    "ce",
    "greek",
    "tur",
    "baltic",
    "display",
    "text",
];

/// A shorter family whose name the requested one contains, for which `known` holds: the
/// trailing words first (a vendor prefix: "Bitstream Charter" is Charter), then the leading
/// words (a vendor or script suffix: "Gill Sans MT" is Gill Sans), longest first. A one-word
/// candidate needs four letters, and generic words ("Sans", "MT", "Cyr", …) never match alone.
pub(crate) fn partial_family(family: &str, known: impl Fn(&str) -> bool) -> Option<String> {
    let words: Vec<&str> = family.split_whitespace().collect();
    let n = words.len();
    let generic = |w: &[&str]| {
        w.iter()
            .all(|w| GENERIC_WORDS.contains(&w.to_lowercase().as_str()))
            || (w.len() == 1 && w[0].chars().count() < 4)
    };
    for k in (1..n).rev() {
        for w in [&words[n - k..], &words[..k]] {
            let candidate = w.join(" ");
            if !generic(w) && known(&candidate) {
                return Some(candidate);
            }
        }
    }
    None
}

/// The bundled family of the class a font table entry (`w:font` in `fontTable.xml`) gives a
/// font: Liberation Mono for a fixed pitch or the `modern` family, Liberation Serif for
/// `roman`, Liberation Sans for `swiss`. With no family (`auto`), the panose decides: a Latin
/// text face (kind 2) is monospace by its proportion (9), sans-serif by its serif style
/// (11 to 15), else serif. `None` for script and decorative faces, or when nothing is known.
pub fn table_class(family: &str, pitch: &str, panose: Option<&str>) -> Option<&'static str> {
    if pitch == "fixed" || family == "modern" {
        return Some("Liberation Mono");
    }
    match family {
        "roman" => return Some("Liberation Serif"),
        "swiss" => return Some("Liberation Sans"),
        "script" | "decorative" => return None,
        _ => {}
    }
    let p = panose?;
    let byte = |i: usize| {
        p.get(2 * i..2 * i + 2)
            .and_then(|h| u8::from_str_radix(h, 16).ok())
    };
    if byte(0)? != 2 {
        return None;
    }
    Some(match (byte(1)?, byte(3)?) {
        (_, 9) => "Liberation Mono",
        (11..=15, _) => "Liberation Sans",
        (2..=10, _) => "Liberation Serif",
        _ => return None,
    })
}
