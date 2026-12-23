//! macOS counts text in UTF-16 code units, the engine in UTF-8 bytes.

/// The byte offset of UTF-16 offset `units` in `s`. Past the end gives the length; inside a
/// surrogate pair gives the start of that character.
pub fn utf16_to_byte(s: &str, units: usize) -> usize {
    let mut seen = 0;
    for (byte, c) in s.char_indices() {
        if seen + c.len_utf16() > units {
            return byte;
        }
        seen += c.len_utf16();
    }
    s.len()
}

/// The UTF-16 offset of byte offset `byte` in `s`. Inside a character counts up to its start.
pub fn byte_to_utf16(s: &str, byte: usize) -> usize {
    s.char_indices().take_while(|(i, c)| i + c.len_utf8() <= byte).map(|(_, c)| c.len_utf16()).sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vietnamese_precomposed() {
        let s = "Tiếng Việt";
        // "Ti" + "ế" (3 bytes, 1 unit)
        assert_eq!(utf16_to_byte(s, 3), 5);
        assert_eq!(byte_to_utf16(s, 5), 3);
        assert_eq!(byte_to_utf16(s, s.len()), 10);
    }

    #[test]
    fn decomposed_keeps_each_mark() {
        // e + combining circumflex + combining acute
        let s = "e\u{302}\u{301}x";
        assert_eq!(utf16_to_byte(s, 1), 1);
        assert_eq!(utf16_to_byte(s, 3), 5);
        assert_eq!(byte_to_utf16(s, 3), 2);
    }

    #[test]
    fn surrogate_pairs() {
        let s = "a😀b";
        assert_eq!(utf16_to_byte(s, 3), 5);
        assert_eq!(utf16_to_byte(s, 2), 1, "inside the pair rounds down");
        assert_eq!(byte_to_utf16(s, 5), 3);
        assert_eq!(utf16_to_byte(s, 99), s.len());
    }
}
