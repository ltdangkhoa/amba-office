//! Paths of Windows that lead to another computer or to a device, told by their text alone.
//!
//! Windows signs the person in to the server of `\\server\share` as soon as anything asks for such a
//! path, which gives a server of somebody else a proof of the password to work on. So a path from the
//! page is looked at before the disk is asked about it.

/// Where a path leads.
#[derive(Debug, PartialEq, Eq)]
enum Place {
    /// A drive of this computer, or a path without any.
    Here,
    /// A share, as `server\share` in lower case.
    Share(String),
    /// A device, or a form in which a network can hide.
    Device,
}

fn place(path: &str) -> Place {
    // Windows takes both slashes, also mixed.
    let path = path.replace('/', r"\").to_lowercase();
    // What the system itself makes of a path.
    if path.starts_with(r"\??\") {
        return Place::Device;
    }
    let Some(rest) = path.strip_prefix(r"\\") else {
        return Place::Here;
    };
    let share = |rest: &str| {
        let mut names = rest.split('\\');
        match (names.next(), names.next()) {
            (Some(server), Some(share)) if ![server, share].contains(&"") => {
                Place::Share(format!(r"{server}\{share}"))
            }
            _ => Place::Device,
        }
    };
    if let Some(long) = rest.strip_prefix(r"?\") {
        // With `/` in it Windows follows `..`, out of the drive too.
        if long.split('\\').any(|name| name == "..") {
            return Place::Device;
        }
        if let Some(rest) = long.strip_prefix(r"unc\") {
            return share(rest);
        }
        let mut start = long.chars();
        let drive = start.next().is_some_and(|c| c.is_ascii_alphabetic());
        return match (start.next(), start.next()) {
            (Some(':'), None | Some('\\')) if drive => Place::Here,
            _ => Place::Device,
        };
    }
    match rest.split('\\').next() {
        Some("." | "?") => Place::Device,
        _ => share(rest),
    }
}

/// The shares that the allowed `folders` are on.
pub fn shares<'a>(folders: impl IntoIterator<Item = &'a std::path::Path>) -> Vec<String> {
    let share = |folder: &std::path::Path| match place(&folder.to_string_lossy()) {
        Place::Share(share) => Some(share),
        _ => None,
    };
    folders.into_iter().filter_map(share).collect()
}

/// Whether the disk may be asked about `path`, which the page sent, on Windows: it is on a drive, or on
/// one of the `shares`.
pub fn may_ask(path: &str, shares: &[String]) -> bool {
    match place(path) {
        Place::Here => true,
        Place::Share(share) => shares.contains(&share),
        Place::Device => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn a_path_to_another_computer_or_a_device_is_not_asked_about() {
        for path in [
            r"\\server\share\a.xlsx",
            "//server/share/a.xlsx",
            r"\/server\share/a.xlsx",
            r"/\server/share",
            r"\\server@SSL\DavWWWRoot\a.xlsx",
            r"\\127.0.0.1\c$\a.xlsx",
            r"\\server\pipe\x",
            r"\\server",
            r"\\server\",
            r"\\\server\share",
            r"\\",
            r"\\?\UNC\server\share\a.xlsx",
            r"\\?\unc\server\share\a.xlsx",
            "//?/UNC/server/share/a.xlsx",
            r"\\?\UNC\server",
            r"\\.\UNC\server\share\a.xlsx",
            "//./UNC/server/share/a.xlsx",
            r"\\.\C:\a.xlsx",
            r"\\.\pipe\x",
            r"\\.",
            r"\\?",
            r"\\?\",
            r"\\?\GLOBALROOT\Device\Mup\server\share\a.xlsx",
            r"\\?\C:a.xlsx",
            "//?/C:/../UNC/server/share/a.xlsx",
            r"\??\UNC\server\share\a.xlsx",
            "/??/UNC/server/share/a.xlsx",
        ] {
            assert!(!may_ask(path, &[]), "{path}");
        }
    }

    #[test]
    fn a_path_on_a_drive_is_asked_about() {
        for path in [
            r"C:\Users\kim\a.xlsx",
            "c:/Users/kim/a.xlsx",
            r"C:\Users\..\kim\a.xlsx",
            r"\\?\C:\Users\kim\a.xlsx",
            r"\\?\d:",
            r"\Users\a.xlsx",
            "/home/kim/a.xlsx",
            "a.xlsx",
            "",
        ] {
            assert!(may_ask(path, &[]), "{path}");
        }
    }

    #[test]
    fn a_share_is_open_when_an_allowed_folder_is_on_it() {
        let folders = [r"C:\mine", r"\\Server\Team\plans", "//?/UNC/other/docs"];
        let shares = shares(folders.map(Path::new));
        assert_eq!(shares, [r"server\team", r"other\docs"]);
        for path in [
            r"\\server\team\plans\a.xlsx",
            "//SERVER/Team/a.xlsx",
            r"\\?\UNC\server\TEAM\plans\a.xlsx",
            r"\\other\docs",
            r"C:\mine\a.xlsx",
        ] {
            assert!(may_ask(path, &shares), "{path}");
        }
        for path in [
            r"\\server\team2\a.xlsx",
            r"\\server.evil.example\team\a.xlsx",
            r"\\server\docs\a.xlsx",
            r"\\server \team\a.xlsx",
            r"\\server\\team\a.xlsx",
            "//?/UNC/server/team/../../evil/share/a.xlsx",
            r"\\.\UNC\server\team\a.xlsx",
        ] {
            assert!(!may_ask(path, &shares), "{path}");
        }
    }
}
