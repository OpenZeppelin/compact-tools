//! The failure details printed for a compile that failed.

use compact_toolchain::transcript::{clean, parse_line};

/// A compile transcript reduced to what a reader needs: the `Compiling` line, the last
/// full row of each circuit in first-seen order, the last progress line, then every other
/// line. Blank lines, the `compactc` version line and partial rows are dropped.
#[must_use]
pub fn clean_for_display(raw: &str) -> String {
    let cleaned = clean(raw);
    let mut circuits: Vec<(String, String)> = Vec::new();
    let mut other: Vec<&str> = Vec::new();
    let mut compiling = None;
    let mut progress = None;

    for line in cleaned.split('\n').map(str::trim) {
        if line.is_empty() || line.starts_with("compactc ") {
            continue;
        }
        if let Some(circuit) = parse_line(line).next() {
            match circuits.iter_mut().find(|(name, _)| *name == circuit.name) {
                Some((_, kept)) => line.clone_into(kept),
                None => circuits.push((circuit.name, line.to_owned())),
            }
        } else if line.starts_with("Compiling ") {
            compiling = Some(line);
        } else if line.starts_with("Overall progress") {
            progress = Some(line);
        } else if !is_partial_row(line) {
            other.push(line);
        }
    }

    let mut lines: Vec<String> = Vec::new();
    lines.extend(compiling.map(str::to_owned));
    lines.extend(circuits.into_iter().map(|(_, line)| format!("  {line}")));
    lines.extend(progress.map(str::to_owned));
    lines.extend(other.into_iter().map(str::to_owned));
    lines.join("\n")
}

/// `circuit "<name>"` at the start of a line, before the compiler has its `k` and `rows`.
fn is_partial_row(line: &str) -> bool {
    line.strip_prefix("circuit")
        .filter(|rest| rest.starts_with(char::is_whitespace))
        .and_then(|rest| rest.trim_start().strip_prefix('"'))
        .and_then(|rest| rest.split_once('"'))
        .is_some_and(|(name, _)| !name.is_empty())
}

#[cfg(test)]
mod tests {
    use super::clean_for_display;

    #[test]
    fn the_compactc_version_line_is_dropped() {
        let shown = clean_for_display(
            "compactc 0.26.0\nCompiling 3 circuits:\n  circuit \"foo\" (k=5, rows=100)\n",
        );

        assert_eq!(
            shown,
            "Compiling 3 circuits:\n  circuit \"foo\" (k=5, rows=100)"
        );
    }

    #[test]
    fn redrawn_circuit_rows_appear_once_each() {
        let input = [
            "Compiling 2 circuits:",
            "  circuit \"foo\" (k=5, rows=100)",
            "  circuit \"bar\" (k=7, rows=200)",
            "  circuit \"foo\" (k=5, rows=101)",
            "  circuit \"bar\" (k=7, rows=200)",
            "Overall progress [====================] 2/2",
        ]
        .join("\n");

        assert_eq!(
            clean_for_display(&input),
            "Compiling 2 circuits:\n  circuit \"foo\" (k=5, rows=101)\n  circuit \"bar\" (k=7, rows=200)\nOverall progress [====================] 2/2"
        );
    }

    #[test]
    fn partial_circuit_rows_are_dropped() {
        let input = "Compiling 1 circuits:\n  circuit \"foo\"\n  circuit \"foo\" (k=5)\n  circuit \"foo\" (k=5, rows=100)\n";

        assert_eq!(
            clean_for_display(input),
            "Compiling 1 circuits:\n  circuit \"foo\" (k=5, rows=100)"
        );
    }

    #[test]
    fn empty_input_gives_empty_output() {
        assert_eq!(clean_for_display(""), "");
    }

    #[test]
    fn skip_zk_output_keeps_only_the_compiling_line() {
        assert_eq!(
            clean_for_display("Compiling 3 circuits:\n"),
            "Compiling 3 circuits:"
        );
    }

    #[test]
    fn other_lines_follow_the_progress_line_in_order() {
        let input =
            "Error: first\r\nCompiling 1 circuits:\r\nOverall progress 1/1\r\nError: second\r\n";

        assert_eq!(
            clean_for_display(input),
            "Compiling 1 circuits:\nOverall progress 1/1\nError: first\nError: second"
        );
    }
}
