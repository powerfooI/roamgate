//! `file://` URIs of a host's paths. A POSIX path is encoded by hand, so a
//! remote Unix host's paths read the same from any server platform.

use percent_encoding::{AsciiSet, CONTROLS, percent_decode_str, utf8_percent_encode};

/// What a URI path escapes: RFC 3986's reserved and unsafe characters,
/// `/` kept.
const PATH: &AsciiSet = &CONTROLS
    .add(b' ')
    .add(b'"')
    .add(b'#')
    .add(b'%')
    .add(b'<')
    .add(b'>')
    .add(b'?')
    .add(b'[')
    .add(b'\\')
    .add(b']')
    .add(b'^')
    .add(b'`')
    .add(b'{')
    .add(b'|')
    .add(b'}');

pub fn path_to_uri(path: &str) -> String {
    if path.starts_with('/') {
        return format!("file://{}", utf8_percent_encode(path, PATH));
    }
    url::Url::from_file_path(path).map_or_else(|()| format!("file:///{path}"), String::from)
}

/// The path of a `file://` URI; None for another scheme.
pub fn uri_to_path(uri: &str) -> Option<String> {
    let rest = uri.strip_prefix("file://")?;
    // A host part (`file://host/path`) is not this host's.
    let path = if rest.starts_with('/') {
        rest
    } else {
        rest.strip_prefix("localhost")?
    };
    let decoded = percent_decode_str(path).decode_utf8().ok()?.into_owned();
    // `file:///C:/x` on Windows.
    let bytes = decoded.as_bytes();
    if bytes.len() > 2 && bytes[0] == b'/' && bytes[2] == b':' && bytes[1].is_ascii_alphabetic() {
        return Some(decoded[1..].to_owned());
    }
    Some(decoded)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_posix_path_round_trips_with_its_odd_characters() {
        let path = "/home/u/my repo/a#b%c.rs";
        let uri = path_to_uri(path);
        assert_eq!(uri, "file:///home/u/my%20repo/a%23b%25c.rs");
        assert_eq!(uri_to_path(&uri).as_deref(), Some(path));
    }

    #[test]
    fn other_schemes_and_hosts_are_not_paths() {
        assert_eq!(uri_to_path("untitled:1"), None);
        assert_eq!(uri_to_path("file://elsewhere/x"), None);
        assert_eq!(uri_to_path("file://localhost/x").as_deref(), Some("/x"));
        assert_eq!(
            uri_to_path("file:///C:/x/y.rs").as_deref(),
            Some("C:/x/y.rs")
        );
    }
}
