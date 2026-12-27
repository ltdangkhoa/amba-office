//! Links that lead out of the app. They open in the person's own browser or mail program, never
//! in the window, and only when the address is of a kind that cannot start a program or open a
//! file.

use tauri::Url;

use crate::error::OfficeError;
use crate::Result;

/// The kinds of address that open.
const SCHEMES: [&str; 3] = ["http", "https", "mailto"];

/// `address` as it is handed on, when it is of one of the [`SCHEMES`].
pub fn checked(address: &str) -> Result<Url> {
    let refused = || OfficeError::invalid("link_address", "only http, https and mailto links open");
    let url = Url::parse(address.trim()).map_err(|_| refused())?;
    if SCHEMES.contains(&url.scheme()) {
        Ok(url)
    } else {
        Err(refused())
    }
}

/// Opens a link of a file in the program the system has for it.
#[tauri::command(async, rename = "open_link")]
pub fn open_link_command(address: String) -> Result<()> {
    let url = checked(&address)?;
    #[cfg(all(debug_assertions, feature = "qa"))]
    if crate::qa::opened(&url) {
        return Ok(());
    }
    tauri_plugin_opener::open_url(url.as_str(), None::<&str>)
        .map_err(|e| OfficeError::failed("open_link", e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::Kind;

    #[test]
    fn web_and_mail_addresses_open() {
        for (address, handed) in [
            ("https://example.com/a?b=c#d", "https://example.com/a?b=c#d"),
            (" HTTP://Example.com ", "http://example.com/"),
            (
                "mailto:a@example.com?subject=x",
                "mailto:a@example.com?subject=x",
            ),
        ] {
            assert_eq!(checked(address).unwrap().as_str(), handed);
        }
    }

    #[test]
    fn every_other_address_is_refused() {
        for address in [
            "",
            "example.com",
            "Sheet2!A1",
            "/etc/hosts",
            "-a Calculator",
            "file:///etc/hosts",
            "FILE:///etc/hosts",
            "java\nscript:alert(1)",
            "javascript:alert(1)",
            "data:text/html,x",
            "ftp://example.com/a",
            "smb://example.com/a",
            "tauri://localhost/",
            "x-other-app://run",
            "https://",
        ] {
            let e = checked(address).unwrap_err();
            assert_eq!(
                (e.kind, e.code.as_str()),
                (Kind::Invalid, "link_address"),
                "{address}"
            );
        }
    }
}
