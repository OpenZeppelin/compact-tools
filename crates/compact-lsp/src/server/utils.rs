//! Text analysis utilities.

use lsp_types::{Position, Range};

use super::validation::is_identifier_char;

/// Convert an LSP UTF-16 character offset into a `char` index in `line`.
fn utf16_to_char_index(line: &str, character: u32) -> usize {
    let mut utf16 = 0usize;
    for (char_index, ch) in line.chars().enumerate() {
        if utf16 >= character as usize {
            return char_index;
        }
        utf16 += ch.len_utf16();
    }
    line.chars().count()
}

/// Convert a `char` index in `line` into an LSP UTF-16 character offset.
fn char_index_to_utf16(line: &str, char_index: usize) -> u32 {
    line.chars()
        .take(char_index)
        .map(char::len_utf16)
        .sum::<usize>() as u32
}

/// Line `line` of `content`, breaking at `\r\n`, `\r` or `\n` as the document
/// rope does.
pub fn line_at(content: &str, line: u32) -> Option<&str> {
    let mut rest = content;
    for _ in 0..line {
        let end = rest.find(['\r', '\n'])?;
        let terminator = if rest[end..].starts_with("\r\n") {
            2
        } else {
            1
        };
        rest = &rest[end + terminator..];
    }
    let end = rest.find(['\r', '\n']).unwrap_or(rest.len());
    Some(&rest[..end])
}

/// Whether `content` has a `\r` that is not part of `\r\n`. The parser counts
/// lines at `\n` only, so its ranges disagree with the document there.
pub fn has_lone_carriage_return(content: &str) -> bool {
    content
        .match_indices('\r')
        .any(|(index, _)| !content[index + 1..].starts_with('\n'))
}

/// A parser position, whose lines break at `\n` only, as an LSP position in
/// `content`, whose lines break at `\r\n`, `\r` or `\n`.
pub fn parser_position_to_lsp(content: &str, position: Position) -> Position {
    let line_start = match position.line.checked_sub(1) {
        None => 0,
        Some(previous) => content
            .match_indices('\n')
            .nth(previous as usize)
            .map_or(content.len(), |(index, _)| index + 1),
    };
    let mut offset = line_start;
    let mut units = 0u32;
    for (index, ch) in content[line_start..].char_indices() {
        if units >= position.character || ch == '\n' {
            offset = line_start + index;
            break;
        }
        units += ch.len_utf16() as u32;
        offset = line_start + index + ch.len_utf8();
    }
    let before = &content[..offset];
    let mut line = 0u32;
    let mut start = 0;
    for (index, ch) in before.char_indices() {
        let breaks = ch == '\n' || (ch == '\r' && !content[index + 1..].starts_with('\n'));
        if breaks {
            line += 1;
            start = index + 1;
        }
    }
    Position {
        line,
        character: before[start..].encode_utf16().count() as u32,
    }
}

/// Get the word (identifier) at a given position in the source.
pub fn get_word_at_position(content: &str, line: u32, character: u32) -> Option<String> {
    let line_content = line_at(content, line)?;

    // Find word boundaries (identifiers can contain a-z, A-Z, 0-9, _)
    let chars: Vec<char> = line_content.chars().collect();
    let char_idx = utf16_to_char_index(line_content, character);

    // Check if position is within bounds
    if char_idx > chars.len() {
        return None;
    }

    // Find start of word
    let mut start = char_idx;
    while start > 0 {
        let c = chars.get(start - 1)?;
        if is_identifier_char(*c) {
            start -= 1;
        } else {
            break;
        }
    }

    // Find end of word
    let mut end = char_idx;
    while end < chars.len() {
        let c = chars.get(end)?;
        if is_identifier_char(*c) {
            end += 1;
        } else {
            break;
        }
    }

    if start == end {
        return None;
    }

    Some(chars[start..end].iter().collect())
}

/// Get the range of the word at a given position.
pub fn get_word_range_at_position(content: &str, line: u32, character: u32) -> Option<Range> {
    let line_content = line_at(content, line)?;

    let chars: Vec<char> = line_content.chars().collect();
    let char_idx = utf16_to_char_index(line_content, character);
    if char_idx > chars.len() {
        return None;
    }

    // Find word boundaries
    let mut start = char_idx;
    while start > 0 {
        let c = chars.get(start - 1)?;
        if is_identifier_char(*c) {
            start -= 1;
        } else {
            break;
        }
    }

    let mut end = char_idx;
    while end < chars.len() {
        let c = chars.get(end)?;
        if is_identifier_char(*c) {
            end += 1;
        } else {
            break;
        }
    }

    if start == end {
        return None;
    }

    Some(Range {
        start: Position {
            line,
            character: char_index_to_utf16(line_content, start),
        },
        end: Position {
            line,
            character: char_index_to_utf16(line_content, end),
        },
    })
}

/// Get the function name from a call context (e.g., "func_name(" before cursor).
pub fn get_function_call_name(content: &str, line: u32, character: u32) -> Option<String> {
    let line_content = line_at(content, line)?;

    // Search backwards from cursor to find the opening paren
    let chars: Vec<char> = line_content.chars().collect();
    let mut idx = utf16_to_char_index(line_content, character);

    // First, find the opening paren of our call (handling nested parens)
    let mut paren_depth = 0;
    while idx > 0 {
        idx -= 1;
        match chars.get(idx) {
            Some(')') => paren_depth += 1,
            Some('(') => {
                if paren_depth == 0 {
                    // Found our opening paren - now get the identifier before it
                    break;
                }
                paren_depth -= 1;
            }
            _ => {}
        }
    }

    // Now idx points to '(' - search backwards for the function name
    if idx == 0 {
        return None;
    }

    // Skip any whitespace
    while idx > 0
        && chars
            .get(idx - 1)
            .map(|c| c.is_whitespace())
            .unwrap_or(false)
    {
        idx -= 1;
    }

    // Now find the identifier
    let end = idx;
    while idx > 0
        && chars
            .get(idx - 1)
            .map(|c| c.is_alphanumeric() || *c == '_')
            .unwrap_or(false)
    {
        idx -= 1;
    }

    if idx == end {
        return None;
    }

    Some(chars[idx..end].iter().collect())
}

/// Count commas before cursor position in a function call.
pub fn count_commas_before_cursor(content: &str, line: u32, character: u32) -> u32 {
    let Some(line_content) = line_at(content, line) else {
        return 0;
    };

    let chars: Vec<char> = line_content.chars().collect();
    let cursor_idx = utf16_to_char_index(line_content, character);
    let mut comma_count = 0;
    let mut paren_depth = 0;

    // Search backwards from cursor to find commas (not inside nested parens)
    let mut idx = cursor_idx;
    while idx > 0 {
        idx -= 1;
        match chars.get(idx) {
            Some(')') => paren_depth += 1,
            Some('(') => {
                if paren_depth == 0 {
                    // Found our function call's opening paren
                    break;
                }
                paren_depth -= 1;
            }
            Some(',') if paren_depth == 0 => comma_count += 1,
            _ => {}
        }
    }

    comma_count
}

/// Parse parameter strings from a detail string like "(a: Field, b: Field): ReturnType".
pub fn parse_params_from_detail(detail: &str) -> Vec<String> {
    // Extract content between first '(' and matching ')'
    let start = match detail.find('(') {
        Some(i) => i + 1,
        None => return vec![],
    };

    let end = match detail.find(')') {
        Some(i) => i,
        None => return vec![],
    };

    if start >= end {
        return vec![];
    }

    let params_str = &detail[start..end];
    if params_str.trim().is_empty() {
        return vec![];
    }

    // Split by comma, handling potential nested types
    params_str
        .split(',')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect()
}

/// Detect dot-completion context by scanning backwards from cursor.
///
/// Unlike `get_dot_access_variable` (which requires cursor immediately after the dot),
/// this handles partial identifiers after the dot (e.g., `round.inc|` returns `Some("round")`).
/// Works for both `round.|` and `round.inc|` positions.
/// Whether the cursor is in a `contract implements <Type>` declaration.
///
/// Used to offer contract types as completions. This is intentionally
/// text-based: while the type name is being typed the tree-sitter parse may be
/// incomplete, so the AST is not reliable here.
pub fn is_after_contract_implements(content: &str, line: u32, character: u32) -> bool {
    let Some(line_content) = line_at(content, line) else {
        return false;
    };
    let before: String = line_content
        .chars()
        .take(utf16_to_char_index(line_content, character))
        .collect();
    if before.contains(';') {
        return false;
    }
    before.trim_start().starts_with("contract implements")
}

pub fn detect_dot_context(content: &str, line: u32, character: u32) -> Option<String> {
    let line_content = line_at(content, line)?;

    let chars: Vec<char> = line_content.chars().collect();
    let char_idx = utf16_to_char_index(line_content, character);

    if char_idx > chars.len() {
        return None;
    }

    // Skip backwards over any partial identifier (e.g., the "inc" in "round.inc|")
    let mut idx = char_idx;
    while idx > 0 {
        let c = chars.get(idx - 1)?;
        if c.is_alphanumeric() || *c == '_' {
            idx -= 1;
        } else {
            break;
        }
    }

    // Now check if there's a dot
    if idx == 0 {
        return None;
    }
    if chars.get(idx - 1).copied() != Some('.') {
        return None;
    }
    let dot_idx = idx - 1;

    if dot_idx == 0 {
        return None;
    }

    // Scan backwards from before the dot over an expression base
    // (`w.token` → "w.token", `make()` → "make()", `items[0]` → "items[0]",
    // `id<T>()` → "id<T>()").
    let end = dot_idx;
    let mut start = end;
    while start > 0 {
        let c = *chars.get(start - 1)?;
        if c.is_alphanumeric() || matches!(c, '_' | '.' | '(' | ')' | '[' | ']' | '<' | '>') {
            start -= 1;
        } else {
            break;
        }
    }

    if start == end {
        return None;
    }

    let path: String = chars[start..end].iter().collect();
    let path = path.trim_start_matches('.').to_string();
    if path.is_empty() { None } else { Some(path) }
}

/// Get the variable name before a dot at the cursor position.
///
/// If the cursor is right after `round.`, this returns `Some("round")`.
pub fn get_dot_access_variable(content: &str, line: u32, character: u32) -> Option<String> {
    let line_content = line_at(content, line)?;

    let chars: Vec<char> = line_content.chars().collect();
    let char_idx = utf16_to_char_index(line_content, character);

    if char_idx == 0 {
        return None;
    }

    // The character before the cursor should be '.'
    let dot_idx = char_idx - 1;
    if chars.get(dot_idx).copied() != Some('.') {
        return None;
    }

    if dot_idx == 0 {
        return None;
    }

    // Scan backwards from before the dot over an expression base
    // (`w.token.` → "w.token", `make().` → "make()", `items[0].` → "items[0]",
    // `id<T>().` → "id<T>()").
    let end = dot_idx;
    let mut start = end;
    while start > 0 {
        let c = *chars.get(start - 1)?;
        if c.is_alphanumeric() || matches!(c, '_' | '.' | '(' | ')' | '[' | ']' | '<' | '>') {
            start -= 1;
        } else {
            break;
        }
    }

    if start == end {
        return None;
    }

    let path: String = chars[start..end].iter().collect();
    let path = path.trim_start_matches('.').to_string();
    if path.is_empty() { None } else { Some(path) }
}

#[cfg(test)]
mod tests;
