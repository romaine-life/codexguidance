//! Go's string functions as the Go package calls them on bytes: `strings.TrimSpace`,
//! `strings.ToLower` (for a prefix check) and `%q` are gostrings', the house's shared crate;
//! `strings.Trim` with a cutset of ASCII is here, as gostrings has no `Trim`.

pub(crate) use gostrings::strconv::quote;
pub(crate) use gostrings::strings::trim_space_bytes as trim_space;

/// Go's `strings.Trim(s, cutset)` for a cutset of ASCII characters.
pub(crate) fn trim_ascii_set<'a>(mut b: &'a [u8], set: &[u8]) -> &'a [u8] {
    while let [first, rest @ ..] = b {
        if !set.contains(first) {
            break;
        }
        b = rest;
    }
    while let [rest @ .., last] = b {
        if !set.contains(last) {
            break;
        }
        b = rest;
    }
    b
}

/// Go's `strings.ToLower` on bytes, for finding ASCII text in it: Go makes each byte that
/// isn't UTF-8 a U+FFFD and this a run of them one, which finds the same ASCII text.
pub(crate) fn to_lower(b: &[u8]) -> String {
    gostrings::strings::to_lower(&String::from_utf8_lossy(b))
}

/// Go's `strings.HasPrefix(strings.ToLower(s), prefix)` for an ASCII prefix.
pub(crate) fn lower_has_prefix(s: &[u8], prefix: &str) -> bool {
    to_lower(s).starts_with(prefix)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trims_and_lowers_as_go_does() {
        assert_eq!(trim_space(b" \t\xc2\xa0x y\n\xe3\x80\x80"), b"x y");
        assert_eq!(trim_space(b" \xff "), b"\xff");
        assert_eq!(trim_space(b"   "), b"");
        assert_eq!(trim_ascii_set(b"\"'a'\"", b"\"'"), b"a");
        assert_eq!(to_lower("S:\\Shell-\u{212a}".as_bytes()), "s:\\shell-k");
        assert_eq!(to_lower("\u{130}".as_bytes()), "i");
        assert_eq!(to_lower(b"A\xffB"), "a\u{fffd}b");
        assert!(lower_has_prefix(b"S:/SHELL\xff", "s:/shell"));
    }
}
