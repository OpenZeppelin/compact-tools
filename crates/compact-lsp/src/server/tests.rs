//! Unit tests for the server module.

use super::*;

fn sym(name: &str, kind: CompletionSymbolKind) -> CompletionSymbol {
    CompletionSymbol {
        name: name.to_string(),
        kind,
        detail: None,
        location: Some(SymbolLocation {
            start_line: 1,
            start_char: 2,
            end_line: 1,
            end_char: 2 + name.len() as u32,
        }),
        documentation: None,
    }
}

#[test]
fn test_completion_kind_to_symbol_kind() {
    assert_eq!(
        completion_kind_to_symbol_kind(CompletionSymbolKind::Function),
        SymbolKind::FUNCTION
    );
    assert_eq!(
        completion_kind_to_symbol_kind(CompletionSymbolKind::Struct),
        SymbolKind::STRUCT
    );
    assert_eq!(
        completion_kind_to_symbol_kind(CompletionSymbolKind::Enum),
        SymbolKind::ENUM
    );
    assert_eq!(
        completion_kind_to_symbol_kind(CompletionSymbolKind::Variable),
        SymbolKind::VARIABLE
    );
    assert_eq!(
        completion_kind_to_symbol_kind(CompletionSymbolKind::Module),
        SymbolKind::MODULE
    );
    assert_eq!(
        completion_kind_to_symbol_kind(CompletionSymbolKind::Contract),
        SymbolKind::CLASS
    );
}

#[test]
fn test_is_after_contract_implements() {
    let partial = "contract implements Tok";
    assert!(utils::is_after_contract_implements(
        partial,
        0,
        partial.len() as u32
    ));

    let complete = "contract implements Token;";
    assert!(!utils::is_after_contract_implements(
        complete,
        0,
        complete.len() as u32
    ));

    assert!(!utils::is_after_contract_implements("circuit f() {", 0, 5));
}

#[test]
fn test_symbol_location_to_range() {
    let range = symbol_location_to_range(&SymbolLocation {
        start_line: 3,
        start_char: 4,
        end_line: 3,
        end_char: 9,
    });
    assert_eq!(
        range.start,
        Position {
            line: 3,
            character: 4
        }
    );
    assert_eq!(
        range.end,
        Position {
            line: 3,
            character: 9
        }
    );
}

#[test]
fn test_symbol_matches_query() {
    assert!(symbol_matches_query("transferTokens", "")); // empty query matches all
    assert!(symbol_matches_query("transferTokens", "transfer"));
    assert!(symbol_matches_query("transferTokens", "tokens")); // case-insensitive substring
    assert!(!symbol_matches_query("transferTokens", "withdraw"));
}

#[test]
fn test_stdlib_hover_and_signature_help_gate_keccak() {
    let mainnet = Some(LanguageVersion::new(0, 23, 0));
    let newer = Some(LanguageVersion::new(0, 23, 103));

    // Gated symbol: hidden on the mainnet compiler, shown elsewhere.
    assert!(stdlib_circuit_hover_text("keccak256", mainnet).is_none());
    assert!(stdlib_signature_help("keccak256", 0, mainnet).is_none());
    assert!(stdlib_circuit_hover_text("keccak256", newer).is_some());
    assert!(stdlib_signature_help("keccak256", 0, newer).is_some());
    // Unknown compiler -> gating disabled.
    assert!(stdlib_circuit_hover_text("keccak256", None).is_some());

    // Stable circuit and struct remain available on the mainnet compiler.
    assert!(stdlib_circuit_hover_text("persistentHash", mainnet).is_some());
    assert!(stdlib_struct_hover_text("Maybe", mainnet).is_some());
    assert!(stdlib_struct_hover_text("Nope", mainnet).is_none());
}

#[test]
fn test_stdlib_completion_lists_one_item_per_name_at_each_language() {
    for language in [
        None,
        Some(LanguageVersion::new(0, 23, 0)),
        Some(LanguageVersion::new(0, 26, 0)),
        Some(LanguageVersion::new(0, 27, 0)),
        Some(LanguageVersion::new(0, 28, 0)),
    ] {
        let items = stdlib_completion_items(language);
        let mut labels: Vec<&str> = items.iter().map(|item| item.label.as_str()).collect();
        let total = labels.len();
        labels.sort_unstable();
        labels.dedup();
        assert_eq!(labels.len(), total, "{language:?}");

        let ec_mul: Vec<&CompletionItem> = items.iter().filter(|i| i.label == "ecMul").collect();
        let expected = match language {
            Some(detected) if detected < LanguageVersion::new(0, 26, 0) => {
                "ecMul(a: JubjubPoint, b: Field): JubjubPoint"
            }
            _ => "ecMul(a: JubjubPoint, b: JubjubScalar): JubjubPoint",
        };
        assert_eq!(ec_mul.len(), 1, "{language:?}");
        assert_eq!(ec_mul[0].detail.as_deref(), Some(expected), "{language:?}");
    }
}

#[test]
fn test_stdlib_completion_items_gate_keccak() {
    // The completion handler builds stdlib items through this helper, so
    // this test guards the actual wiring (not just the registry lookups).
    let mainnet = stdlib_completion_items(Some(LanguageVersion::new(0, 23, 0)));
    assert!(!mainnet.iter().any(|i| i.label == "keccak256"));
    assert!(mainnet.iter().any(|i| i.label == "persistentHash"));
    assert!(mainnet.iter().any(|i| i.label == "Maybe<T>"));

    // Unknown compiler -> gating disabled -> everything is offered.
    let unknown = stdlib_completion_items(None);
    assert!(unknown.iter().any(|i| i.label == "keccak256"));
}

#[test]
fn test_workspace_symbol_filter_and_map() {
    let symbols = [
        sym("addFunds", CompletionSymbolKind::Function),
        sym("Point", CompletionSymbolKind::Struct),
        sym("Color", CompletionSymbolKind::Enum),
    ];

    // Replicates the handler's per-symbol filter + map for query "add".
    let mapped: Vec<_> = symbols
        .iter()
        .filter(|s| symbol_matches_query(&s.name, "add"))
        .filter_map(|s| {
            s.location.as_ref().map(|loc| {
                (
                    s.name.clone(),
                    completion_kind_to_symbol_kind(s.kind),
                    symbol_location_to_range(loc),
                )
            })
        })
        .collect();

    assert_eq!(mapped.len(), 1);
    assert_eq!(mapped[0].0, "addFunds");
    assert_eq!(mapped[0].1, SymbolKind::FUNCTION);
}

/// Apply line-level edits (to verify a diff reconstructs its target).
fn apply_line_edits(original: &str, edits: &[LineEdit]) -> String {
    let mut lines: Vec<String> = original.split('\n').map(str::to_string).collect();
    for e in edits.iter().rev() {
        lines.splice(e.start..e.end, e.replacement.clone());
    }
    lines.join("\n")
}

/// Apply ordered, disjoint LSP text edits by position. Every position must
/// lie inside `original`, since clients clamp out-of-range ones differently.
fn apply_text_edits(original: &str, edits: &[TextEdit]) -> String {
    let lines: Vec<&str> = original.split('\n').collect();
    let offset = |position: Position| {
        let line = lines
            .get(position.line as usize)
            .unwrap_or_else(|| panic!("{position:?} is past the last line"));
        let start: usize = lines[..position.line as usize]
            .iter()
            .map(|l| l.len() + 1)
            .sum();
        let mut units = 0;
        for (index, ch) in line.char_indices() {
            if units == position.character {
                return start + index;
            }
            units += ch.len_utf16() as u32;
        }
        assert_eq!(units, position.character, "{position:?} is past the line");
        start + line.len()
    };
    let mut text = original.to_string();
    for edit in edits.iter().rev() {
        text.replace_range(
            offset(edit.range.start)..offset(edit.range.end),
            &edit.new_text,
        );
    }
    text
}

const ORIGINAL: &str = "circuit a(): Field {\n      return   1;\n}\ncircuit b():Field{return 2;}\n";
const FORMATTED: &str =
    "circuit a(): Field {\n  return 1;\n}\n\ncircuit b(): Field {\n  return 2;\n}\n";

#[test]
fn test_line_edits_roundtrip() {
    let orig: Vec<&str> = ORIGINAL.split('\n').collect();
    let fmt: Vec<&str> = FORMATTED.split('\n').collect();
    let edits = line_edits(&orig, &fmt);
    assert!(!edits.is_empty());
    assert_eq!(apply_line_edits(ORIGINAL, &edits), FORMATTED);
}

#[test]
fn test_range_format_edits_full_selection_matches_formatted() {
    let edits = range_format_edits(ORIGINAL, FORMATTED, 0, u32::MAX);
    assert_eq!(apply_text_edits(ORIGINAL, &edits), FORMATTED);
}

#[test]
fn test_range_format_edits_narrow_selection() {
    // Only line 1 (the `return 1;` line) is selected: the second circuit
    // must be left exactly as it was.
    let edits = range_format_edits(ORIGINAL, FORMATTED, 1, 1);
    assert_eq!(edits.len(), 1, "expected a single in-range edit: {edits:?}");
    assert_eq!(
        apply_text_edits(ORIGINAL, &edits),
        "circuit a(): Field {\n  return 1;\n}\ncircuit b():Field{return 2;}\n"
    );
}

#[test]
fn test_range_format_edits_outside_changes_is_empty() {
    // Line 0 is unchanged, so there is nothing to do.
    let edits = range_format_edits(ORIGINAL, FORMATTED, 0, 0);
    assert!(edits.is_empty(), "unexpected edits: {edits:?}");
}

use proptest::prelude::*;

proptest! {
    /// The line diff must be lossless: replaying it has to reconstruct the
    /// formatted text exactly, including when the size guard collapses to a
    /// single block replacement.
    #[test]
    fn prop_line_edits_roundtrip(original in "(?s).*", formatted in "(?s).*") {
        let orig: Vec<&str> = original.split('\n').collect();
        let fmt: Vec<&str> = formatted.split('\n').collect();
        let edits = line_edits(&orig, &fmt);
        prop_assert_eq!(apply_line_edits(&original, &edits), formatted);
    }

    /// Edits are independent and ordered, so any subset can be applied.
    #[test]
    fn prop_line_edits_are_disjoint_and_ordered(original in "(?s).*", formatted in "(?s).*") {
        let orig: Vec<&str> = original.split('\n').collect();
        let fmt: Vec<&str> = formatted.split('\n').collect();
        let edits = line_edits(&orig, &fmt);
        for pair in edits.windows(2) {
            prop_assert!(pair[0].end <= pair[1].start, "edits overlap: {pair:?}");
        }
    }

    /// Range formatting applies exactly the merged edits that intersect the
    /// selection, so text outside them is unchanged. An edit that straddles
    /// the selection is applied in full (pinned by
    /// `test_range_format_straddling_group_applies_in_full`).
    #[test]
    fn prop_range_format_applies_the_selected_line_edits(
        original in "(?s).*",
        formatted in "(?s).*",
        start in 0u32..8,
        end in 0u32..8,
    ) {
        let (start, end) = if start <= end { (start, end) } else { (end, start) };
        let orig: Vec<&str> = original.split('\n').collect();
        let fmt: Vec<&str> = formatted.split('\n').collect();
        let last = orig.len() as u32 - 1;
        let selected: Vec<LineEdit> = whole_edits(&orig, &fmt, line_edits(&orig, &fmt))
            .into_iter()
            .filter(|edit| {
                let (first, past) = (edit.start as u32, edit.end as u32);
                // A pure insertion is anchored between lines; one after the
                // last line belongs to a selection that reaches it.
                if first == past {
                    (first >= start && first <= end) || (first > last && end >= last)
                } else {
                    first <= end && past > start
                }
            })
            .collect();

        let edits = range_format_edits(&original, &formatted, start, end);
        prop_assert_eq!(edits.len(), selected.len());
        prop_assert_eq!(
            apply_text_edits(&original, &edits),
            apply_line_edits(&original, &selected)
        );
    }

    #[test]
    fn prop_range_format_full_selection_rebuilds_formatted(
        original in "(?s).*",
        formatted in "(?s).*",
    ) {
        let edits = range_format_edits(&original, &formatted, 0, u32::MAX);
        prop_assert_eq!(apply_text_edits(&original, &edits), formatted);
    }

    /// When the formatter changes only whitespace, as `format-compact` does,
    /// any selection keeps the code: no token is lost or duplicated.
    #[test]
    fn prop_range_format_keeps_the_code(
        tokens in prop::collection::vec("[ab{};]", 1..24),
        original_breaks in prop::collection::vec(0usize..4, 24),
        formatted_breaks in prop::collection::vec(0usize..4, 24),
        start in 0u32..12,
        end in 0u32..12,
    ) {
        const BREAKS: [&str; 4] = [" ", "\n", "\n\n", "\n\n\n"];
        let layout = |breaks: &[usize]| -> String {
            tokens
                .iter()
                .zip(breaks)
                .map(|(token, &b)| format!("{token}{}", BREAKS[b]))
                .collect()
        };
        let code = |text: &str| -> String { text.split_whitespace().collect() };
        let (start, end) = if start <= end { (start, end) } else { (end, start) };
        let original = layout(&original_breaks);
        let formatted = layout(&formatted_breaks);

        let edits = range_format_edits(&original, &formatted, start, end);
        prop_assert_eq!(code(&apply_text_edits(&original, &edits)), code(&original));
    }
}

/// A selection over blank lines above one-line circuits used to delete the
/// blank lines in one hunk and insert a formatted circuit in another, so the
/// circuit was declared twice.
#[test]
fn test_range_format_keeps_every_declaration() {
    let circuit = |name: &str| {
        format!("export circuit {name}(x: Field): Field {{ n.increment(1); return x; }}\n")
    };
    let original = format!(
        "pragma language_version >= 0.16;\n\nimport CompactStandardLibrary;\n\n\n\n\nexport ledger n: Counter;\n\n\n\n\n\n{}",
        ["a", "b", "c", "d", "e", "f"].map(circuit).concat()
    );
    let formatted_circuit = |name: &str| {
        format!("export circuit {name}(x: Field): Field {{\n  n.increment(1);\n  return x;\n}}\n")
    };
    let formatted = format!(
        "pragma language_version >= 0.16;\n\nimport CompactStandardLibrary;\n\nexport ledger n: Counter;\n\n{}",
        ["a", "b", "c", "d", "e", "f"]
            .map(formatted_circuit)
            .join("\n")
    );

    for (start, end) in [(0, 9), (4, 12), (13, 13), (0, u32::MAX)] {
        let edited = apply_text_edits(
            &original,
            &range_format_edits(&original, &formatted, start, end),
        );
        for name in ["a", "b", "c", "d", "e", "f"] {
            assert_eq!(
                edited.matches(&format!("circuit {name}(")).count(),
                1,
                "selection {start}-{end}:\n{edited}"
            );
        }
        assert_eq!(edited.matches("ledger n").count(), 1, "{edited}");
    }
}

#[test]
fn test_range_format_edits_at_the_end_of_the_document() {
    for (original, formatted) in [
        ("a\nb", "a\nB\n"),
        ("a\nb\n\n", "a\nb\n"),
        ("a", "a\nb"),
        ("a\nb", "a"),
        ("a\nb\n", "a\nb"),
        ("é\n😀", "é\n😀x"),
    ] {
        let edits = range_format_edits(original, formatted, 0, u32::MAX);
        assert_eq!(
            apply_text_edits(original, &edits),
            formatted,
            "{original:?} {edits:?}"
        );
    }
}

#[test]
fn test_range_format_straddling_group_applies_in_full() {
    // The whole-document diff is one group; selecting only line 1 keeps it and
    // therefore also rewrites line 0. Pinned so the trade-off is explicit.
    let edits = range_format_edits("\n", " ", 1, 1);
    assert_eq!(edits.len(), 1, "{edits:?}");
    assert_eq!(apply_text_edits("\n", &edits), " ");
}

/// A pure insertion at the first line is an edit of its own; a selection on
/// that line keeps the insertion and drops the rest.
#[test]
fn test_range_format_pure_insertion_at_selection() {
    let edits = range_format_edits("a\nb", "\na\nB", 0, 0);
    assert_eq!(edits.len(), 1, "{edits:?}");
    assert_eq!(apply_text_edits("a\nb", &edits), "\na\nb");
}

/// Output that changes more than whitespace cannot be split safely, so its
/// edits merge into one.
#[test]
fn test_range_format_applies_a_code_change_in_full() {
    let edits = range_format_edits("\n¡", "¢\0\n", 0, 0);
    assert_eq!(edits.len(), 1, "{edits:?}");
    assert_eq!(apply_text_edits("\n¡", &edits), "¢\0\n");
}

/// The newline the formatter adds at the end belongs to a selection that
/// reaches the last line.
#[test]
fn test_range_format_adds_the_final_newline() {
    let original = "circuit f(): [] {\n}";
    let edits = range_format_edits(original, "circuit f(): [] {\n}\n", 1, 1);
    assert_eq!(apply_text_edits(original, &edits), "circuit f(): [] {\n}\n");
}
