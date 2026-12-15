//! Measuring a circuit's proving key size and row count with `compact compile`.
//!
//! `k` and `rows` reach only the compiler's terminal progress output, so the compile runs
//! under a pty and the transcript is parsed. Results go to the `circuit-info.json` the
//! TypeScript builder writes in a contract's artifact directory, in the same shape.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use compact_toolchain::circuit_info::{self, CircuitInfo, CircuitInfoError};
use compact_toolchain::command::compile_argv;
use compact_toolchain::pty::{self, PtyError};
use compact_toolchain::transcript;
use serde::{Deserialize, Serialize};
use thiserror::Error;
use walkdir::WalkDir;

/// One circuit of the `circuit-info.json` list.
pub use compact_toolchain::circuit_info::Circuit as Measurement;
pub use compact_toolchain::transcript::{clean, tail};

#[cfg(test)]
use compact_toolchain::circuit_info::civil_date;

/// One contract's measurements, beside the compiler's own output in its artifact directory.
pub const ARTIFACT_FILE_NAME: &str = circuit_info::FILE_NAME;

/// The compiler's own report of the circuits it built, under the artifacts directory.
const CONTRACT_INFO_PATH: [&str; 2] = ["compiler", "contract-info.json"];

/// A dependency tree carries its own artifacts, so the search never descends into one.
const SKIPPED_DIR: &str = "node_modules";

/// Compiler-output lines kept in a failure report.
const TAIL_LINES: usize = 20;

#[derive(Debug, Error)]
pub enum MeasureError {
    #[error("cannot run `{binary}` under a pty")]
    Spawn {
        binary: String,
        #[source]
        source: Box<dyn std::error::Error + Send + Sync + 'static>,
    },
    #[error("cannot read the compiler output for {file}")]
    Transcript {
        file: PathBuf,
        #[source]
        cause: std::io::Error,
    },
    #[error("compiling {file} failed:\n{tail}")]
    Compile { file: PathBuf, tail: String },
    #[error("compiling {file} printed no measurement for {circuits}")]
    Silent { file: PathBuf, circuits: String },
    #[error("cannot read {path}")]
    Read {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("cannot write {path}")]
    Write {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("cannot parse {path}")]
    Parse {
        path: PathBuf,
        #[source]
        source: serde_json::Error,
    },
    #[error(
        "no measurement for {file} at {path}; compile it, or run fill-constraints without --no-compile"
    )]
    CacheMiss { file: PathBuf, path: PathBuf },
    #[error("several artifact directories are named {stem}: {}", list(paths))]
    AmbiguousArtifact { stem: String, paths: Vec<PathBuf> },
    #[error(
        "{path} measured {recorded}, not {}; another contract has this file name, or the source root differs (`constraints.source_root`)",
        file.display()
    )]
    ForeignArtifact {
        path: PathBuf,
        recorded: String,
        file: PathBuf,
    },
    #[error(
        "{path} measured {recorded}, which names {}; rename one of them or set `constraints.source_root`",
        list(files)
    )]
    AmbiguousSource {
        path: PathBuf,
        recorded: String,
        files: Vec<PathBuf>,
    },
}

/// Paths as one comma-separated line, for an error message.
fn list(paths: &[PathBuf]) -> String {
    paths
        .iter()
        .map(|path| path.display().to_string())
        .collect::<Vec<_>>()
        .join(", ")
}

/// Rebuilds a toolchain error as the matching variant, so the cause chain stays one deep.
fn info_error(error: CircuitInfoError) -> MeasureError {
    match error {
        CircuitInfoError::Read { path, source } => MeasureError::Read { path, source },
        CircuitInfoError::Write { path, source } => MeasureError::Write { path, source },
        CircuitInfoError::Parse { path, source } => MeasureError::Parse { path, source },
    }
}

/// One circuit's measured constraints.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct Constraints {
    pub k: u32,
    pub rows: u32,
}

impl Constraints {
    /// The annotation value, the one spelling `check` accepts.
    #[must_use]
    pub fn value(self) -> String {
        format!("k={}, rows={}", self.k, self.rows)
    }
}

impl From<&Measurement> for Constraints {
    fn from(measurement: &Measurement) -> Self {
        Self {
            k: measurement.k,
            rows: measurement.rows,
        }
    }
}

/// The compiler's circuit list; only `proof` circuits carry constraints.
#[derive(Debug, Deserialize)]
struct ContractInfo {
    #[serde(default)]
    circuits: Vec<ContractCircuit>,
}

#[derive(Debug, Deserialize)]
struct ContractCircuit {
    name: String,
    #[serde(default = "proves")]
    proof: bool,
}

/// An absent `proof` flag predates the field, when every circuit was proved.
const fn proves() -> bool {
    true
}

/// One `compact compile` invocation, reused for every source in a run.
pub struct Compiler {
    pub binary: OsString,
    /// Toolchain version passed as `+<version>`.
    pub version: Option<String>,
    /// Where each source's output directory is created.
    pub artifacts: PathBuf,
    /// The child's working directory, so a relative source path resolves as it reads.
    pub cwd: PathBuf,
}

impl Compiler {
    /// Compiles one source and returns the circuits the compiler measured.
    /// # Errors
    /// Returns an error when the binary cannot run, the compile fails, or the
    /// artifacts cannot be read.
    pub fn measure(&self, source: &Path) -> Result<Vec<Measurement>, MeasureError> {
        let output = self.artifacts.join(stem(source));
        std::fs::create_dir_all(&output).map_err(|cause| MeasureError::Write {
            path: output.clone(),
            source: cause,
        })?;

        let (status, raw) = self.spawn(source, &output)?;
        let cleaned = clean(&raw);
        if status != 0 {
            return Err(MeasureError::Compile {
                file: source.to_owned(),
                tail: tail(&cleaned, TAIL_LINES),
            });
        }

        let mut measured = parse(&cleaned);
        if let Some(proved) = proved_circuits(&output)? {
            let silent: Vec<&str> = proved
                .iter()
                .filter(|name| {
                    !measured
                        .iter()
                        .any(|measurement| &measurement.name == *name)
                })
                .map(String::as_str)
                .collect();
            if !silent.is_empty() {
                return Err(MeasureError::Silent {
                    file: source.to_owned(),
                    circuits: silent.join(", "),
                });
            }
            measured.retain(|measurement| proved.contains(&measurement.name));
        }
        Ok(measured)
    }

    /// Runs the compile under a pty and returns its exit code and raw transcript. A child
    /// killed by a signal exits 1.
    fn spawn(&self, source: &Path, output: &Path) -> Result<(i32, String), MeasureError> {
        let argv = compile_argv(
            self.version.as_deref(),
            &[] as &[&OsStr],
            source.as_os_str(),
            output.as_os_str(),
        );
        let finished = pty::run(&self.binary, &argv, &self.cwd).map_err(|error| match error {
            PtyError::Spawn {
                binary,
                source: cause,
            } => MeasureError::Spawn {
                binary,
                source: cause,
            },
            PtyError::Read { source: cause, .. } => MeasureError::Transcript {
                file: source.to_owned(),
                cause,
            },
        })?;
        Ok((finished.code, finished.transcript))
    }
}

/// The names of the circuits the compiler proved, or `None` without a contract report.
fn proved_circuits(output: &Path) -> Result<Option<Vec<String>>, MeasureError> {
    let path = CONTRACT_INFO_PATH
        .iter()
        .fold(output.to_owned(), |path, segment| path.join(segment));
    if !path.is_file() {
        return Ok(None);
    }

    let text = std::fs::read_to_string(&path).map_err(|source| MeasureError::Read {
        path: path.clone(),
        source,
    })?;
    let info: ContractInfo =
        serde_json::from_str(&text).map_err(|source| MeasureError::Parse { path, source })?;

    Ok(Some(
        info.circuits
            .into_iter()
            .filter(|circuit| circuit.proof)
            .map(|circuit| circuit.name)
            .collect(),
    ))
}

/// A source's artifact file, in the directory the compiler writes for it.
#[must_use]
pub fn artifact_path(artifacts: &Path, source: &Path) -> PathBuf {
    artifacts.join(stem(source)).join(ARTIFACT_FILE_NAME)
}

/// Finds a source's artifact file: its own directory first, then a search of the tree.
///
/// A hierarchical build nests the contract directory under the subdirectory it was
/// compiled from.
/// # Errors
/// Returns an error when no directory under `artifacts` holds the file, or several do.
pub fn locate(artifacts: &Path, source: &Path) -> Result<PathBuf, MeasureError> {
    let flat = artifact_path(artifacts, source);
    if flat.is_file() {
        return Ok(flat);
    }

    let mut nested = search(artifacts, &stem(source));
    if nested.len() > 1 {
        return Err(MeasureError::AmbiguousArtifact {
            stem: stem(source),
            paths: nested,
        });
    }
    nested.pop().ok_or_else(|| MeasureError::CacheMiss {
        file: source.to_owned(),
        path: flat,
    })
}

/// Every artifact file under `artifacts` whose contract directory is named `stem`.
fn search(artifacts: &Path, stem: &str) -> Vec<PathBuf> {
    WalkDir::new(artifacts)
        .follow_links(false)
        .sort_by_file_name()
        .into_iter()
        .filter_entry(|entry| entry.depth() == 0 || entry.file_name() != SKIPPED_DIR)
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_dir() && entry.file_name() == OsStr::new(stem))
        .map(|entry| entry.path().join(ARTIFACT_FILE_NAME))
        .filter(|path| path.is_file())
        .collect()
}

/// Reads one contract's measurements from its artifact file.
/// # Errors
/// Returns an error when the file is unreadable or malformed.
pub fn read_artifact(path: &Path) -> Result<Vec<Measurement>, MeasureError> {
    circuit_info::read(path)
        .map(|info| info.circuits)
        .map_err(info_error)
}

/// Reads the measurements `path` holds for `file`, whose absolute path is `expected`.
///
/// An artifact records its source relative to one of `roots`: the linter writes it from the
/// config's directory, and the builder from its source root. It is taken as `file`'s only when
/// the recorded path, resolved against each root, names `file` and no other existing file.
/// # Errors
/// Returns an error when the file is unreadable or malformed, records no source or another
/// source, or records one that names two existing files.
pub fn read_artifact_for(
    path: &Path,
    file: &Path,
    expected: &Path,
    roots: &[PathBuf],
) -> Result<Vec<Measurement>, MeasureError> {
    let info = circuit_info::read(path).map_err(info_error)?;
    let named = claimants(&info.source, roots);
    if !named.iter().any(|candidate| candidate == expected) {
        return Err(MeasureError::ForeignArtifact {
            path: path.to_owned(),
            recorded: info.source,
            file: file.to_owned(),
        });
    }
    let existing: Vec<PathBuf> = named
        .into_iter()
        .filter(|candidate| candidate == expected || candidate.is_file())
        .collect();
    if existing.len() > 1 {
        return Err(MeasureError::AmbiguousSource {
            path: path.to_owned(),
            recorded: info.source,
            files: existing,
        });
    }
    Ok(info.circuits)
}

/// The files a recorded source may name: the path resolved against each root, with no `.` or
/// `..` part, each once. An empty one names none, since every writer records it:
/// compact-builder since v0.0.6, and this linter always.
fn claimants(recorded: &str, roots: &[PathBuf]) -> Vec<PathBuf> {
    if Path::new(recorded).is_absolute() {
        return vec![crate::target::normalize(Path::new(recorded))];
    }
    let relative: PathBuf = recorded
        .split(['/', '\\'])
        .filter(|part| !part.is_empty() && *part != ".")
        .collect();
    if relative.as_os_str().is_empty() {
        return Vec::new();
    }
    let mut named: Vec<PathBuf> = Vec::new();
    for root in roots {
        let path = crate::target::normalize(&root.join(&relative));
        if !named.contains(&path) {
            named.push(path);
        }
    }
    named
}

/// Writes one contract's measurements, replacing whatever the file held.
///
/// `recorded` is the compiled file's path as the artifact spells it.
/// # Errors
/// Returns an error when the directory or the file cannot be written.
pub fn write_artifact(
    artifacts: &Path,
    source: &Path,
    recorded: &str,
    measured: &[Measurement],
) -> Result<PathBuf, MeasureError> {
    let info = CircuitInfo {
        generated_at: timestamp(SystemTime::now()),
        source: recorded.to_owned(),
        circuits: measured.to_vec(),
    };
    circuit_info::write(&artifacts.join(stem(source)), &info).map_err(info_error)
}

/// The contract directory's name: the source's file stem.
fn stem(source: &Path) -> String {
    source
        .file_stem()
        .unwrap_or_else(|| OsStr::new("contract"))
        .to_string_lossy()
        .into_owned()
}

/// Every measured circuit in a cleaned transcript, sorted by name; the last row for a
/// name wins.
#[must_use]
pub fn parse(cleaned: &str) -> Vec<Measurement> {
    let mut measured = transcript::parse(cleaned);
    measured.sort_by(|left, right| left.name.cmp(&right.name));
    measured
}

/// An RFC 3339 UTC timestamp in whole seconds, so the milliseconds read `.000`.
fn timestamp(now: SystemTime) -> String {
    let seconds = now
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs());
    circuit_info::timestamp(UNIX_EPOCH + Duration::from_secs(seconds))
}

#[cfg(test)]
mod tests {
    use super::{
        ARTIFACT_FILE_NAME, MeasureError, Measurement, civil_date, claimants, clean, locate, parse,
        read_artifact, read_artifact_for, tail, timestamp, write_artifact,
    };
    use std::path::{Path, PathBuf};
    use std::time::{Duration, UNIX_EPOCH};

    /// A pty transcript of `compact compile … MockOwnable.compact`, trimmed to two frames.
    fn transcript() -> String {
        std::fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/fill-transcript/pty.txt"),
        )
        .expect("the captured transcript is readable")
    }

    fn measurement(name: &str, k: u32, rows: u32) -> Measurement {
        Measurement {
            name: name.to_owned(),
            k,
            rows,
        }
    }

    #[test]
    fn a_pty_transcript_yields_one_measurement_per_circuit() {
        let measured = parse(&clean(&transcript()));

        assert_eq!(
            measured,
            [
                measurement("_transferOwnership", 10, 598),
                measurement("_unsafeTransferOwnership", 13, 4868),
                measurement("_unsafeUncheckedTransferOwnership", 10, 595),
                measurement("assertOnlyOwner", 13, 4273),
                measurement("owner", 7, 74),
                measurement("renounceOwnership", 13, 4277),
                measurement("transferOwnership", 13, 4871),
            ]
        );
    }

    #[test]
    fn rows_sharing_one_line_each_yield_a_measurement() {
        let wrapped = std::fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("tests/fixtures/fill-transcript/pty-0.36.0.txt"),
        )
        .expect("the captured transcript is readable");
        let cleaned = clean(&wrapped);

        assert_eq!(cleaned.lines().count(), 2, "{cleaned}");
        assert_eq!(
            parse(&cleaned),
            [measurement("bump", 6, 31), measurement("read", 6, 34)]
        );
    }

    #[test]
    fn a_row_still_missing_a_field_does_not_hide_the_rows_after_it() {
        let line = "circuit \"bump\" (k=6) circuit \"read\" (k=6, rows=34) circuit \"bump\" (k=6, rows=31)";

        assert_eq!(
            parse(line),
            [measurement("bump", 6, 31), measurement("read", 6, 34)]
        );
    }

    #[test]
    fn the_last_line_for_a_name_wins_over_the_partial_frames_above_it() {
        let frames = "  circuit \"owner\" (k=7)\n  circuit \"owner\" (k=7, rows=9999)\n  circuit \"owner\" (k=7, rows=74)\n";

        assert_eq!(parse(frames), [measurement("owner", 7, 74)]);
    }

    #[test]
    fn escapes_and_redraws_leave_only_the_visible_text() {
        let raw = "\u{1b}[2K  circuit \"owner\" \u{1b}[32m|\u{1b}[0m   \r\u{1b}[2K  circuit \"owner\" (k=7, rows=74)\r\n";

        assert_eq!(clean(raw), "circuit \"owner\" (k=7, rows=74)\n");
    }

    #[test]
    fn a_line_without_both_fields_is_not_a_measurement() {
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

    /// Seeds `<artifacts>/<directory>/circuit-info.json` with one measured circuit.
    fn seed(artifacts: &Path, directory: &str) {
        let target = artifacts.join(directory);
        std::fs::create_dir_all(&target).expect("the tree is writable");
        std::fs::write(
            target.join(ARTIFACT_FILE_NAME),
            "{\n  \"generatedAt\": \"2026-01-01T00:00:00.000Z\",\n  \"source\": \"src/MockOwnable.compact\",\n  \"circuits\": [{ \"name\": \"owner\", \"k\": 7, \"rows\": 74 }]\n}\n",
        )
        .expect("the artifact is writable");
    }

    #[test]
    fn a_written_artifact_reads_back_with_the_source_it_records() {
        let directory = tempfile::tempdir().expect("a temporary directory is available");
        let source = Path::new("src/access/test/mocks/MockOwnable.compact");
        let written = [measurement("owner", 7, 74)];

        let path = write_artifact(
            directory.path(),
            source,
            "src/access/test/mocks/MockOwnable.compact",
            &written,
        )
        .expect("the artifact is writable");
        let text = std::fs::read_to_string(&path).expect("the artifact is readable");

        assert_eq!(path, directory.path().join("MockOwnable/circuit-info.json"));
        assert!(
            text.contains("\"source\": \"src/access/test/mocks/MockOwnable.compact\""),
            "{text}"
        );
        assert_eq!(
            read_artifact(&path).expect("the artifact parses"),
            written.to_vec()
        );
    }

    #[test]
    fn a_nested_contract_directory_is_found_by_its_stem() {
        let directory = tempfile::tempdir().expect("a temporary directory is available");
        seed(directory.path(), "access/MockOwnable");

        let found = locate(
            directory.path(),
            Path::new("src/access/test/mocks/MockOwnable.compact"),
        )
        .expect("the nested artifact is found");

        assert_eq!(
            found,
            directory
                .path()
                .join("access/MockOwnable/circuit-info.json")
        );
    }

    #[test]
    fn two_contract_directories_of_one_stem_are_ambiguous() {
        let directory = tempfile::tempdir().expect("a temporary directory is available");
        seed(directory.path(), "access/MockOwnable");
        seed(directory.path(), "token/MockOwnable");

        let error = locate(directory.path(), Path::new("MockOwnable.compact"))
            .expect_err("the stem names two directories");

        assert!(
            matches!(error, MeasureError::AmbiguousArtifact { ref stem, ref paths }
                if stem == "MockOwnable" && paths.len() == 2),
            "{error}"
        );
    }

    #[test]
    fn a_source_with_no_artifact_names_the_path_it_tried() {
        let directory = tempfile::tempdir().expect("a temporary directory is available");

        let error = locate(directory.path(), Path::new("src/Gone.compact"))
            .expect_err("nothing was compiled");

        assert!(
            error
                .to_string()
                .contains("Gone/circuit-info.json; compile it"),
            "{error}"
        );
    }

    #[test]
    fn a_recorded_source_names_one_file_under_each_root() {
        let roots = [PathBuf::from("/repo"), PathBuf::from("/repo/src")];
        let both = [
            PathBuf::from("/repo/access/test/mocks/MockOwnable.compact"),
            PathBuf::from("/repo/src/access/test/mocks/MockOwnable.compact"),
        ];

        assert_eq!(
            claimants("access/test/mocks/MockOwnable.compact", &roots),
            both
        );
        assert_eq!(
            claimants("./access\\test\\mocks\\MockOwnable.compact", &roots),
            both
        );
        assert_eq!(
            claimants("access/test/../test/mocks/MockOwnable.compact", &roots),
            both,
            "a recorded `..` is resolved"
        );
        assert_eq!(
            claimants("access/test/mocks/MockOwnable.compact", &roots[..1]),
            both[..1]
        );
        assert!(
            claimants("", &roots).is_empty(),
            "an artifact that records no source names no file"
        );
        assert!(
            claimants(".", &roots).is_empty(),
            "nor does one that records `.`"
        );
    }

    #[test]
    fn an_artifact_is_read_only_for_the_one_existing_file_it_names() {
        let tree = tempfile::tempdir().expect("a temporary directory is available");
        let root = tree.path().to_owned();
        let roots = [root.clone(), root.join("src")];
        let file = root.join("src/a/Vault.compact");
        std::fs::create_dir_all(file.parent().expect("the file has a directory"))
            .expect("the source directory is writable");
        std::fs::write(&file, "").expect("the source is writable");
        let artifact = root.join("circuit-info.json");
        let read = |source: &str| {
            std::fs::write(
                &artifact,
                format!("{{\"generatedAt\": \"\", \"source\": \"{source}\", \"circuits\": []}}"),
            )
            .expect("the artifact is writable");
            read_artifact_for(&artifact, Path::new("src/a/Vault.compact"), &file, &roots)
        };

        assert!(read("src/a/Vault.compact").is_ok());
        assert!(read("a/Vault.compact").is_ok(), "the builder's spelling");
        assert!(matches!(
            read("b/Vault.compact"),
            Err(MeasureError::ForeignArtifact { .. })
        ));
        assert!(matches!(
            read(""),
            Err(MeasureError::ForeignArtifact { .. })
        ));

        let twin = root.join("a/Vault.compact");
        std::fs::create_dir_all(twin.parent().expect("the twin has a directory"))
            .expect("the twin's directory is writable");
        std::fs::write(&twin, "").expect("the twin is writable");
        match read("a/Vault.compact") {
            Err(MeasureError::AmbiguousSource { files, .. }) => {
                assert_eq!(files, [twin, file.clone()]);
            }
            other => panic!("expected an ambiguous source, got {other:?}"),
        }
        assert!(
            read("src/a/Vault.compact").is_ok(),
            "a path that names only this file is still taken"
        );
    }

    #[test]
    fn a_timestamp_renders_as_utc_rfc_3339() {
        let moment = UNIX_EPOCH + Duration::from_hours(490_896);

        assert_eq!(timestamp(moment), "2026-01-01T00:00:00.000Z");
        assert_eq!(civil_date(0), (1970, 1, 1));
    }

    #[test]
    fn parse_sorts_measurements_by_name_whatever_the_transcript_order() {
        let rows = "circuit \"zeta\" (k=7, rows=74)\ncircuit \"alpha\" (k=9, rows=301)\ncircuit \"mid\" (k=8, rows=150)\n";

        assert_eq!(
            parse(rows),
            [
                measurement("alpha", 9, 301),
                measurement("mid", 8, 150),
                measurement("zeta", 7, 74),
            ]
        );
    }

    #[test]
    fn a_timestamp_with_milliseconds_still_renders_000() {
        assert_eq!(
            timestamp(UNIX_EPOCH + Duration::from_millis(1_234)),
            "1970-01-01T00:00:01.000Z"
        );
        assert_eq!(
            timestamp(UNIX_EPOCH + Duration::from_millis(86_399_999)),
            "1970-01-01T23:59:59.000Z"
        );
    }

    #[test]
    fn a_written_artifact_lists_circuits_by_name_with_a_whole_second_timestamp() {
        let directory = tempfile::tempdir().expect("a temporary directory is available");
        let measured = parse(&clean(
            "  circuit \"zeta\" (k=7, rows=74)\r\n  circuit \"alpha\" (k=9, rows=301)\r\n",
        ));

        let path = write_artifact(
            directory.path(),
            Path::new("src/Two.compact"),
            "src/Two.compact",
            &measured,
        )
        .expect("the artifact is writable");
        let text = std::fs::read_to_string(&path).expect("the artifact is readable");
        let key = "\"generatedAt\": \"";
        let start = text.find(key).expect("a generatedAt key") + key.len();
        let stamp = &text[start..start + 24];

        assert_eq!(&stamp[19..], ".000Z", "{text}");
        assert_eq!(
            text.replacen(stamp, "<generatedAt>", 1),
            "{\n  \"generatedAt\": \"<generatedAt>\",\n  \"source\": \"src/Two.compact\",\n  \"circuits\": [\n    {\n      \"name\": \"alpha\",\n      \"k\": 9,\n      \"rows\": 301\n    },\n    {\n      \"name\": \"zeta\",\n      \"k\": 7,\n      \"rows\": 74\n    }\n  ]\n}\n"
        );
    }
}
