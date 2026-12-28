//! Passes the embedded package's version to the crate, so a release of the package needs
//! no edit here.

use std::error::Error;

#[path = "src/version.rs"]
mod version;

const PACKAGE_JSON: &str = "../../packages/simulator/package.json";

fn main() -> Result<(), Box<dyn Error>> {
    println!("cargo::rerun-if-changed={PACKAGE_JSON}");
    let version = version::package_version(&std::fs::read_to_string(PACKAGE_JSON)?)?;
    println!("cargo::rustc-env=COMPACT_SIMULATOR_VERSION={version}");
    Ok(())
}
