//! Cleaning a pty transcript and parsing the compiler's progress rows.

use std::collections::HashMap;

use crate::circuit_info::Circuit;

/// Opens the compiler's per-circuit progress row, `circuit "<name>" (k=<n>, rows=<n>)`.
const ROW_MARKER: &str = "circuit ";

/// Strips ANSI escapes, spinner frames and carriage-return redraws from pty output.
#[must_use]
pub fn clean(raw: &str) -> String {
    let stripped = strip_escapes(raw);
    let mut out = String::with_capacity(stripped.len());
    for (index, line) in stripped.split('\n').enumerate() {
        if index > 0 {
            out.push('\n');
        }
        out.push_str(&clean_line(line));
    }
    out
}

/// The compiler redraws a line over itself, so only the text after the last `\r` is visible.
fn clean_line(line: &str) -> String {
    let body = line.strip_suffix('\r').unwrap_or(line);
    let visible = body.rsplit('\r').next().unwrap_or(body);

    let mut out = String::with_capacity(visible.len());
    let mut spaced = false;
    for character in visible.chars() {
        if is_spinner(character) {
            continue;
        }
        if character.is_whitespace() {
            spaced = true;
            continue;
        }
        if spaced && !out.is_empty() {
            out.push(' ');
        }
        spaced = false;
        out.push(character);
    }
    out
}

/// Braille frames and the tick / cross the compiler marks a finished circuit with.
fn is_spinner(character: char) -> bool {
    matches!(character, '\u{2800}'..='\u{28ff}' | '✓' | '✔' | '✗' | '✘')
}

/// Drops CSI, OSC and character-set escape sequences, keeping the visible text.
fn strip_escapes(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut characters = raw.chars();

    while let Some(character) = characters.next() {
        if character != '\u{1b}' {
            out.push(character);
            continue;
        }
        match characters.next() {
            // A CSI sequence runs to its first byte in the 0x40..0x7e range.
            Some('[') => {
                for parameter in characters.by_ref() {
                    if ('\u{40}'..='\u{7e}').contains(&parameter) {
                        break;
                    }
                }
            }
            // An OSC sequence runs to a BEL or a string terminator.
            Some(']') => {
                let mut escaped = false;
                for parameter in characters.by_ref() {
                    if parameter == '\u{7}' || (escaped && parameter == '\\') {
                        break;
                    }
                    escaped = parameter == '\u{1b}';
                }
            }
            Some('(' | ')') => {
                characters.next();
            }
            _ => {}
        }
    }
    out
}

/// Every measured circuit in a cleaned transcript, one per name: at the position of its
/// first row, with the values of its last.
#[must_use]
pub fn parse(cleaned: &str) -> Vec<Circuit> {
    let mut found: Vec<Circuit> = Vec::new();
    let mut position: HashMap<String, usize> = HashMap::new();
    for line in cleaned.lines() {
        for circuit in parse_line(line) {
            if let Some(&index) = position.get(&circuit.name) {
                found[index] = circuit;
            } else {
                position.insert(circuit.name.clone(), found.len());
                found.push(circuit);
            }
        }
    }
    found
}

/// Every progress row on one cleaned line, in order. A compiler that pads a row to the
/// terminal width in place of ending it puts all its rows on one line.
pub fn parse_line(line: &str) -> impl Iterator<Item = Circuit> + '_ {
    line.match_indices(ROW_MARKER)
        .filter_map(|(start, marker)| parse_row(&line[start + marker.len()..]))
}

/// Matches `"<name>" (k=<n>, rows=<n>)`, the rest of a row after [`ROW_MARKER`].
fn parse_row(after: &str) -> Option<Circuit> {
    let (name, rest) = after.trim_start().strip_prefix('"')?.split_once('"')?;
    let fields = rest.trim_start().strip_prefix('(')?.split_once(')')?.0;
    let (k, rows) = fields.split_once(',')?;

    Some(Circuit {
        name: name.to_owned(),
        k: field(k, "k")?,
        rows: field(rows, "rows")?,
    })
}

/// One `<name>=<digits>` field of a progress row.
fn field(text: &str, name: &str) -> Option<u32> {
    text.trim()
        .strip_prefix(name)?
        .trim_start()
        .strip_prefix('=')?
        .trim()
        .parse()
        .ok()
}

/// The last `keep` non-blank lines of a cleaned transcript, with consecutive repeats
/// dropped.
#[must_use]
pub fn tail(cleaned: &str, keep: usize) -> String {
    let mut lines: Vec<&str> = Vec::new();
    for line in cleaned.lines().map(str::trim) {
        if line.is_empty() || lines.last() == Some(&line) {
            continue;
        }
        lines.push(line);
    }

    let start = lines.len().saturating_sub(keep);
    lines[start..].join("\n")
}

#[cfg(test)]
mod tests {
    use super::{clean, parse, parse_line, tail};
    use crate::circuit_info::Circuit;
    use std::path::Path;

    fn fixture(name: &str) -> String {
        std::fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("tests/fixtures/transcript")
                .join(name),
        )
        .expect("the captured transcript is readable")
    }

    fn circuit(name: &str, k: u32, rows: u32) -> Circuit {
        Circuit {
            name: name.to_owned(),
            k,
            rows,
        }
    }

    #[test]
    fn a_pty_transcript_yields_its_circuits_in_compiler_order() {
        let parsed = parse(&clean(&fixture("pty.txt")));

        assert_eq!(
            parsed,
            [
                circuit("_transferOwnership", 10, 598),
                circuit("_unsafeTransferOwnership", 13, 4868),
                circuit("_unsafeUncheckedTransferOwnership", 10, 595),
                circuit("assertOnlyOwner", 13, 4273),
                circuit("owner", 7, 74),
                circuit("renounceOwnership", 13, 4277),
                circuit("transferOwnership", 13, 4871),
            ]
        );
    }

    #[test]
    fn rows_sharing_one_line_each_yield_a_circuit() {
        let cleaned = clean(&fixture("pty-0.36.0.txt"));

        assert_eq!(cleaned.lines().count(), 2, "{cleaned}");
        assert_eq!(
            parse(&cleaned),
            [circuit("bump", 6, 31), circuit("read", 6, 34)]
        );
    }

    #[test]
    fn a_name_keeps_its_first_position_and_its_last_values() {
        let frames = "circuit \"zeta\" (k=7, rows=1)\ncircuit \"alpha\" (k=6, rows=2)\ncircuit \"zeta\" (k=8, rows=3)\n";

        assert_eq!(
            parse(frames),
            [circuit("zeta", 8, 3), circuit("alpha", 6, 2)]
        );
    }

    #[test]
    fn a_row_still_missing_a_field_does_not_hide_the_rows_after_it() {
        let line = "circuit \"bump\" (k=6) circuit \"read\" (k=6, rows=34) circuit \"bump\" (k=6, rows=31)";

        assert_eq!(
            parse_line(line).collect::<Vec<_>>(),
            [circuit("read", 6, 34), circuit("bump", 6, 31)]
        );
    }

    #[test]
    fn escapes_and_redraws_leave_only_the_visible_text() {
        let raw = "\u{1b}[2K  circuit \"owner\" \u{1b}[32m|\u{1b}[0m   \r\u{1b}[2K  circuit \"owner\" (k=7, rows=74)\r\n";

        assert_eq!(clean(raw), "circuit \"owner\" (k=7, rows=74)\n");
    }

    #[test]
    fn osc_and_charset_escapes_and_spinner_frames_are_dropped() {
        let raw = "\u{1b}]0;title\u{7}\u{1b}(B\u{2819} circuit \"a\" (k=1, rows=2) ✔";

        assert_eq!(clean(raw), "circuit \"a\" (k=1, rows=2)");
    }

    #[test]
    fn a_line_without_both_fields_is_not_a_circuit() {
        assert!(parse("  circuit \"owner\" (k=7)\n").is_empty());
        assert!(parse("Compiling 7 circuits:\n").is_empty());
        assert!(parse("  circuit \"owner\" (rows=74, k=7)\n").is_empty());
    }

    #[test]
    fn a_failure_tail_keeps_the_last_distinct_lines() {
        let cleaned = "one\none\ntwo\n\nthree\nfour\n";

        assert_eq!(tail(cleaned, 2), "three\nfour");
        assert_eq!(tail(cleaned, 20), "one\ntwo\nthree\nfour");
    }
}
