//! What a subcommand runs over: the resolved config plus the file list.

use std::path::{Component, Path, PathBuf};

use globset::GlobSet;
use thiserror::Error;

use crate::config::{Config, ConfigError, discover as discover_config};
use crate::discover::{self, DiscoverError};

#[derive(Debug, Error)]
pub enum TargetError {
    #[error(transparent)]
    Config(#[from] ConfigError),
    #[error(transparent)]
    Discover(#[from] DiscoverError),
}

/// The config and the files it selects, shared by every subcommand.
pub struct Target {
    pub config: Config,
    /// The config file in play, given or found; `None` when the defaults apply.
    pub config_path: Option<PathBuf>,
    pub files: Vec<PathBuf>,
    /// Directory the config's own relative paths and globs are anchored at.
    pub base: PathBuf,
}

/// Resolves the config and the file list for one run.
///
/// An explicit `config_path` is a shareable preset, so glob discovery stays anchored at
/// `cwd`; a config found by walking upward anchors discovery at its own directory.
/// # Errors
/// Returns an error when the config is unreadable or a path cannot be walked.
pub fn resolve(
    paths: &[PathBuf],
    config_path: Option<&Path>,
    cwd: &Path,
) -> Result<Target, TargetError> {
    let (config, source, base, found) = match config_path {
        Some(path) => (
            Config::load(path)?,
            path.to_owned(),
            cwd.to_owned(),
            Some(path.to_owned()),
        ),
        None => match discover_config(cwd) {
            Some(path) => {
                let base = path.parent().unwrap_or(cwd).to_owned();
                (Config::load(&path)?, path.clone(), base, Some(path))
            }
            None => (
                Config::default(),
                PathBuf::from("<defaults>"),
                cwd.to_owned(),
                None,
            ),
        },
    };

    let exclude = config.exclude_set(&source)?;
    let files = if paths.is_empty() {
        let include = config.include_set(&source)?;
        let files = discover::from_globs(&base, &include, &exclude)?;
        if config.include == Config::default().include {
            without_generated(files, &base, found.as_deref())
        } else {
            files
        }
    } else {
        let paths = absolute_paths(paths, cwd);
        discover::from_paths(&paths, &base, &exclude)?
    };

    let files = files.iter().map(|path| display_path(path, cwd)).collect();
    Ok(Target {
        config,
        config_path: found,
        files,
        base,
    })
}

/// The default include minus what `compact-mock` writes or includes: fragments and every
/// file under `<test_dir>/artifacts` (`[mock].test_dir`, default `{dir}/test`).
fn without_generated(files: Vec<PathBuf>, base: &Path, config: Option<&Path>) -> Vec<PathBuf> {
    let tail = artifacts_tail(config);
    files
        .into_iter()
        .filter(|file| !is_generated(file, base, &tail))
        .collect()
}

/// The `<test_dir>/artifacts` segments `compact-mock` writes under.
fn artifacts_tail(config: Option<&Path>) -> Vec<String> {
    let mut tail = config
        .and_then(compact_mock::config::mock_test_tail)
        .unwrap_or_else(|| vec!["test".to_owned()]);
    tail.push("artifacts".to_owned());
    tail
}

/// Whether `file` is a fragment or sits under the `tail` segments below `base`.
fn is_generated(file: &Path, base: &Path, tail: &[String]) -> bool {
    let fragment = file
        .file_name()
        .is_some_and(|name| name.to_string_lossy().ends_with(".fragment.compact"));
    let segments: Vec<String> = file
        .strip_prefix(base)
        .unwrap_or(file)
        .iter()
        .map(|segment| segment.to_string_lossy().into_owned())
        .collect();
    fragment || segments.windows(tail.len()).any(|window| window == tail)
}

/// The files a found config's own walk selects, compiled once so each file is one match.
#[derive(Clone, Debug)]
pub(crate) struct Selection {
    base: PathBuf,
    include: GlobSet,
    exclude: GlobSet,
    /// The artifacts tail, `None` when a custom `include` turns the generated filter off.
    generated: Option<Vec<String>>,
}

impl Selection {
    /// The selection of the config at `config_path`, anchored at its directory the way a
    /// run that found it by walking upward is. A relative path is taken from the working
    /// directory.
    pub(crate) fn new(config: &Config, config_path: &Path) -> Result<Self, ConfigError> {
        let config_path = normalize(&absolute(config_path));
        let base = config_path
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_default();
        let generated = (config.include == Config::default().include)
            .then(|| artifacts_tail(Some(&config_path)));
        Ok(Self {
            include: config.include_set(&config_path)?,
            exclude: config.exclude_set(&config_path)?,
            base,
            generated,
        })
    }

    /// Whether `check` with no path arguments would lint `file`. A relative `file` is
    /// taken from the working directory.
    pub(crate) fn selects(&self, file: &Path) -> bool {
        let file = normalize(&absolute(file));
        let Ok(relative) = file.strip_prefix(&self.base) else {
            return false;
        };
        discover::is_compact(&file)
            && !discover::under_skipped_dir(relative)
            && self.include.is_match(relative)
            && !self.exclude.is_match(relative)
            && !self
                .generated
                .as_ref()
                .is_some_and(|tail| is_generated(&file, &self.base, tail))
            && !through_symlink(&self.base, relative)
    }
}

/// Whether a component of `relative` below `base` is a symlink, which the walk does not
/// follow. A path that does not exist yet passes.
fn through_symlink(base: &Path, relative: &Path) -> bool {
    let mut path = base.to_owned();
    relative.iter().any(|component| {
        path.push(component);
        std::fs::symlink_metadata(&path).is_ok_and(|metadata| metadata.file_type().is_symlink())
    })
}

/// `path` joined to the working directory when relative; as is when that is unknown.
fn absolute(path: &Path) -> PathBuf {
    std::path::absolute(path).unwrap_or_else(|_| path.to_owned())
}

/// Discovery matches the exclude globs against paths relative to the config's
/// directory, so a CLI path has to be anchored at `cwd` and normalized first: a bare
/// `archive` given from a subdirectory, or `./archive`, would otherwise never match
/// `contracts/archive/**`.
fn absolute_paths(paths: &[PathBuf], cwd: &Path) -> Vec<PathBuf> {
    paths
        .iter()
        .map(|path| normalize(&cwd.join(path)))
        .collect()
}

/// Resolves `.` and `..` lexically, so two spellings of one path compare equal.
///
/// A `..` with nothing to cancel is kept, so a relative path that climbs out of its own
/// directory still points where it did.
pub(crate) fn normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => match out.components().next_back() {
                Some(Component::Normal(_)) => {
                    out.pop();
                }
                Some(Component::RootDir | Component::Prefix(_)) => {}
                _ => out.push(Component::ParentDir),
            },
            other => out.push(other),
        }
    }
    out
}

/// Paths under the working directory print relative to it; anything else prints as is.
fn display_path(path: &Path, cwd: &Path) -> PathBuf {
    path.strip_prefix(cwd).unwrap_or(path).to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_relative_path_is_anchored_at_the_working_directory() {
        let resolved = absolute_paths(&[PathBuf::from("archive")], Path::new("/repo/contracts"));

        assert_eq!(resolved, vec![PathBuf::from("/repo/contracts/archive")]);
    }

    #[test]
    fn an_absolute_path_is_left_alone() {
        let resolved = absolute_paths(&[PathBuf::from("/elsewhere/X.compact")], Path::new("/repo"));

        assert_eq!(resolved, vec![PathBuf::from("/elsewhere/X.compact")]);
    }

    #[test]
    fn current_and_parent_components_are_resolved() {
        let resolved = absolute_paths(
            &[
                PathBuf::from("./archive"),
                PathBuf::from("../contracts/archive"),
                PathBuf::from("/repo/contracts/./live/../archive"),
            ],
            Path::new("/repo/contracts"),
        );

        assert_eq!(resolved, vec![PathBuf::from("/repo/contracts/archive"); 3]);
    }

    #[test]
    fn normalize_keeps_a_parent_it_cannot_cancel() {
        assert_eq!(
            normalize(Path::new("../mocks/./Ownable.compact")),
            PathBuf::from("../mocks/Ownable.compact")
        );
        assert_eq!(normalize(Path::new("/..")), PathBuf::from("/"));
    }
}
