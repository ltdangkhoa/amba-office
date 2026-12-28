//! A picture a person chooses for a document or a deck. The page gets its bytes, never its path.

use std::fs::File;
use std::io::Read;
use std::path::Path;

use amba_office::pptx::media::sniff;
use tauri::ipc::Response;
use tauri::{Runtime, WebviewWindow};

use crate::edits::{check_picture, MAX_PICTURE};
use crate::error::OfficeError;
use crate::{blocking, dialogs, App, Result};

/// The pictures that both a document and a deck take, by the end of their names.
pub const PICTURES: [&str; 4] = ["png", "jpg", "jpeg", "gif"];

/// The picture at `path`. No more than one byte over the limit is read of a larger file.
pub fn read(path: &Path) -> Result<Vec<u8>> {
    let failed = |e: std::io::Error| OfficeError::failed("read", e.to_string());
    let mut bytes = Vec::new();
    let file = File::open(path).map_err(failed)?;
    file.take(MAX_PICTURE as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(failed)?;
    check_picture(&bytes)?;
    match sniff(&bytes) {
        Some((kind, _)) if PICTURES.contains(&kind) => Ok(bytes),
        _ => Err(OfficeError::invalid(
            "not_a_picture",
            "the file is no PNG, JPEG or GIF picture",
        )),
    }
}

/// The bytes of the picture, not JSON; none when the person cancelled.
#[tauri::command(async, rename = "pick_picture")]
pub async fn pick_picture_command<R: Runtime>(
    app: App<'_>,
    window: WebviewWindow<R>,
) -> Result<Response> {
    let bytes = blocking(app, move |_| match dialogs::picture(&window)? {
        Some(path) => read(&path),
        None => Ok(Vec::new()),
    });
    bytes.await.map(Response::new)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store_tests::Folder;

    #[test]
    fn a_picture_is_read_by_what_it_holds_and_up_to_the_limit() {
        let dir = Folder::new();
        let file = |name: &str, bytes: &[u8]| {
            let path = dir.path().join(name);
            std::fs::write(&path, bytes).unwrap();
            path
        };
        let png = b"\x89PNG\r\n\x1a\nrest";
        assert_eq!(read(&file("a.png", png)).unwrap(), png);
        // The name does not matter.
        assert_eq!(read(&file("b.jpg", b"GIF89a")).unwrap(), b"GIF89a");
        let code = |path: &Path| read(path).unwrap_err().code;
        assert_eq!(code(&file("c.png", b"no picture")), "not_a_picture");
        assert_eq!(code(&file("d.png", b"")), "not_a_picture");
        assert_eq!(code(&file("e.png", b"BM a bitmap")), "not_a_picture");
        assert_eq!(code(&dir.path().join("none.png")), "read");
        let large = dir.path().join("large.png");
        let made = File::create(&large).unwrap();
        made.set_len(MAX_PICTURE as u64 + 100).unwrap();
        assert_eq!(code(&large), "picture_too_large");
    }
}
