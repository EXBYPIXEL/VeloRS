pub type Range = (usize, usize);
/// A completion: replace `range` of the input with `text`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Suggestion {
    pub range: Range,
    pub text: String,
    pub tooltip: Option<String>,
    /// IntegerSuggestion: sorted numerically against other integers.
    pub int_value: Option<i32>,
}
impl Suggestion {
    /// Brigadier's suggestion apply.
    pub fn apply(&self, input: &str) -> String {
        let (mut s, mut e) = (self.range.0.min(input.len()), self.range.1.min(input.len()));
        if s >= e {
            // Empty/inverted range: insert at `s`, deleting nothing,
            // instead of duplicating the input between `e` and `s`.
            while !input.is_char_boundary(s) {
                s -= 1;
            }
            e = s;
        } else {
            // A range cutting a multi-byte char replaces that whole
            // char; slicing at the raw offsets would panic.
            while !input.is_char_boundary(s) {
                s -= 1;
            }
            while !input.is_char_boundary(e) {
                e += 1;
            }
        }
        // One exact allocation instead of `format!`'s fmt machinery,
        // which may grow the buffer while writing the three pieces.
        let mut out = String::with_capacity(s + self.text.len() + (input.len() - e));
        out.push_str(&input[..s]);
        out.push_str(&self.text);
        out.push_str(&input[e..]);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::Suggestion;

    fn suggestion(range: (usize, usize), text: &str) -> Suggestion {
        Suggestion {
            range,
            text: text.to_string(),
            tooltip: None,
            int_value: None,
        }
    }

    #[test]
    fn apply_never_panics_or_duplicates_on_malformed_ranges() {
        // 'é' occupies bytes 1..3; a range starting inside it must
        // replace the whole char rather than panic on slicing.
        assert_eq!(suggestion((2, 4), "X").apply("aéb"), "aX");
        // Inverted range inserts at the start, duplicating nothing.
        assert_eq!(suggestion((4, 1), "X").apply("hello"), "hellXo");
        // Empty range inside a multi-byte char inserts before it.
        assert_eq!(suggestion((2, 2), "X").apply("aéb"), "aXéb");
        // Well-formed ranges are unchanged.
        assert_eq!(suggestion((1, 4), "X").apply("hello"), "hXo");
    }

    #[test]
    fn apply_allocates_exactly_once_for_the_result() {
        // Regression: `format!` could over-allocate/grow the buffer;
        // the result is sized to its final length up front.
        let out = suggestion((1, 4), "XYZ").apply("hello");
        assert_eq!(out, "hXYZo");
        assert_eq!(out.capacity(), out.len());
        // Empty and append-only results stay exact too.
        let out = suggestion((0, 5), "").apply("hello");
        assert_eq!(out, "");
        assert_eq!(out.capacity(), 0);
        let out = suggestion((5, 5), "é").apply("hello");
        assert_eq!(out, "helloé");
        assert_eq!(out.capacity(), out.len());
    }
}
