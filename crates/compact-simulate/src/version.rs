//! Reads the embedded package's version. `build.rs` includes this file.

use std::error::Error;

/// The `version` of a `package.json`. It must be ASCII graphic characters only, since the
/// build script prints it in a one-line cargo directive.
pub(crate) fn package_version(package_json: &str) -> Result<String, Box<dyn Error>> {
    let package: serde_json::Value = serde_json::from_str(package_json)?;
    let version = package["version"].as_str().unwrap_or_default();
    if version.is_empty() || !version.bytes().all(|byte| byte.is_ascii_graphic()) {
        return Err(format!("unusable `version` in package.json: {version:?}").into());
    }
    Ok(version.to_owned())
}

#[cfg(test)]
mod tests {
    use super::package_version;

    #[test]
    fn a_version_is_read_as_written() {
        for version in ["0.7.0", "0.8.0-beta.1", "1.0.0+build.5"] {
            let package = serde_json::json!({ "version": version }).to_string();
            assert_eq!(package_version(&package).unwrap(), version);
        }
    }

    #[test]
    fn a_version_that_could_add_a_cargo_directive_or_control_a_terminal_is_refused() {
        for version in [
            "0.7.0\ncargo::error=x",
            "0.7.0\r",
            "\u{1b}[31m0.7.0",
            "0.7.0 ",
            "0.7.0é",
        ] {
            let package = serde_json::json!({ "version": version }).to_string();
            let error = package_version(&package).unwrap_err().to_string();
            assert_eq!(
                error,
                format!("unusable `version` in package.json: {version:?}")
            );
        }
    }

    #[test]
    fn a_missing_empty_or_non_string_version_is_refused() {
        for package in ["{}", r#"{"version":""}"#, r#"{"version":7}"#] {
            let error = package_version(package).unwrap_err().to_string();
            assert_eq!(error, "unusable `version` in package.json: \"\"");
        }
    }
}
