//! The embedded package: every path to `packages/simulator` but `build.rs`'s is in this
//! module.

use crate::Source;

/// One `include_str!` entry per source file under `packages/simulator/src`.
macro_rules! sources {
    ($($path:literal),* $(,)?) => {
        &[$(Source {
            path: $path,
            text: include_str!(concat!("../../../packages/simulator/src/", $path)),
        }),*]
    };
}

/// The package's sources, type tests excluded, in byte order of their paths.
pub(crate) const SOURCES: &[Source] = sources![
    "backend/Backend.ts",
    "backend/DryBackend.ts",
    "core/AbstractSimulator.ts",
    "core/CircuitContextManager.ts",
    "core/ContractSimulator.ts",
    "core/PrivateStateMutator.ts",
    "factory/SimulatorConfig.ts",
    "factory/composeParts.ts",
    "factory/createDrySimulator.ts",
    "factory/createSimulator.ts",
    "factory/defineSimulator.ts",
    "factory/replacementCaller.ts",
    "index.ts",
    "live/LiveBackend.ts",
    "live/LiveContext.ts",
    "live/createLiveContext.ts",
    "live/registry.ts",
    "proxies/CircuitProxies.ts",
    "signers/Signers.ts",
    "types/Circuit.ts",
    "types/Contract.ts",
    "types/Options.ts",
    "types/Simulator.ts",
    "types/index.ts",
];

/// The package's `package.json`, for its version.
#[cfg(test)]
pub(crate) const PACKAGE_JSON: &str = include_str!("../../../packages/simulator/package.json");

/// The package directory in this checkout, for tests that list it.
#[cfg(test)]
pub(crate) fn package_dir() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packages/simulator")
}
