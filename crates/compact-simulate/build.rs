//! Passes the embedded package's version to the crate, so a release of the package needs
//! no edit here.

use std::error::Error;

const PACKAGE_JSON: &str = "../../packages/simulator/package.json";

fn main() -> Result<(), Box<dyn Error>> {
    println!("cargo::rerun-if-changed={PACKAGE_JSON}");
    let text = std::fs::read_to_string(PACKAGE_JSON)?;
    let package: serde_json::Value = serde_json::from_str(&text)?;
    let version = package["version"]
        .as_str()
        .ok_or("packages/simulator/package.json has no `version` string")?;
    println!("cargo::rustc-env=COMPACT_SIMULATOR_VERSION={version}");
    Ok(())
}
