//! The bracket-depth guard run before a source reaches swc.
//!
//! swc recurses once per nesting level and a Rust stack overflow aborts the process, so a
//! source nested past [`LIMIT`] is refused before parsing. Brackets inside strings and
//! comments count too: the guard reads raw bytes. It does not cover a long flat operator
//! chain (`1 + 1 + ...`), which also recurses in swc: in an unoptimised build, 100,000
//! terms load and 300,000 overflow the 64 MiB JS thread stack, while V8 itself runs
//! 1,000,000 terms of plain JavaScript.

/// Above the deepest real package source found (about 1,500) and below where swc
/// overflows the 64 MiB JS thread stack in an unoptimised build (between 3,000 and
/// 3,500). V8 itself refuses about 3,000 nested parentheses.
pub(crate) const LIMIT: usize = 2_500;

/// Whether `source` nests `(`, `[` and `{` deeper than `limit`.
pub(crate) fn exceeds(source: &str, limit: usize) -> bool {
    let mut depth = 0_usize;
    for byte in source.bytes() {
        match byte {
            b'(' | b'[' | b'{' => {
                depth += 1;
                if depth > limit {
                    return true;
                }
            }
            b')' | b']' | b'}' => depth = depth.saturating_sub(1),
            _ => {}
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn nested(depth: usize) -> String {
        format!("x = {}1{};", "(".repeat(depth), ")".repeat(depth))
    }

    #[test]
    fn nesting_past_the_limit_is_detected() {
        assert!(!exceeds(&nested(LIMIT), LIMIT));
        assert!(exceeds(&nested(LIMIT + 1), LIMIT));
    }

    #[test]
    fn closing_brackets_lower_the_depth() {
        let siblings = "[]".repeat(LIMIT * 2);
        assert!(!exceeds(&siblings, LIMIT));
        assert!(!exceeds(")))(((", 3));
    }
}
