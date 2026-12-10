//! `circuit-info.json`: one contract's measured circuits, in its artifact directory.

use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use thiserror::Error;

pub const FILE_NAME: &str = "circuit-info.json";

/// One measured circuit.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct Circuit {
    pub name: String,
    pub k: u32,
    pub rows: u32,
}

/// The file's shape. Key order on disk: `generatedAt`, `source`, `circuits`.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
pub struct CircuitInfo {
    #[serde(rename = "generatedAt")]
    pub generated_at: String,
    /// The compiled file, as its writer spelled it; the directory, not this, locates a source.
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub circuits: Vec<Circuit>,
}

#[derive(Debug, Error)]
pub enum CircuitInfoError {
    #[error("cannot read {path}")]
    Read {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("cannot write {path}")]
    Write {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("cannot parse {path}")]
    Parse {
        path: PathBuf,
        #[source]
        source: serde_json::Error,
    },
}

/// Creates `dir`, then replaces `dir/circuit-info.json` with pretty JSON and a trailing
/// newline. Returns the file path.
/// # Errors
/// `Write` naming `dir` when it cannot be created, `Parse` naming the file when
/// serialization fails, `Write` naming the file when it cannot be written.
pub fn write(dir: &Path, info: &CircuitInfo) -> Result<PathBuf, CircuitInfoError> {
    std::fs::create_dir_all(dir).map_err(|source| CircuitInfoError::Write {
        path: dir.to_owned(),
        source,
    })?;

    let path = dir.join(FILE_NAME);
    let mut text =
        serde_json::to_string_pretty(info).map_err(|source| CircuitInfoError::Parse {
            path: path.clone(),
            source,
        })?;
    text.push('\n');
    std::fs::write(&path, text).map_err(|source| CircuitInfoError::Write {
        path: path.clone(),
        source,
    })?;
    Ok(path)
}

/// # Errors
/// `Read` when the file cannot be read, `Parse` when it is not a [`CircuitInfo`].
pub fn read(path: &Path) -> Result<CircuitInfo, CircuitInfoError> {
    let text = std::fs::read_to_string(path).map_err(|source| CircuitInfoError::Read {
        path: path.to_owned(),
        source,
    })?;
    serde_json::from_str(&text).map_err(|source| CircuitInfoError::Parse {
        path: path.to_owned(),
        source,
    })
}

/// `YYYY-MM-DDTHH:MM:SS.mmmZ` in UTC. A time before the epoch renders as the epoch.
#[must_use]
pub fn timestamp(now: SystemTime) -> String {
    let (seconds, millis) = now
        .duration_since(UNIX_EPOCH)
        .map_or((0, 0), |since| (since.as_secs(), since.subsec_millis()));
    let (days, rest) = (seconds / 86_400, seconds % 86_400);
    let (year, month, day) = civil_date(i64::try_from(days).unwrap_or(0));

    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{millis:03}Z",
        rest / 3600,
        (rest % 3600) / 60,
        rest % 60
    )
}

/// Days since the epoch to `(year, month, day)`, by Howard Hinnant's `civil_from_days`.
#[must_use]
pub fn civil_date(days: i64) -> (i64, i64, i64) {
    let shifted = days + 719_468;
    let era = shifted.div_euclid(146_097);
    let day_of_era = shifted.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted_month = (5 * day_of_year + 2) / 153;

    let day = day_of_year - (153 * shifted_month + 2) / 5 + 1;
    let month = if shifted_month < 10 {
        shifted_month + 3
    } else {
        shifted_month - 9
    };
    (year + i64::from(month <= 2), month, day)
}

#[cfg(test)]
mod tests {
    use super::{
        Circuit, CircuitInfo, CircuitInfoError, FILE_NAME, civil_date, read, timestamp, write,
    };
    use std::time::{Duration, UNIX_EPOCH};

    fn info() -> CircuitInfo {
        CircuitInfo {
            generated_at: "2026-01-01T00:00:00.123Z".to_owned(),
            source: "src/Token.compact".to_owned(),
            circuits: vec![
                Circuit {
                    name: "zeta".to_owned(),
                    k: 7,
                    rows: 74,
                },
                Circuit {
                    name: "alpha".to_owned(),
                    k: 6,
                    rows: 31,
                },
            ],
        }
    }

    #[test]
    fn a_written_file_has_the_keys_in_order_and_reads_back() {
        let directory = tempfile::tempdir().expect("a temporary directory is available");
        let dir = directory.path().join("artifacts/Token");

        let path = write(&dir, &info()).expect("the file is writable");
        let text = std::fs::read_to_string(&path).expect("the file is readable");

        assert_eq!(path, dir.join(FILE_NAME));
        assert_eq!(
            text,
            "{\n  \"generatedAt\": \"2026-01-01T00:00:00.123Z\",\n  \"source\": \"src/Token.compact\",\n  \"circuits\": [\n    {\n      \"name\": \"zeta\",\n      \"k\": 7,\n      \"rows\": 74\n    },\n    {\n      \"name\": \"alpha\",\n      \"k\": 6,\n      \"rows\": 31\n    }\n  ]\n}\n"
        );
        assert_eq!(read(&path).expect("the file parses"), info());
    }

    #[test]
    fn a_file_without_source_or_circuits_reads_as_empty() {
        let directory = tempfile::tempdir().expect("a temporary directory is available");
        let path = directory.path().join(FILE_NAME);
        std::fs::write(&path, "{\"generatedAt\": \"x\"}").expect("the file is writable");

        let read = read(&path).expect("the file parses");

        assert_eq!(read.source, "");
        assert!(read.circuits.is_empty());
    }

    #[test]
    fn a_missing_file_is_a_read_error_and_bad_json_a_parse_error() {
        let directory = tempfile::tempdir().expect("a temporary directory is available");
        let missing = directory.path().join("missing.json");
        let broken = directory.path().join("broken.json");
        std::fs::write(&broken, "{").expect("the file is writable");

        assert!(matches!(
            read(&missing),
            Err(CircuitInfoError::Read { ref path, .. }) if *path == missing
        ));
        assert!(matches!(
            read(&broken),
            Err(CircuitInfoError::Parse { ref path, .. }) if *path == broken
        ));
    }

    #[test]
    fn a_directory_that_cannot_be_created_is_a_write_error_naming_it() {
        let directory = tempfile::tempdir().expect("a temporary directory is available");
        let file = directory.path().join("file");
        std::fs::write(&file, "").expect("the file is writable");
        let dir = file.join("Token");

        assert!(matches!(
            write(&dir, &info()),
            Err(CircuitInfoError::Write { ref path, .. }) if *path == dir
        ));
    }

    #[test]
    fn a_timestamp_keeps_its_milliseconds() {
        let moment = UNIX_EPOCH + Duration::from_hours(490_896) + Duration::from_millis(45_678);

        assert_eq!(timestamp(moment), "2026-01-01T00:00:45.678Z");
    }

    #[test]
    fn a_time_before_the_epoch_renders_as_the_epoch() {
        let moment = UNIX_EPOCH - Duration::from_secs(1);

        assert_eq!(timestamp(moment), "1970-01-01T00:00:00.000Z");
    }

    #[test]
    fn civil_dates_cross_leap_days() {
        assert_eq!(civil_date(0), (1970, 1, 1));
        assert_eq!(civil_date(11_016), (2000, 2, 29));
        assert_eq!(civil_date(-1), (1969, 12, 31));
    }
}
