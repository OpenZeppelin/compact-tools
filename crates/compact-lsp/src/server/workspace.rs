//! Workspace scanning and file discovery.

use std::collections::HashSet;
use std::io;
use std::path::{Path, PathBuf};

/// Recursively find all .compact files in a directory. A directory reached
/// again through a symlink is not scanned twice.
///
/// Only a root that cannot be read is an error; an unreadable directory or
/// entry below it is logged and skipped.
pub fn find_compact_files(root: &Path) -> io::Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    let mut visited = HashSet::new();
    visited.insert(std::fs::canonicalize(root)?);
    let entries = std::fs::read_dir(root)?;
    scan_entries(entries, &mut files, &mut visited);
    Ok(files)
}

fn find_compact_files_recursive(
    dir: &Path,
    files: &mut Vec<PathBuf>,
    visited: &mut HashSet<PathBuf>,
) -> io::Result<()> {
    if !visited.insert(std::fs::canonicalize(dir)?) {
        return Ok(());
    }
    scan_entries(std::fs::read_dir(dir)?, files, visited);
    Ok(())
}

fn scan_entries(
    entries: std::fs::ReadDir,
    files: &mut Vec<PathBuf>,
    visited: &mut HashSet<PathBuf>,
) {
    for entry in entries {
        let path = match entry {
            Ok(entry) => entry.path(),
            Err(e) => {
                tracing::warn!("Skipping an unreadable workspace entry: {}", e);
                continue;
            }
        };
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");

        if path.is_dir() {
            // Skip hidden directories and common non-source directories
            if !name.starts_with('.')
                && name != "node_modules"
                && name != "target"
                && let Err(e) = find_compact_files_recursive(&path, files, visited)
            {
                tracing::warn!("Skipping workspace directory {}: {}", path.display(), e);
            }
        } else if path.extension().is_some_and(|e| e == "compact")
            // Hidden files include the server's own compiler temp inputs;
            // they must never be scanned as sources.
            && !name.starts_with('.')
        {
            files.push(path);
        }
    }
}

#[cfg(test)]
mod tests;
