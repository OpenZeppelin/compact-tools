//! Format helpers for the server.

use super::*;

/// A line-range replacement: original lines `[start, end)` become `replacement`.
#[derive(Debug)]
pub(super) struct LineEdit {
    pub(super) start: usize,
    pub(super) end: usize,
    pub(super) replacement: Vec<String>,
}
/// Compute line-level, minimal edits that turn `original` into `formatted`.
///
/// Uses an LCS alignment over lines (with common prefix/suffix trimming), so
/// every `LineEdit` replaces one contiguous run of original lines and inserts
/// the corresponding formatted lines. The edits are independent and in
/// increasing order, so any subset of them yields a valid document.
pub(super) fn line_edits(original: &[&str], formatted: &[&str]) -> Vec<LineEdit> {
    // Trim the common prefix and suffix so the LCS operates on just the change.
    let mut prefix = 0;
    while prefix < original.len()
        && prefix < formatted.len()
        && original[prefix] == formatted[prefix]
    {
        prefix += 1;
    }
    let mut suffix = 0;
    while suffix < original.len() - prefix
        && suffix < formatted.len() - prefix
        && original[original.len() - 1 - suffix] == formatted[formatted.len() - 1 - suffix]
    {
        suffix += 1;
    }
    let a = &original[prefix..original.len() - suffix];
    let b = &formatted[prefix..formatted.len() - suffix];
    if a.is_empty() && b.is_empty() {
        return Vec::new();
    }

    // Guard against pathological inputs: collapse to one block replacement.
    if a.len().saturating_mul(b.len()) > 4_000_000 {
        return vec![LineEdit {
            start: prefix,
            end: prefix + a.len(),
            replacement: b.iter().map(|s| s.to_string()).collect(),
        }];
    }

    let n = a.len();
    let m = b.len();
    // dp[i][j] = LCS length of a[i..] and b[j..].
    let mut dp = vec![vec![0u32; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            dp[i][j] = if a[i] == b[j] {
                dp[i + 1][j + 1] + 1
            } else {
                dp[i + 1][j].max(dp[i][j + 1])
            };
        }
    }

    // Back-track, grouping each run of non-equal lines into one edit.
    let mut edits: Vec<LineEdit> = Vec::new();
    let mut orig_pos = 0usize;
    let (mut i, mut j) = (0usize, 0usize);
    let mut run_start: Option<usize> = None;
    let mut repl: Vec<String> = Vec::new();

    while i < n && j < m {
        if a[i] == b[j] {
            if let Some(s) = run_start.take() {
                edits.push(LineEdit {
                    start: s,
                    end: prefix + orig_pos,
                    replacement: std::mem::take(&mut repl),
                });
            }
            i += 1;
            j += 1;
            orig_pos += 1;
        } else {
            run_start.get_or_insert(prefix + orig_pos);
            if dp[i + 1][j] >= dp[i][j + 1] {
                i += 1;
                orig_pos += 1;
            } else {
                repl.push(b[j].to_string());
                j += 1;
            }
        }
    }
    if run_start.is_none() && (i < n || j < m) {
        run_start = Some(prefix + orig_pos);
    }
    while i < n {
        i += 1;
        orig_pos += 1;
    }
    while j < m {
        repl.push(b[j].to_string());
        j += 1;
    }
    if let Some(s) = run_start.take() {
        edits.push(LineEdit {
            start: s,
            end: prefix + orig_pos,
            replacement: repl,
        });
    }
    edits
}
/// `edits` merged, in order, until each merged edit keeps the non-whitespace
/// text of the lines it replaces. A line diff can pair a declaration's original
/// line with formatted text in a neighbouring hunk, so one hunk applied alone
/// can lose or duplicate code; a merged edit cannot. When the formatter changes
/// more than whitespace, the edits after the last match merge into one.
pub(super) fn whole_edits(orig: &[&str], fmt: &[&str], edits: Vec<LineEdit>) -> Vec<LineEdit> {
    let squeeze = |lines: &[&str]| -> String {
        lines
            .iter()
            .flat_map(|line| line.chars())
            .filter(|ch| !ch.is_whitespace())
            .collect()
    };
    let merge = |start: usize, end: usize, fmt_start: usize, fmt_end: usize| LineEdit {
        start,
        end,
        replacement: fmt[fmt_start..fmt_end]
            .iter()
            .map(|line| line.to_string())
            .collect(),
    };
    let mut merged = Vec::new();
    // Outside the edits, `orig[i] == fmt[i + shift]`.
    let mut shift = 0isize;
    let mut open: Option<(usize, usize)> = None;
    let mut last = (0, 0);
    for edit in edits {
        let fmt_start = edit.start.saturating_add_signed(shift);
        let fmt_end = fmt_start + edit.replacement.len();
        shift += edit.replacement.len() as isize - (edit.end - edit.start) as isize;
        let (start, group_fmt_start) = *open.get_or_insert((edit.start, fmt_start));
        last = (edit.end, fmt_end);
        if squeeze(&orig[start..edit.end]) == squeeze(&fmt[group_fmt_start..fmt_end]) {
            merged.push(merge(start, edit.end, group_fmt_start, fmt_end));
            open = None;
        }
    }
    if let Some((start, fmt_start)) = open {
        merged.push(merge(start, last.0, fmt_start, last.1));
    }
    merged
}

/// Whole-file formatting edits filtered to those intersecting the selected
/// inclusive line range `[sel_start, sel_end]`. Newlines are re-added because
/// each [`TextEdit`] spans whole lines (start/end at column 0), except an edit
/// reaching the last line: it ends at the document's end, which has no
/// newline after it.
///
/// Each edit keeps the code of the lines it replaces (see [`whole_edits`]). An
/// edit that straddles the selection boundary is kept in full, so a
/// neighbouring unselected line sharing that edit can also change.
pub(super) fn range_format_edits(
    original: &str,
    formatted: &str,
    sel_start: u32,
    sel_end: u32,
) -> Vec<TextEdit> {
    let orig: Vec<&str> = original.split('\n').collect();
    let fmt: Vec<&str> = formatted.split('\n').collect();
    let line_end = |line: usize| Position {
        line: line as u32,
        character: orig[line].encode_utf16().count() as u32,
    };
    let last = orig.len() - 1;

    let mut edits = Vec::new();
    for edit in whole_edits(&orig, &fmt, line_edits(&orig, &fmt)) {
        let overlaps = if edit.start == edit.end {
            // Pure insertion anchored between lines: include it when the
            // anchor line is within the selection, or it follows the last
            // line and the selection reaches it.
            (edit.start as u32 >= sel_start && edit.start as u32 <= sel_end)
                || (edit.start > last && sel_end as usize >= last)
        } else {
            edit.start as u32 <= sel_end && (edit.end as u32 - 1) >= sel_start
        };
        if !overlaps {
            continue;
        }
        let line_start = |line: usize| Position {
            line: line as u32,
            character: 0,
        };
        let joined = edit.replacement.join("\n");
        let (start, end, new_text) = if edit.end <= last {
            let new_text = if edit.replacement.is_empty() {
                String::new()
            } else {
                format!("{joined}\n")
            };
            (line_start(edit.start), line_start(edit.end), new_text)
        } else if edit.replacement.is_empty() {
            // Removing the last lines also removes the newline before them.
            let start = match edit.start.checked_sub(1) {
                Some(previous) => line_end(previous),
                None => line_start(0),
            };
            (start, line_end(last), String::new())
        } else if edit.start > last {
            (line_end(last), line_end(last), format!("\n{joined}"))
        } else {
            (line_start(edit.start), line_end(last), joined)
        };
        edits.push(TextEdit {
            range: Range { start, end },
            new_text,
        });
    }
    edits
}
