//! `fnmatch(3)` with no flags, the matcher `find -name` and `find -path` use.

/// Whole-text match: `*` any run, `?` one char, `[...]` a class (`!` or `^` negates, `a-z`
/// ranges, a leading `]` is literal), `\` escapes the next char. `/` and a leading `.`
/// are not special, and an unclosed `[` is literal.
///
/// Copy filters only; discovery keeps the compiler glob, where brackets are literal.
#[must_use]
pub fn fnmatch(pattern: &str, text: &str) -> bool {
    let pattern: Vec<char> = pattern.chars().collect();
    let text: Vec<char> = text.chars().collect();
    let (mut p, mut t) = (0, 0);
    let mut star: Option<(usize, usize)> = None;
    while t < text.len() {
        if pattern.get(p) == Some(&'*') {
            star = Some((p, t));
            p += 1;
            continue;
        }
        if let Some(next) = single(&pattern, p, text[t]) {
            p = next;
            t += 1;
            continue;
        }
        match star {
            Some((at, from)) => {
                p = at + 1;
                t = from + 1;
                star = Some((at, from + 1));
            }
            None => return false,
        }
    }
    pattern[p..].iter().all(|&ch| ch == '*')
}

/// The pattern position after the one-char token at `p`, when it matches `ch`.
fn single(pattern: &[char], p: usize, ch: char) -> Option<usize> {
    match *pattern.get(p)? {
        '?' => Some(p + 1),
        '[' => match class(pattern, p, ch) {
            Some((true, next)) => Some(next),
            Some((false, _)) => None,
            None => (ch == '[').then_some(p + 1),
        },
        '\\' if p + 1 < pattern.len() => (pattern[p + 1] == ch).then_some(p + 2),
        literal => (literal == ch).then_some(p + 1),
    }
}

/// Whether the class opening at `open` matches `ch`, and the position after its `]`.
/// `None` when the class never closes.
fn class(pattern: &[char], open: usize, ch: char) -> Option<(bool, usize)> {
    let mut i = open + 1;
    let negated = matches!(pattern.get(i), Some('!' | '^'));
    if negated {
        i += 1;
    }
    let mut matched = false;
    let mut first = true;
    loop {
        let mut low = *pattern.get(i)?;
        if low == ']' && !first {
            return Some((matched != negated, i + 1));
        }
        first = false;
        if low == '\\' {
            i += 1;
            low = *pattern.get(i)?;
        }
        i += 1;
        let ranged = pattern.get(i) == Some(&'-') && pattern.get(i + 1).is_some_and(|&c| c != ']');
        if ranged {
            let mut high = pattern[i + 1];
            i += 2;
            if high == '\\' {
                high = *pattern.get(i)?;
                i += 1;
            }
            matched |= (low..=high).contains(&ch);
        } else {
            matched |= low == ch;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::fnmatch;

    #[test]
    fn stars_and_question_marks_cross_slashes_and_dots() {
        let cases = [
            ("*", "", true),
            ("*", "a/b", true),
            ("Mock*", "MockA.compact", true),
            ("Mock*", "AMock.compact", false),
            ("*.mock.compact", "X.mock.compact", true),
            ("*/archive/*", "src/archive/Old.compact", true),
            ("*/archive/*", "archive/Old.compact", false),
            ("src/?.compact", "src/A.compact", true),
            ("src/?.compact", "src/AB.compact", false),
            ("*.compact", ".compact", true),
            ("a*b*c", "aXbYbZc", true),
            ("a*b*c", "aXbYbZ", false),
        ];
        for (pattern, text, expected) in cases {
            assert_eq!(fnmatch(pattern, text), expected, "{pattern} {text}");
        }
    }

    #[test]
    fn bracket_classes_match_one_char() {
        let cases = [
            ("[AB].compact", "A.compact", true),
            ("[AB].compact", "C.compact", false),
            ("[!AB].compact", "C.compact", true),
            ("[^AB].compact", "A.compact", false),
            ("[a-c]x", "bx", true),
            ("[a-c]x", "dx", false),
            ("[]a]", "]", true),
            ("[!]a]", "]", false),
            ("[a-]", "-", true),
            ("[\\]]", "]", true),
        ];
        for (pattern, text, expected) in cases {
            assert_eq!(fnmatch(pattern, text), expected, "{pattern} {text}");
        }
    }

    #[test]
    fn an_unclosed_bracket_and_escapes_are_literal() {
        assert!(fnmatch("[ab", "[ab"));
        assert!(!fnmatch("[ab", "a"));
        assert!(fnmatch("\\*", "*"));
        assert!(!fnmatch("\\*", "x"));
        assert!(fnmatch("a\\", "a\\"));
    }
}
