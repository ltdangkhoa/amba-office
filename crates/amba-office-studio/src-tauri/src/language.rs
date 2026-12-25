//! The language of the system, for the first start.

#[cfg(target_os = "macos")]
pub(crate) fn system_language() -> Option<String> {
    // The web view of an app without a bundle says English whatever the person chose.
    let out = std::process::Command::new("/usr/bin/defaults")
        .args(["read", "-g", "AppleLanguages"])
        .output()
        .ok()?;
    let list = String::from_utf8(out.stdout).ok()?;
    first_language(&list)
}

/// The first entry of a printed list: `(\n    "vi-VN",\n    en\n)`.
#[cfg(any(target_os = "macos", test))]
pub(crate) fn first_language(list: &str) -> Option<String> {
    let clean = |l: &str| {
        l.trim_matches(|c: char| !c.is_ascii_alphanumeric())
            .to_string()
    };
    list.lines().map(clean).find(|l| !l.is_empty())
}

#[cfg(not(target_os = "macos"))]
pub(crate) fn system_language() -> Option<String> {
    let set = |name| std::env::var(name).ok().filter(|v| !v.is_empty());
    let text = set("LC_ALL")
        .or_else(|| set("LC_MESSAGES"))
        .or_else(|| set("LANG"))?;
    let tag = text.split(['.', '@']).next()?.replace('_', "-");
    (tag != "C" && tag != "POSIX").then_some(tag)
}
