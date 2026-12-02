//! Unit tests for the utils module.

use super::*;

#[test]
fn test_get_word_at_position() {
    let content = "circuit add(a: Field, b: Field): Field {";
    assert_eq!(
        get_word_at_position(content, 0, 10),
        Some("add".to_string())
    );
    assert_eq!(
        get_word_at_position(content, 0, 0),
        Some("circuit".to_string())
    );
    assert_eq!(
        get_word_at_position(content, 0, 15),
        Some("Field".to_string())
    );
}

#[test]
fn test_get_word_at_position_start_of_line() {
    let content = "myFunction()";
    assert_eq!(
        get_word_at_position(content, 0, 0),
        Some("myFunction".to_string())
    );
}

#[test]
fn test_get_word_at_position_end_of_word() {
    let content = "myFunction()";
    assert_eq!(
        get_word_at_position(content, 0, 10),
        Some("myFunction".to_string())
    );
}

#[test]
fn test_get_word_at_position_empty() {
    let content = "a + b";
    assert_eq!(get_word_at_position(content, 0, 2), None);
}

#[test]
fn test_get_word_range_at_position() {
    let content = "circuit add(a: Field): Field {";
    let range = get_word_range_at_position(content, 0, 9).unwrap();
    assert_eq!(range.start.character, 8);
    assert_eq!(range.end.character, 11);
}

#[test]
fn test_parse_params_from_detail() {
    let detail = "(a: Field, b: Field): Field";
    let params = parse_params_from_detail(detail);
    assert_eq!(params, vec!["a: Field", "b: Field"]);
}

#[test]
fn test_parse_params_from_detail_empty() {
    let detail = "(): Void";
    let params = parse_params_from_detail(detail);
    assert!(params.is_empty());
}

#[test]
fn test_get_dot_access_variable() {
    // "round." with cursor at position 6 (after the dot)
    let content = "round.";
    assert_eq!(
        get_dot_access_variable(content, 0, 6),
        Some("round".to_string())
    );
}

#[test]
fn test_get_dot_access_variable_in_context() {
    let content = "    round.";
    assert_eq!(
        get_dot_access_variable(content, 0, 10),
        Some("round".to_string())
    );
}

#[test]
fn test_get_dot_access_variable_no_dot() {
    let content = "round";
    assert_eq!(get_dot_access_variable(content, 0, 5), None);
}

#[test]
fn test_get_dot_access_variable_no_identifier() {
    let content = ".";
    assert_eq!(get_dot_access_variable(content, 0, 1), None);
}

#[test]
fn test_detect_dot_context_right_after_dot() {
    // "round." with cursor at position 6 (after the dot)
    let content = "round.";
    assert_eq!(detect_dot_context(content, 0, 6), Some("round".to_string()));
}

#[test]
fn test_detect_dot_context_partial_identifier() {
    // "round.inc" with cursor at position 9 (after "inc")
    let content = "round.inc";
    assert_eq!(detect_dot_context(content, 0, 9), Some("round".to_string()));
}

#[test]
fn test_detect_dot_context_mid_partial() {
    // "round.increment" with cursor in middle of "increment"
    let content = "round.increment";
    assert_eq!(detect_dot_context(content, 0, 8), Some("round".to_string()));
}

#[test]
fn test_detect_dot_context_indented() {
    let content = "    round.inc";
    assert_eq!(
        detect_dot_context(content, 0, 13),
        Some("round".to_string())
    );
}

#[test]
fn test_detect_dot_context_no_dot() {
    let content = "round";
    assert_eq!(detect_dot_context(content, 0, 5), None);
}

#[test]
fn test_detect_dot_context_no_base() {
    let content = ".inc";
    assert_eq!(detect_dot_context(content, 0, 4), None);
}

#[test]
fn test_detect_dot_context_multiline() {
    let content = "ledger round: Counter;\nexport circuit incr(): [] {\n  round.increment(1);\n}";
    // Line 2: "  round.increment(1);" - cursor on "increment" at col 8
    assert_eq!(detect_dot_context(content, 2, 8), Some("round".to_string()));
}

#[test]
fn test_utf16_word_lookup_after_non_ascii() {
    // `/* 😀 */ foo` — `foo` starts at byte 11 but UTF-16 column 9.
    let line = "/* 😀 */ foo";
    let utf16 = line[..line.find("foo").unwrap()]
        .chars()
        .map(char::len_utf16)
        .sum::<usize>() as u32;
    assert_eq!(
        get_word_at_position(line, 0, utf16 + 1).as_deref(),
        Some("foo")
    );

    let range = get_word_range_at_position(line, 0, utf16 + 1).expect("range");
    assert_eq!(range.start.character, utf16);
    assert_eq!(range.end.character, utf16 + 3);
}

#[test]
fn test_utf16_dot_context_after_non_ascii() {
    // The base name is found and the dot position is counted in UTF-16.
    let line = "/* 日本語 */ obj.";
    let utf16_len = line.chars().map(char::len_utf16).sum::<usize>() as u32;
    assert_eq!(
        detect_dot_context(line, 0, utf16_len).as_deref(),
        Some("obj")
    );
    assert_eq!(
        get_dot_access_variable(line, 0, utf16_len).as_deref(),
        Some("obj")
    );
}

#[test]
fn test_get_word_at_position_includes_dollar_and_marks() {
    let content = "const a$b = x\u{0301}y;";
    assert_eq!(get_word_at_position(content, 0, 7), Some("a$b".to_string()));
    assert_eq!(
        get_word_range_at_position(content, 0, 7).map(|r| (r.start.character, r.end.character)),
        Some((6, 9))
    );
    assert_eq!(
        get_word_at_position(content, 0, 13),
        Some("x\u{0301}y".to_string())
    );
}

#[test]
fn test_line_lookup_breaks_at_lone_carriage_returns() {
    let content = "// x\ry\r\ncircuit foo() {}\nledger bar: Field;\n";
    assert_eq!(get_word_at_position(content, 2, 8), Some("foo".to_string()));
    assert_eq!(
        get_word_range_at_position(content, 2, 8).map(|r| (r.start.line, r.start.character)),
        Some((2, 8))
    );
    assert_eq!(
        get_function_call_name("x\rf(a, b", 1, 6),
        Some("f".to_string())
    );
    assert_eq!(count_commas_before_cursor("x\rf(a, b", 1, 6), 1);
    assert!(is_after_contract_implements(
        "x\rcontract implements T",
        1,
        22
    ));
    assert_eq!(detect_dot_context("x\ry.ab", 1, 4), Some("y".to_string()));
    assert_eq!(
        get_dot_access_variable("x\ry.", 1, 2),
        Some("y".to_string())
    );
}

#[test]
fn test_parser_position_to_lsp_moves_past_lone_carriage_returns() {
    let content = "a\rb😀c\r\nd\ne";
    // Parser line 0 is `a\rb😀c\r`; its `c` is at UTF-16 column 5.
    assert_eq!(
        parser_position_to_lsp(
            content,
            Position {
                line: 0,
                character: 5
            }
        ),
        Position {
            line: 1,
            character: 3
        }
    );
    assert_eq!(
        parser_position_to_lsp(
            content,
            Position {
                line: 1,
                character: 0
            }
        ),
        Position {
            line: 2,
            character: 0
        }
    );
    assert_eq!(
        parser_position_to_lsp(
            content,
            Position {
                line: 2,
                character: 1
            }
        ),
        Position {
            line: 3,
            character: 1
        }
    );
    assert_eq!(
        parser_position_to_lsp(
            content,
            Position {
                line: 9,
                character: 0
            }
        ),
        Position {
            line: 3,
            character: 1
        }
    );
}
