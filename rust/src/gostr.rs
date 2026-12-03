//! Go's string functions as the Go package calls them on bytes: `strings.TrimSpace`,
//! `strings.ToLower` (for a prefix check), `strings.Trim` with a cutset of ASCII, and `%q`.

use std::fmt::Write as _;

use unicode_general_category::{GeneralCategory, get_general_category};

/// Go's `unicode.IsSpace`: Unicode's White_Space, which Rust's `char::is_whitespace` is.
fn is_space(c: char) -> bool {
    c.is_whitespace()
}

/// Go's `utf8.DecodeRune`: the first character and its length, U+FFFD and 1 for a byte
/// that doesn't start one.
fn decode(b: &[u8]) -> (char, usize) {
    let n = b.len().min(4);
    for len in 1..=n {
        if let Ok(s) = std::str::from_utf8(&b[..len]) {
            return (s.chars().next().unwrap(), len);
        }
    }
    ('\u{fffd}', 1)
}

/// Go's `utf8.DecodeLastRune`.
fn decode_last(b: &[u8]) -> (char, usize) {
    let end = b.len();
    if b[end - 1] < 0x80 {
        return (b[end - 1] as char, 1);
    }
    let lim = end.saturating_sub(4);
    let mut start = end - 1;
    while start > lim {
        start -= 1;
        if b[start] & 0xc0 != 0x80 {
            break;
        }
    }
    let (c, size) = decode(&b[start..end]);
    if start + size != end {
        return ('\u{fffd}', 1);
    }
    (c, size)
}

/// Go's `strings.TrimSpace` on bytes: Unicode white space off both ends; a byte that
/// isn't UTF-8 stops it, as U+FFFD isn't space.
pub(crate) fn trim_space(mut b: &[u8]) -> &[u8] {
    while !b.is_empty() {
        let (c, n) = decode(b);
        if !is_space(c) || (c == '\u{fffd}' && n == 1) {
            break;
        }
        b = &b[n..];
    }
    while !b.is_empty() {
        let (c, n) = decode_last(b);
        if !is_space(c) || (c == '\u{fffd}' && n == 1) {
            break;
        }
        b = &b[..b.len() - n];
    }
    b
}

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

/// Go's `strings.ToLower` by simple case mapping (Go's `unicode.ToLower`), a byte that
/// isn't UTF-8 becoming U+FFFD as Go's `strings.Map` makes it.
pub(crate) fn to_lower(b: &[u8]) -> String {
    let mut out = String::with_capacity(b.len());
    let mut rest = b;
    while !rest.is_empty() {
        let (c, n) = decode(rest);
        rest = &rest[n..];
        // U+0130 is the one character whose full lowercase is two; Go's simple mapping
        // makes it a plain i.
        if c == '\u{130}' {
            out.push('i');
            continue;
        }
        let mut lower = c.to_lowercase();
        match (lower.next(), lower.next()) {
            (Some(l), None) => out.push(l),
            _ => out.push(c),
        }
    }
    out
}

/// Go's `strings.HasPrefix(strings.ToLower(s), prefix)` for an ASCII prefix.
pub(crate) fn lower_has_prefix(s: &[u8], prefix: &str) -> bool {
    to_lower(s).starts_with(prefix)
}

/// Go's `%q` (`strconv.Quote`): a printable character as it is, `"` and `\` escaped, Go's
/// short escapes, other control characters as `\xNN`, and anything else not printable as
/// `\uNNNN` or `\UNNNNNNNN`.
pub(crate) fn quote(s: &str) -> String {
    let mut out = String::from('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if printable(c) => out.push(c),
            '\x07' => out.push_str("\\a"),
            '\x08' => out.push_str("\\b"),
            '\x0c' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\x0b' => out.push_str("\\v"),
            c if (c as u32) < 0x20 || c as u32 == 0x7f => {
                let _ = write!(out, "\\x{:02x}", c as u32);
            }
            c if (c as u32) < 0x10000 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => {
                let _ = write!(out, "\\U{:08x}", c as u32);
            }
        }
    }
    out.push('"');
    out
}

/// Go's `strconv.IsPrint`: letters, marks, numbers, punctuation, symbols and the ASCII space.
fn printable(c: char) -> bool {
    use GeneralCategory::*;
    c == ' '
        || matches!(
            get_general_category(c),
            UppercaseLetter
                | LowercaseLetter
                | TitlecaseLetter
                | ModifierLetter
                | OtherLetter
                | NonspacingMark
                | SpacingMark
                | EnclosingMark
                | DecimalNumber
                | LetterNumber
                | OtherNumber
                | ConnectorPunctuation
                | DashPunctuation
                | OpenPunctuation
                | ClosePunctuation
                | InitialPunctuation
                | FinalPunctuation
                | OtherPunctuation
                | MathSymbol
                | CurrencySymbol
                | ModifierSymbol
                | OtherSymbol
        )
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
    }

    // What Go's %q printed for the same text.
    #[test]
    fn quote_is_gos_percent_q() {
        let b = char::from(0x5c);
        assert_eq!(quote("../x"), r#""../x""#);
        assert_eq!(
            quote("x/\x01é\u{a0}\"\\"),
            format!(r#""x/{b}x01é{b}u00a0{b}"{b}{b}""#)
        );
    }
}
