//! Unit tests for workspace file discovery.

use super::*;

fn touch(path: &std::path::Path) {
    std::fs::write(path, "").expect("write file");
}

#[test]
fn test_find_compact_files_discovers_nested() {
    let dir = tempfile::tempdir().expect("tempdir");
    touch(&dir.path().join("a.compact"));
    touch(&dir.path().join("notes.txt"));
    std::fs::create_dir(dir.path().join("nested")).expect("nested dir");
    touch(&dir.path().join("nested").join("c.compact"));

    let mut files = find_compact_files(dir.path()).expect("discover");
    files.sort();
    assert_eq!(files.len(), 2, "{files:?}");
    assert!(files.iter().any(|f| f.ends_with("a.compact")), "{files:?}");
    assert!(files.iter().any(|f| f.ends_with("c.compact")), "{files:?}");
}

#[test]
fn test_find_compact_files_skips_hidden_and_build_dirs() {
    let dir = tempfile::tempdir().expect("tempdir");
    touch(&dir.path().join("visible.compact"));
    for skipped in [".git", "node_modules", "target"] {
        let sub = dir.path().join(skipped);
        std::fs::create_dir(&sub).expect("skipped dir");
        touch(&sub.join("hidden.compact"));
    }

    let files = find_compact_files(dir.path()).expect("discover");
    assert_eq!(files.len(), 1, "{files:?}");
    assert!(files[0].ends_with("visible.compact"), "{files:?}");
}

#[test]
fn test_find_compact_files_visits_each_directory_once_through_symlink_cycles() {
    let dir = tempfile::tempdir().expect("tempdir");
    touch(&dir.path().join("main.compact"));
    let linked = tempfile::tempdir().expect("linked tempdir");
    touch(&linked.path().join("shared.compact"));
    std::os::unix::fs::symlink(dir.path(), dir.path().join("cycle")).expect("cycle link");
    std::os::unix::fs::symlink(linked.path(), dir.path().join("shared")).expect("dir link");
    std::os::unix::fs::symlink(linked.path(), dir.path().join("shared-again"))
        .expect("second dir link");

    let mut files = find_compact_files(dir.path()).expect("discover");
    files.sort();
    assert_eq!(files.len(), 2, "{files:?}");
    assert!(files[0].ends_with("main.compact"), "{files:?}");
    assert!(files[1].ends_with("shared.compact"), "{files:?}");
}

#[test]
fn test_find_compact_files_skips_an_unreadable_subdirectory() {
    use std::os::unix::fs::PermissionsExt;

    let dir = tempfile::tempdir().expect("tempdir");
    touch(&dir.path().join("kept.compact"));
    let locked = dir.path().join("locked");
    std::fs::create_dir(&locked).expect("locked dir");
    touch(&locked.join("hidden.compact"));
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o000)).expect("lock");

    let found = find_compact_files(dir.path());
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755)).expect("unlock");

    let files = found.expect("discover");
    assert_eq!(files.len(), 1, "{files:?}");
    assert!(files[0].ends_with("kept.compact"), "{files:?}");
}

#[test]
#[cfg_attr(
    target_os = "macos",
    ignore = "APFS rejects a file name that is not UTF-8"
)]
fn test_find_compact_files_descends_into_a_non_utf8_directory() {
    use std::os::unix::ffi::OsStrExt;

    let dir = tempfile::tempdir().expect("tempdir");
    let odd = dir
        .path()
        .join(std::ffi::OsStr::from_bytes(b"odd-\xff-name"));
    std::fs::create_dir(&odd).expect("non-UTF-8 dir");
    touch(&odd.join("inner.compact"));

    let files = find_compact_files(dir.path()).expect("discover");
    assert_eq!(files.len(), 1, "{files:?}");
    assert!(files[0].ends_with("inner.compact"), "{files:?}");
}

#[test]
fn test_find_compact_files_missing_root_is_error() {
    assert!(
        find_compact_files(std::path::Path::new("/definitely/not/a/real/directory-xyz")).is_err()
    );
}

/// Temporary compiler-input files live next to the source with a dot prefix;
/// they must never be indexed as workspace symbols or scanned as sources.
#[test]
fn test_find_compact_files_skips_hidden_files() {
    let dir = tempfile::tempdir().expect("tempdir");
    touch(&dir.path().join(".compact-lsp-temp-1234.compact"));

    let files = find_compact_files(dir.path()).expect("discover");
    assert!(
        files.is_empty(),
        "dot-prefixed files must be skipped: {files:?}"
    );
}
