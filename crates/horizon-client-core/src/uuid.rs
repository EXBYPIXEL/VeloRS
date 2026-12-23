//! UUIDs as vanilla's four-int form, to and from their text form.

pub fn uuid_text(u: [i32; 4]) -> String {
    // One allocation: the 8-4-4-4-12 groups are u[0], the two halves of
    // u[1], the high half of u[2], then u[2]'s low half joined to u[3].
    format!(
        "{:08x}-{:04x}-{:04x}-{:04x}-{:04x}{:08x}",
        u[0] as u32,
        (u[1] as u32) >> 16,
        (u[1] as u32) & 0xffff,
        (u[2] as u32) >> 16,
        (u[2] as u32) & 0xffff,
        u[3] as u32
    )
}
pub fn uuid_from_text(s: &str) -> Option<[i32; 4]> {
    // Only the canonical hyphenated form (dashes at 8/13/18/23) or the
    // undashed 32-digit form are UUID text; dashes anywhere else would
    // let a malformed string silently alias a real UUID.
    if s.len() != 32 && s.len() != 36 {
        return None;
    }
    let mut out = [0u32; 4];
    let mut digits = 0usize;
    for (i, b) in s.bytes().enumerate() {
        if b == b'-' {
            if s.len() != 36 || !matches!(i, 8 | 13 | 18 | 23) {
                return None;
            }
            continue;
        }
        let nibble = match b {
            b'0'..=b'9' => b - b'0',
            b'a'..=b'f' => b - b'a' + 10,
            b'A'..=b'F' => b - b'A' + 10,
            _ => return None,
        } as u32;
        // A 36-byte string with fewer than four dashes has >32 digits.
        if digits >= 32 {
            return None;
        }
        out[digits >> 3] = (out[digits >> 3] << 4) | nibble;
        digits += 1;
    }
    if digits != 32 {
        return None;
    }
    Some(out.map(|v| v as i32))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uuid_from_text_rejects_multibyte_and_non_hex() {
        assert_eq!(uuid_from_text("€€€€€€€€€€aa"), None);
        assert_eq!(uuid_from_text("€€€€€€€€€€aa----"), None);
        assert_eq!(uuid_from_text("+0000001-0000-0000-0000-000000000000"), None);
        assert_eq!(uuid_from_text("00000000-0000-0000-0000-00000000000g"), None);
        assert_eq!(uuid_from_text(""), None);
    }

    #[test]
    fn uuid_from_text_parses_hex_and_dashes() {
        let u = [0x01234567, -0x76543211, 0x01234567, -0x76543211];
        let text = uuid_text(u);
        assert_eq!(uuid_from_text(&text), Some(u));
        let undashed: String = text.chars().filter(|c| *c != '-').collect();
        assert_eq!(uuid_from_text(&undashed), Some(u));
    }

    #[test]
    fn uuid_text_exact_groups_and_uppercase_parse() {
        // Pins the group boundaries across u[1]/u[2] halves and the
        // sign-bit (negative int) rendering of the single-format form.
        assert_eq!(
            uuid_text([0, -1, 0x89abcdef_u32 as i32, 0x01234567]),
            "00000000-ffff-ffff-89ab-cdef01234567"
        );
        assert_eq!(uuid_text([-1; 4]), "ffffffff-ffff-ffff-ffff-ffffffffffff");
        assert_eq!(
            uuid_from_text("01234567-89AB-CDEF-0123-456789ABCDEF"),
            Some([
                0x01234567,
                0x89abcdef_u32 as i32,
                0x01234567,
                0x89abcdef_u32 as i32
            ])
        );
        // 36 hex digits with no dashes must not overflow the digit count.
        assert_eq!(uuid_from_text("0123456789abcdef0123456789abcdef0123"), None);
    }

    #[test]
    fn uuid_from_text_rejects_misplaced_or_extra_dashes() {
        // Same 32 hex digits as a valid UUID, but dashes leading, shifted,
        // missing, or extra must not alias that UUID.
        assert_eq!(uuid_from_text("----01234567-89ab-cdef-0123-456789abcdef"), None);
        assert_eq!(uuid_from_text("0123456-789ab-cdef-0123-456789abcdef"), None);
        assert_eq!(uuid_from_text("01234567-89ab-cdef-0123456789abcdef"), None);
        assert_eq!(uuid_from_text("01234567--89ab-cdef-0123-456789abcdef"), None);
        assert_eq!(uuid_from_text("01234567-89ab-cdef-0123-456789abcde-"), None);
    }
}
