//! The compact-compiler file glob: `*` spans any characters, `/` included, `?` matches
//! one, and everything else is literal.

/// A glob holding `/` matches `path_text`; any other glob matches `file_name`.
#[must_use]
pub fn file_glob(glob: &str, path_text: &str, file_name: &str) -> bool {
    let text = if glob.contains('/') {
        path_text
    } else {
        file_name
    };
    wildcard(glob, text)
}

/// Anchored match of the whole `text`.
#[must_use]
pub fn wildcard(glob: &str, text: &str) -> bool {
    let pattern: Vec<char> = glob.chars().collect();
    let text: Vec<char> = text.chars().collect();
    matches(&pattern, &text)
}

/// `*` and `?` matching with one backtrack point, linear in practice.
fn matches(pattern: &[char], text: &[char]) -> bool {
    let (mut p, mut t) = (0, 0);
    let mut star: Option<(usize, usize)> = None;
    while t < text.len() {
        match pattern.get(p) {
            Some('*') => {
                star = Some((p, t));
                p += 1;
            }
            Some(&ch) if ch == '?' || ch == text[t] => {
                p += 1;
                t += 1;
            }
            _ => match star {
                Some((at, from)) => {
                    p = at + 1;
                    t = from + 1;
                    star = Some((at, from + 1));
                }
                None => return false,
            },
        }
    }
    pattern[p..].iter().all(|ch| *ch == '*')
}

#[cfg(test)]
mod tests {
    use super::{file_glob, wildcard};

    #[test]
    fn a_star_crosses_slashes() {
        assert!(wildcard("*/archive/*", "src/archive/Old.compact"));
        assert!(wildcard("src/*.compact", "src/a/b/C.compact"));
        assert!(!wildcard("*/archive/*", "archive/Old.compact"));
    }

    #[test]
    fn a_question_mark_matches_exactly_one_character() {
        assert!(wildcard("Mock?.compact", "MockA.compact"));
        assert!(!wildcard("Mock?.compact", "Mock.compact"));
        assert!(!wildcard("Mock?.compact", "MockAB.compact"));
    }

    #[test]
    fn brackets_and_other_characters_are_literal() {
        assert!(wildcard("[ab].compact", "[ab].compact"));
        assert!(!wildcard("[ab].compact", "a.compact"));
    }

    #[test]
    fn the_match_is_anchored_at_both_ends() {
        assert!(!wildcard("Token", "MyToken"));
        assert!(!wildcard("Token", "TokenV2"));
        assert!(wildcard("", ""));
        assert!(wildcard("**", ""));
    }

    #[test]
    fn a_glob_with_a_slash_matches_the_path_and_any_other_the_file_name() {
        assert!(file_glob(
            "src/lib/*",
            "src/lib/Alpha.compact",
            "Alpha.compact"
        ));
        assert!(!file_glob(
            "Alpha*",
            "src/lib/Alpha.compact",
            "Other.compact"
        ));
        assert!(file_glob("Alpha*", "src/lib/Beta.compact", "Alpha.compact"));
    }
}
