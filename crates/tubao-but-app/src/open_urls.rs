//! The `file://` URLs the system hands the app (a document opened from Finder).

use std::path::PathBuf;

/// The path a `file:` URL names, or `None` for another scheme, another machine, a broken `%` escape
/// or a NUL byte. Escapes are decoded to bytes, so a name keeps its exact spelling on disk (NFD too).
pub fn file_url_path(url: &str) -> Option<PathBuf> {
    let (scheme, rest) = url.split_once("://")?;
    if !scheme.eq_ignore_ascii_case("file") {
        return None;
    }
    let (host, path) = rest.split_at(rest.find('/')?);
    if !host.is_empty() && !host.eq_ignore_ascii_case("localhost") {
        return None;
    }
    // A literal `?` or `#` in a name arrives escaped; a bare one starts a query or a fragment.
    let path = path.split(['?', '#']).next()?;
    path_of(decode(path)?)
}

fn decode(text: &str) -> Option<Vec<u8>> {
    let hex = |b: Option<u8>| char::from(b?).to_digit(16);
    let mut out = Vec::with_capacity(text.len());
    let mut bytes = text.bytes();
    while let Some(byte) = bytes.next() {
        let byte = if byte == b'%' { u8::try_from(hex(bytes.next())? * 16 + hex(bytes.next())?).ok()? } else { byte };
        if byte == 0 {
            return None;
        }
        out.push(byte);
    }
    Some(out)
}

#[cfg(unix)]
fn path_of(bytes: Vec<u8>) -> Option<PathBuf> {
    use std::os::unix::ffi::OsStringExt as _;
    Some(PathBuf::from(std::ffi::OsString::from_vec(bytes)))
}

/// Only macOS sends these URLs; elsewhere the name has to be text.
#[cfg(not(unix))]
fn path_of(bytes: Vec<u8>) -> Option<PathBuf> {
    String::from_utf8(bytes).ok().map(PathBuf::from)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn path(url: &str) -> Option<String> {
        file_url_path(url).map(|p| p.to_str().expect("text").to_owned())
    }

    #[test]
    fn decodes_vietnamese_names_spaces_and_percent() {
        assert_eq!(path("file:///tmp/V%C4%83n%20b%E1%BA%A3n.docx").as_deref(), Some("/tmp/Văn bản.docx"));
        assert_eq!(path("file://localhost/tmp/100%25%20xong.docx").as_deref(), Some("/tmp/100% xong.docx"));
        assert_eq!(path("FILE:///tmp/a%23b%3f.docx").as_deref(), Some("/tmp/a#b?.docx"));
        // Decoded once only.
        assert_eq!(path("file:///tmp/%2541.docx").as_deref(), Some("/tmp/%41.docx"));
    }

    #[test]
    fn keeps_a_decomposed_name_decomposed() {
        // "a" followed by U+0306, as some file systems and apps spell it.
        assert_eq!(path("file:///tmp/Va%CC%86n.docx").as_deref(), Some("/tmp/Va\u{306}n.docx"));
    }

    #[test]
    fn ignores_what_is_not_a_local_file() {
        for url in [
            "https://example.com/a.docx",
            "tubao://open",
            "/tmp/a.docx",
            "file://server/share/a.docx",
            "file://",
            "file:///tmp/a%",
            "file:///tmp/a%2",
            "file:///tmp/a%zz.docx",
            "file:///tmp/a%00.docx",
            "",
        ] {
            assert_eq!(file_url_path(url), None, "{url}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn keeps_bytes_that_are_not_text() {
        use std::os::unix::ffi::OsStrExt as _;
        let path = file_url_path("file:///tmp/%FF.docx").expect("path");
        assert_eq!(path.as_os_str().as_bytes(), b"/tmp/\xff.docx");
    }
}
