//! Node's `path.posix` rules, ported lexically: `/` is the only separator and nothing
//! touches the filesystem.
//!
//! The TypeScript tools built every input, artifact and match path with these, so a glob
//! holding `/` sees the same text here as it did there.

use std::path::{Path, PathBuf};

/// The file Node's `fs` opens for `path` from `cwd`. An empty `path` stays empty, so a
/// call on it fails with `ENOENT` as Node's did, never reading `cwd`.
#[must_use]
pub fn fs_path(cwd: &Path, path: &str) -> PathBuf {
    if path.is_empty() {
        PathBuf::new()
    } else {
        cwd.join(path)
    }
}

/// `path.posix.join`: empty parts dropped, the rest joined with `/` and normalized.
#[must_use]
pub fn join(parts: &[&str]) -> String {
    let kept: Vec<&str> = parts
        .iter()
        .copied()
        .filter(|part| !part.is_empty())
        .collect();
    if kept.is_empty() {
        return ".".to_owned();
    }
    normalize(&kept.join("/"))
}

/// `path.posix.normalize`: collapses `//`, `.` and `..`, keeping a trailing `/`.
#[must_use]
pub fn normalize(path: &str) -> String {
    if path.is_empty() {
        return ".".to_owned();
    }
    let absolute = path.starts_with('/');
    let trailing = path.ends_with('/');
    let body = normalize_string(path, !absolute);
    if body.is_empty() {
        return match (absolute, trailing) {
            (true, _) => "/".to_owned(),
            (false, true) => "./".to_owned(),
            (false, false) => ".".to_owned(),
        };
    }
    let mut out = String::with_capacity(body.len() + 2);
    if absolute {
        out.push('/');
    }
    out.push_str(&body);
    if trailing {
        out.push('/');
    }
    out
}

/// `path.posix.relative`, with `cwd` standing for `process.cwd()` when a side is relative.
#[must_use]
pub fn relative(from: &str, to: &str, cwd: &str) -> String {
    if from == to {
        return String::new();
    }
    let from = resolve(from, cwd);
    let to = resolve(to, cwd);
    if from == to {
        return String::new();
    }
    let (from, to) = (from.as_bytes(), to.as_bytes());
    let from_len = from.len() - 1;
    let to_len = to.len() - 1;
    let length = from_len.min(to_len);
    let mut last_common_sep: Option<usize> = None;
    let mut i = 0;
    while i < length {
        let code = from[1 + i];
        if code != to[1 + i] {
            break;
        }
        if code == b'/' {
            last_common_sep = Some(i);
        }
        i += 1;
    }
    if i == length {
        if to_len > length {
            if to[1 + i] == b'/' {
                return text(&to[2 + i..]);
            }
            if i == 0 {
                return text(&to[1 + i..]);
            }
        } else if from_len > length && (from[1 + i] == b'/' || i == 0) {
            last_common_sep = Some(i);
        }
    }
    let mut out = String::new();
    let start = last_common_sep.map_or(1, |sep| sep + 2);
    for index in start..=from.len() {
        if index == from.len() || from[index] == b'/' {
            out.push_str(if out.is_empty() { ".." } else { "/.." });
        }
    }
    let rest_start = last_common_sep.map_or(0, |sep| sep + 1);
    out.push_str(&text(&to[rest_start..]));
    out
}

/// `path.posix.dirname`.
#[must_use]
pub fn dirname(path: &str) -> &str {
    let bytes = path.as_bytes();
    if bytes.is_empty() {
        return ".";
    }
    let rooted = bytes[0] == b'/';
    let mut end = None;
    let mut matched_slash = true;
    for index in (1..bytes.len()).rev() {
        if bytes[index] == b'/' {
            if !matched_slash {
                end = Some(index);
                break;
            }
        } else {
            matched_slash = false;
        }
    }
    match end {
        None if rooted => "/",
        None => ".",
        Some(1) if rooted => "//",
        Some(end) => &path[..end],
    }
}

/// `path.posix.basename(file, ".compact")`.
#[must_use]
pub fn stem(file: &str) -> &str {
    basename(file, ".compact")
}

/// `path.posix.basename(path, suffix)` for a non-empty `suffix`.
fn basename<'a>(path: &'a str, suffix: &str) -> &'a str {
    let bytes = path.as_bytes();
    let suffix = suffix.as_bytes();
    if suffix.len() > bytes.len() {
        return basename_plain(path);
    }
    if suffix == bytes {
        return "";
    }
    let mut start = 0;
    let mut end: Option<usize> = None;
    let mut matched_slash = true;
    let mut suffix_index = Some(suffix.len() - 1);
    let mut first_non_slash_end: Option<usize> = None;
    for index in (0..bytes.len()).rev() {
        let code = bytes[index];
        if code == b'/' {
            if !matched_slash {
                start = index + 1;
                break;
            }
            continue;
        }
        if first_non_slash_end.is_none() {
            matched_slash = false;
            first_non_slash_end = Some(index + 1);
        }
        if let Some(at) = suffix_index {
            if code == suffix[at] {
                if at == 0 {
                    end = Some(index);
                    suffix_index = None;
                } else {
                    suffix_index = Some(at - 1);
                }
            } else {
                suffix_index = None;
                end = first_non_slash_end;
            }
        }
    }
    let end = match end {
        Some(end) if end == start => first_non_slash_end.unwrap_or(bytes.len()),
        Some(end) => end,
        None => bytes.len(),
    };
    &path[start..end]
}

/// `path.posix.basename(path)`.
fn basename_plain(path: &str) -> &str {
    let trimmed = path.trim_end_matches('/');
    if trimmed.is_empty() {
        return "";
    }
    trimmed.rsplit('/').next().unwrap_or(trimmed)
}

/// `path.posix.resolve(cwd, path)`, with no trailing `/`.
fn resolve(path: &str, cwd: &str) -> String {
    let joined = if path.starts_with('/') {
        path.to_owned()
    } else {
        format!("{cwd}/{path}")
    };
    let absolute = joined.starts_with('/');
    let body = normalize_string(&joined, !absolute);
    if absolute {
        format!("/{body}")
    } else if body.is_empty() {
        ".".to_owned()
    } else {
        body
    }
}

/// Node's `normalizeString`: resolves `.` and `..` segments, dropping empty ones. A `..`
/// above the start is kept only with `allow_above_root`.
fn normalize_string(path: &str, allow_above_root: bool) -> String {
    let bytes = path.as_bytes();
    let mut res = String::new();
    let mut last_segment_length = 0;
    let mut last_slash: isize = -1;
    let mut dots: isize = 0;
    let mut code = 0u8;
    for index in 0..=bytes.len() {
        if index < bytes.len() {
            code = bytes[index];
        } else if code == b'/' {
            break;
        } else {
            code = b'/';
        }
        let here = isize::try_from(index).expect("a path is shorter than isize::MAX");
        if code == b'/' {
            if last_slash == here - 1 || dots == 1 {
                // An empty or `.` segment.
            } else if dots == 2 {
                if res.len() < 2 || last_segment_length != 2 || !res.ends_with("..") {
                    if res.len() > 2 {
                        match res.rfind('/') {
                            None => {
                                res.clear();
                                last_segment_length = 0;
                            }
                            Some(at) => {
                                res.truncate(at);
                                last_segment_length =
                                    res.len() - res.rfind('/').map_or(0, |slash| slash + 1);
                            }
                        }
                        last_slash = here;
                        dots = 0;
                        continue;
                    } else if !res.is_empty() {
                        res.clear();
                        last_segment_length = 0;
                        last_slash = here;
                        dots = 0;
                        continue;
                    }
                }
                if allow_above_root {
                    res.push_str(if res.is_empty() { ".." } else { "/.." });
                    last_segment_length = 2;
                }
            } else {
                let from = usize::try_from(last_slash + 1).expect("the segment start is positive");
                if !res.is_empty() {
                    res.push('/');
                }
                res.push_str(&path[from..index]);
                last_segment_length = index - from;
            }
            last_slash = here;
            dots = 0;
        } else if code == b'.' && dots != -1 {
            dots += 1;
        } else {
            dots = -1;
        }
    }
    res
}

/// Bytes sliced at `/` boundaries of a `&str` are UTF-8.
fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

#[cfg(test)]
mod tests {
    use super::{dirname, join, normalize, relative, stem};

    // Every expected value below is the output of Node 24 `path.posix`.

    #[test]
    fn join_matches_node() {
        let cases: [(&[&str], &str); 22] = [
            (&["./src", "x"], "src/x"),
            (&["src/", "access"], "src/access"),
            (&["/abs", "../x"], "/x"),
            (&["a/../.."], ".."),
            (&["", "a", ""], "a"),
            (&["src", ""], "src"),
            (&["a/", ""], "a/"),
            (&["src", "../x"], "x"),
            (&["src", "a/b.compact"], "src/a/b.compact"),
            (&["/", ".."], "/"),
            (&["a", "/b"], "a/b"),
            (&[], "."),
            (&[""], "."),
            (
                &["../contracts/src/", "A.compact"],
                "../contracts/src/A.compact",
            ),
            (&["src/./a", "."], "src/a"),
            (&["a//b", "c/"], "a/b/c/"),
            (&["..", ".."], "../.."),
            (&[".", "."], "."),
            (&["artifacts", "a/b", "C"], "artifacts/a/b/C"),
            (&["out", "../x", "A"], "x/A"),
            (&["/abs/src/", "f.compact"], "/abs/src/f.compact"),
            (&["a/b/../../..", "c"], "../c"),
        ];
        for (parts, expected) in cases {
            assert_eq!(join(parts), expected, "join {parts:?}");
        }
    }

    #[test]
    fn normalize_matches_node() {
        let cases = [
            ("", "."),
            (".", "."),
            ("./", "./"),
            ("/", "/"),
            ("//", "/"),
            ("///a//b/", "/a/b/"),
            ("a/./b", "a/b"),
            ("a/../b", "b"),
            ("../a", "../a"),
            ("../../a/..", "../.."),
            ("a/..", "."),
            ("a/../", "./"),
            ("/..", "/"),
            ("/../a", "/a"),
            ("a/b/c/../../..", "."),
            (".a/..b/...", ".a/..b/..."),
            ("a/.../b", "a/.../b"),
        ];
        for (path, expected) in cases {
            assert_eq!(normalize(path), expected, "normalize {path:?}");
        }
    }

    #[test]
    fn relative_matches_node_with_cwd_tmp() {
        let cases = [
            ("src", "src/a/b.compact", "a/b.compact"),
            ("src", "src", ""),
            ("./src", "src/x.compact", "x.compact"),
            ("src/", "src/x", "x"),
            ("/abs/src", "/abs/src/a.compact", "a.compact"),
            ("src", "/root/w/src/a", "../../root/w/src/a"),
            ("/a/b", "/a", ".."),
            ("/a", "/ab", "../ab"),
            ("a", "b/c", "../b/c"),
            ("/", "/x", "x"),
            ("../up", "../up/a.compact", "a.compact"),
            ("src", "srcx/a", "../srcx/a"),
            ("/a/b/c", "/a/d", "../../d"),
        ];
        for (from, to, expected) in cases {
            assert_eq!(
                relative(from, to, "/tmp"),
                expected,
                "relative {from:?} {to:?}"
            );
        }
    }

    #[test]
    fn dirname_matches_node() {
        let cases = [
            ("a.compact", "."),
            ("a/b.compact", "a"),
            ("/a", "/"),
            ("/", "/"),
            ("", "."),
            ("a/b/", "a"),
            ("//a", "//"),
            ("a//b", "a/"),
            ("/a/b/c", "/a/b"),
        ];
        for (path, expected) in cases {
            assert_eq!(dirname(path), expected, "dirname {path:?}");
        }
    }

    #[test]
    fn stem_matches_node_basename_with_the_compact_suffix() {
        let cases = [
            ("A.compact", "A"),
            ("a/A.compact", "A"),
            ("X.mock.compact", "X.mock"),
            (".compact", ""),
            ("a/.compact", ".compact"),
            ("A", "A"),
            ("a/b/", "b"),
        ];
        for (file, expected) in cases {
            assert_eq!(stem(file), expected, "stem {file:?}");
        }
    }
}
