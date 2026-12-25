use crate::languages::shared::glyphs;
use crate::languages::shared::joining;

pub fn reshape(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out: Vec<char> = Vec::with_capacity(chars.len());
    let mut skip_next = false;
    for i in 0..chars.len() {
        if skip_next {
            skip_next = false;
            continue;
        }
        let curr = chars[i];
        let prev = if i > 0 {
            Some(chars[i - 1])
        } else {
            None
        };
        let next = if i + 1 < chars.len() {
            Some(chars[i + 1])
        } else {
            None
        };
        if curr == '\u{0644}' {
            if let Some(n) = next {
                if joining::is_alef(n) {
                    if let Some(glyph) = glyphs::lam_alef(n, joining::connects_before(prev)) {
                        out.push(glyph);
                        skip_next = true;
                        continue;
                    }
                }
            }
        }
        match glyphs::forms(curr) {
            None => out.push(curr),
            Some(g) => {
                let before = joining::connects_before(prev);
                let after = joining::connects_after(curr, next);
                out.push(g[joining::select_form(before, after)]);
            }
        }
    }
    out.into_iter().collect()
}
