//! Unit tests for document state and rope edits.

use super::*;

fn doc(text: &str) -> Document {
    Document::open(Rope::from_str(text), 1)
}

fn range(start: (u32, u32), end: (u32, u32)) -> Range {
    Range {
        start: Position {
            line: start.0,
            character: start.1,
        },
        end: Position {
            line: end.0,
            character: end.1,
        },
    }
}

#[test]
fn test_apply_full_replacement() {
    let mut document = doc("old\ncontent\n");
    document.apply_change(None, "new");
    assert_eq!(document.content.to_string(), "new");
}

#[test]
fn test_apply_incremental_insert() {
    let mut document = doc("a\nb\n");
    document.apply_change(Some(&range((1, 0), (1, 0))), "x");
    assert_eq!(document.content.to_string(), "a\nxb\n");
}

#[test]
fn test_apply_incremental_delete() {
    let mut document = doc("alpha\nbeta\ngamma\n");
    // Delete the middle line, including its terminator.
    document.apply_change(Some(&range((1, 0), (2, 0))), "");
    assert_eq!(document.content.to_string(), "alpha\ngamma\n");
}

#[test]
fn test_apply_multi_line_replace() {
    let mut document = doc("one\ntwo\nthree\n");
    document.apply_change(Some(&range((0, 1), (2, 2))), "X");
    assert_eq!(document.content.to_string(), "oXree\n");
}

#[test]
fn test_apply_to_empty_document() {
    let mut document = doc("");
    document.apply_change(Some(&range((0, 0), (0, 0))), "first");
    assert_eq!(document.content.to_string(), "first");
}

#[test]
fn test_each_open_gets_a_new_session() {
    assert_ne!(doc("x").session, doc("x").session);
}

#[test]
fn test_apply_change_keeps_other_state() {
    let mut document = doc("x");
    document.version = 7;
    document.apply_change(None, "y");
    assert_eq!(
        document.version, 7,
        "apply_change must not touch the version"
    );
}

#[test]
fn test_apply_change_out_of_range_line_is_clamped() {
    let mut document = doc("a\nb\n");
    // Line 999 does not exist: the change lands at the end of the document.
    document.apply_change(Some(&range((999, 0), (999, 0))), "X");
    assert_eq!(document.content.to_string(), "a\nb\nX");
}

#[test]
fn test_apply_change_character_beyond_line_is_clamped() {
    let mut document = doc("a\nb\n");
    document.apply_change(Some(&range((0, 999), (0, 999))), "X");
    assert_eq!(document.content.to_string(), "aX\nb\n");
}

#[test]
fn test_apply_change_to_beyond_line_end_keeps_the_line_terminator() {
    for (text, expected) in [
        ("a\nb\n", "X\nb\n"),
        ("a\r\nb\r\n", "X\r\nb\r\n"),
        ("a\rb\r", "X\rb\r"),
    ] {
        let mut document = doc(text);
        document.apply_change(Some(&range((0, 0), (0, 999))), "X");
        assert_eq!(document.content.to_string(), expected, "{text:?}");
    }
}

#[test]
fn test_apply_change_inverted_range_is_ignored() {
    let mut document = doc("alpha\nbeta\n");
    document.apply_change(Some(&range((1, 0), (0, 0))), "X");
    assert_eq!(document.content.to_string(), "alpha\nbeta\n");
}

#[test]
fn test_apply_change_position_one_past_last_line_is_eof() {
    let mut document = doc("a\nb");
    document.apply_change(Some(&range((2, 0), (2, 0))), "X");
    assert_eq!(document.content.to_string(), "a\nbX");
}

#[test]
fn test_unicode_line_breaks_do_not_end_an_lsp_line() {
    for separator in ['\u{2028}', '\u{85}', '\u{b}', '\u{c}'] {
        let mut document = doc(&format!("// a{separator}b\nexport ledger x: Field;\n"));
        document.apply_change(Some(&range((1, 0), (1, 0))), "@");
        assert_eq!(
            document.content.to_string(),
            format!("// a{separator}b\n@export ledger x: Field;\n"),
            "{separator:?}"
        );
    }
}

#[test]
fn test_lsp_line_breaks_end_a_line() {
    for separator in ["\n", "\r\n", "\r"] {
        let mut document = doc(&format!("a{separator}b"));
        document.apply_change(Some(&range((1, 0), (1, 0))), "X");
        assert_eq!(
            document.content.to_string(),
            format!("a{separator}Xb"),
            "{separator:?}"
        );
    }
}
