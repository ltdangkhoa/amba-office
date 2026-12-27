//! How the person of this computer writes numbers and dates: the region of the system, which is a
//! setting of its own beside the language. Each system is asked by a program it comes with.

use amba_office::numfmt::{DateOrder, Locale, NumberLocale};

/// The signs of the system's region, asked anew each time, so not on the main thread; `None` when it does not say them, and then those of US English
/// count.
pub fn system_numbers() -> Option<NumberLocale> {
    signs(&answer()?)
}

/// US English with the signs of the system's region.
pub(crate) fn system_locale() -> Locale {
    with_signs(system_numbers())
}

fn with_signs(numbers: Option<NumberLocale>) -> Locale {
    numbers.map_or(Locale::EnUs, |n| Locale::EnUs.with_numbers(n))
}

/// What a program of the system prints.
fn ask(program: &str, args: &[&str]) -> Option<String> {
    let mut command = std::process::Command::new(program);
    command.args(args);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW: the program is one for a console.
        command.creation_flags(0x0800_0000);
    }
    let out = command.output().ok().filter(|o| o.status.success())?;
    Some(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// The decimal sign, the sign between thousands and the short date, a line each.
#[cfg(target_os = "macos")]
fn answer() -> Option<String> {
    // The web view knows the language only: for English in Viet Nam it says `1,234.5`.
    const ASK: &str = r#"
        ObjC.import("Foundation");
        const place = $.NSLocale.currentLocale;
        const date = $.NSDateFormatter.alloc.init;
        date.dateStyle = $.NSDateFormatterShortStyle;
        date.timeStyle = $.NSDateFormatterNoStyle;
        [place.decimalSeparator.js, place.groupingSeparator.js, date.dateFormat.js].join("\n")
    "#;
    ask("/usr/bin/osascript", &["-l", "JavaScript", "-e", ASK])
}

#[cfg(windows)]
fn answer() -> Option<String> {
    let key = r"HKCU\Control Panel\International";
    let value = |name| registry_value(&ask("reg", &["query", key, "/v", name])?, name);
    // The console has no letter for a space that does not break, or for a narrow one.
    let group = value("sThousand").unwrap_or_default();
    let group = group.replace(['?', '\u{FFFD}'], "\u{A0}");
    Some([value("sDecimal")?, group, value("sShortDate")?].join("\n"))
}

#[cfg(not(any(target_os = "macos", windows)))]
fn answer() -> Option<String> {
    let set = |name| std::env::var(name).ok().filter(|v| !v.is_empty());
    let place = set("LC_ALL")
        .or_else(|| set("LC_NUMERIC"))
        .or_else(|| set("LANG"))?;
    // No place at all.
    if ["C", "POSIX"].contains(&place.split('.').next()?) {
        return None;
    }
    ask("locale", &["decimal_point", "thousands_sep", "d_fmt"])
}

/// The value in `    sDecimal    REG_SZ    ,`, which may be a space or nothing.
#[cfg(any(windows, test))]
fn registry_value(printed: &str, name: &str) -> Option<String> {
    let line = printed.lines().find(|l| l.trim_start().starts_with(name))?;
    let (_, value) = line.split_once("REG_SZ")?;
    Some(value.strip_prefix("    ").unwrap_or("").to_string())
}

/// The signs in an [`answer`].
fn signs(answer: &str) -> Option<NumberLocale> {
    // Not `trim`, for which the space between thousands is one.
    let mut lines = answer.split('\n').map(|l| l.trim_end_matches('\r'));
    let (decimal, group, date) = (lines.next()?, lines.next()?, lines.next()?);
    if decimal.is_empty() {
        return None;
    }
    let (order, sep) = short_date(date).unwrap_or((DateOrder::Mdy, '/'));
    Some(NumberLocale::from_signs(
        decimal,
        group,
        order,
        &sep.to_string(),
    ))
}

/// Order and separator of a short date: `d/M/yy`, `y-MM-dd`, or `%d.%m.%Y` as `strftime` has it.
fn short_date(pattern: &str) -> Option<(DateOrder, char)> {
    let pattern = pattern
        .replace("%D", "%m/%d/%y")
        .replace("%F", "%Y-%m-%d")
        .replace("%-", "")
        .replace("%e", "d")
        .replace('%', "")
        .to_lowercase();
    let mut parts: Vec<char> = Vec::new();
    for c in pattern.chars().filter(|c| matches!(c, 'd' | 'm' | 'y')) {
        if !parts.contains(&c) {
            parts.push(c);
        }
    }
    let order = match parts[..] {
        ['d', 'm', 'y'] => DateOrder::Dmy,
        ['m', 'd', 'y'] => DateOrder::Mdy,
        ['y', 'm', 'd'] => DateOrder::Ymd,
        _ => return None,
    };
    let sep = pattern.chars().find(|c| matches!(c, '/' | '-' | '.'));
    Some((order, sep.unwrap_or('/')))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(answer: &str) -> Option<(char, Option<char>, &'static str)> {
        signs(answer).map(|n| (n.decimal(), n.group(), n.short_date()))
    }

    #[test]
    fn the_signs_of_a_region_are_read_from_what_the_system_prints() {
        assert_eq!(read(".\n,\nM/d/yy\n"), Some(('.', Some(','), "m/d/yyyy")));
        assert_eq!(read(",\n.\nd/M/yy\n"), Some((',', Some('.'), "dd/mm/yyyy")));
        assert_eq!(
            read(".\n\u{2019}\ndd.MM.yy\n"),
            Some(('.', Some('\u{2019}'), "dd.mm.yyyy"))
        );
        assert_eq!(
            read(",\n\u{a0}\ny-MM-dd\n"),
            Some((',', Some('\u{a0}'), "yyyy-mm-dd"))
        );
        assert_eq!(
            read(",\r\n \r\ndd/MM/yyyy\r\n"),
            Some((',', Some(' '), "dd/mm/yyyy"))
        );
        // Linux, and a region that does not group.
        assert_eq!(read(",\n\n%d.%m.%Y\n"), Some((',', None, "dd.mm.yyyy")));
        assert_eq!(read(".\n,\n%D\n"), Some(('.', Some(','), "m/d/yyyy")));
        assert_eq!(read(""), None);
        assert_eq!(read("\n\n\n"), None);
    }

    #[test]
    fn a_computer_that_says_no_signs_has_those_of_us_english() {
        assert_eq!(with_signs(None), Locale::EnUs);
        let own = with_signs(signs(",\n.\ndd/MM/yyyy\n"));
        assert_eq!((own.decimal(), own.tag()), (',', "en-US"));
    }

    #[test]
    fn a_registry_value_can_be_a_space() {
        let printed = |v: &str| {
            format!("\r\nHKEY_CURRENT_USER\\Control Panel\\International\r\n    sThousand    REG_SZ    {v}\r\n\r\n")
        };
        assert_eq!(
            registry_value(&printed("."), "sThousand").as_deref(),
            Some(".")
        );
        assert_eq!(
            registry_value(&printed("\u{a0}"), "sThousand").as_deref(),
            Some("\u{a0}")
        );
        assert_eq!(
            registry_value(&printed(" "), "sThousand").as_deref(),
            Some(" ")
        );
        assert_eq!(
            registry_value(&printed(""), "sThousand").as_deref(),
            Some("")
        );
        assert_eq!(registry_value("", "sThousand"), None);
    }

    /// This computer says something, whatever it is.
    #[cfg(any(target_os = "macos", windows))]
    #[test]
    fn this_computer_says_its_signs() {
        assert!(system_numbers().is_some());
    }
}
