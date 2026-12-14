//! Small helpers shared by several modules.

/// Percent-encode everything except the RFC 3986 unreserved characters (query strings, form bodies, URL paths).
pub fn url_enc(s: &str) -> String {
    let mut o = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => o.push(b as char),
            _ => o.push_str(&format!("%{b:02X}")),
        }
    }
    o
}

#[cfg(test)]
mod tests {
    use super::url_enc;

    #[test]
    fn encodes_reserved_and_non_ascii() {
        assert_eq!(url_enc("a b&c/é"), "a%20b%26c%2F%C3%A9");
        assert_eq!(url_enc("AZaz09-_.~"), "AZaz09-_.~");
    }
}
