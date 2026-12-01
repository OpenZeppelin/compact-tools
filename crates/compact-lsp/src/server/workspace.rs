//! Workspace scanning and file discovery.

use std::collections::HashSet;
use std::io;
use std::path::PathBuf;

/// Recursively find all .compact files in a directory. A directory reached
/// again through a symlink is not scanned twice.
pub fn find_compact_files(root: &str) -> io::Result<Vec<String>> {
    let mut files = Vec::new();
    let mut visited = HashSet::new();
    find_compact_files_recursive(root, &mut files, &mut visited)?;
    Ok(files)
}

fn find_compact_files_recursive(
    dir: &str,
    files: &mut Vec<String>,
    visited: &mut HashSet<PathBuf>,
) -> io::Result<()> {
    if !visited.insert(std::fs::canonicalize(dir)?) {
        return Ok(());
    }
    let entries = std::fs::read_dir(dir)?;

    for entry in entries {
        let entry = entry?;
        let path = entry.path();

        if path.is_dir() {
            // Skip hidden directories and common non-source directories
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if !name.starts_with('.') && name != "node_modules" && name != "target" {
                find_compact_files_recursive(path.to_str().unwrap_or(""), files, visited)?;
            }
        } else if path.extension().map(|e| e == "compact").unwrap_or(false)
            // Hidden files include the server's own compiler temp inputs;
            // they must never be scanned as sources.
            && !path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("")
                .starts_with('.')
            && let Some(path_str) = path.to_str()
        {
            files.push(path_str.to_string());
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests;
