//! Unit tests for the diagnostics module.

use super::*;

#[test]
fn test_engine_detection_does_not_panic() {
    // Detection depends on the host; this simply guards the search logic.
    let engine = DiagnosticEngine::new();
    let _ = engine.is_available();
    let _ = engine.version_info();
    let _ = engine.language_version();
    let _ = engine.ledger_version();
    let _ = engine.runtime_version();

    // A detected devtools compiler must be an executable file. This guards
    // against regressing to the broken `~/.compact/bin/compactc` wrapper.
    if let Some(path) = engine.compiler_path.as_deref() {
        assert!(
            std::path::Path::new(path).is_file(),
            "detected compiler path is not a file: {path}"
        );
    }
}

fn env_set(name: &str) -> bool {
    std::env::var_os(name).is_some_and(|value| !value.is_empty())
}

/// Whether `reported` (`--version` output) starts with the `expected` version,
/// so `0.36.1` matches `0.36.1 (7fa3a117c …)` but not `0.36.10`.
pub(super) fn compiler_version_matches(reported: &str, expected: &str) -> bool {
    reported
        .strip_prefix(expected)
        .is_some_and(|rest| !rest.starts_with(|c: char| c.is_ascii_digit()))
}

/// The detected compiler for a probe test, or `None` to skip.
///
/// `COMPACT_LSP_REQUIRE_COMPILER` turns a missing compiler into a failure.
/// `COMPACT_LSP_EXPECT_COMPILER=<version>` also fails the test unless the
/// detected compiler's `--version` starts with `<version>`.
pub(super) fn probe_engine() -> Option<DiagnosticEngine> {
    let engine = DiagnosticEngine::new();
    let expected = std::env::var("COMPACT_LSP_EXPECT_COMPILER")
        .ok()
        .filter(|value| !value.is_empty());
    if !engine.is_available() {
        assert!(
            !env_set("COMPACT_LSP_REQUIRE_COMPILER") && expected.is_none(),
            "COMPACT_LSP_REQUIRE_COMPILER or COMPACT_LSP_EXPECT_COMPILER is set but no Compact compiler was detected"
        );
        eprintln!("skipping probe: no compactc detected");
        return None;
    }
    if let Some(expected) = expected {
        let (reported, _) = engine
            .version_info()
            .expect("detected compiler must answer --version");
        assert!(
            compiler_version_matches(&reported, &expected),
            "COMPACT_LSP_EXPECT_COMPILER={expected} but the detected compiler {:?} reports {reported}",
            engine.compiler_path
        );
    }
    Some(engine)
}

/// The detected compiler's language version; a compiler that cannot report
/// one fails the test.
pub(super) fn probe_language(engine: &DiagnosticEngine) -> LanguageVersion {
    engine
        .language_version()
        .expect("detected compiler must report a language version")
}

/// Run the detected compiler over `source` and return its combined stderr.
pub(super) fn compile_probe(engine: &DiagnosticEngine, source: &str) -> String {
    let compiler = engine
        .compiler_path
        .as_ref()
        .expect("probe engine has a compiler");
    let dir = tempfile::tempdir().expect("tempdir");
    let source_path = dir.path().join("probe.compact");
    std::fs::write(&source_path, source).expect("write probe source");

    let output = std::process::Command::new(compiler)
        .arg("--vscode")
        .arg("--skip-zk")
        .args(engine.feature_flags())
        .arg(&source_path)
        .arg(dir.path())
        .output()
        .expect("run compiler");

    String::from_utf8_lossy(&output.stderr).to_string()
}

#[test]
fn test_compiler_version_matches_whole_components() {
    assert!(compiler_version_matches(
        "0.36.1 (7fa3a117c 2026-11-11)",
        "0.36.1"
    ));
    assert!(compiler_version_matches("0.31.1", "0.31.1"));
    assert!(compiler_version_matches("0.36.1", "0.36"));
    assert!(!compiler_version_matches("0.36.10", "0.36.1"));
    assert!(!compiler_version_matches("0.35.0 (debb05f94)", "0.36.1"));
}

#[test]
fn test_target_label_names_ledger_and_zkir() {
    assert_eq!(target_label("ledger-8.0.2"), "ledger 8.0.2");
    assert_eq!(target_label("ledger-9.1.0.0-rc.3"), "ledger 9.1.0.0-rc.3");
    assert_eq!(target_label("zkir-3.2.1"), "zkir 3.2.1");
    assert_eq!(target_label("zkir-3.2.0-rc.2"), "zkir 3.2.0-rc.2");
    assert_eq!(target_label("other-1.0"), "other-1.0");
}

/// Probe-compile stable stdlib symbols; they must not be reported as unbound
/// on any supported compiler.
#[test]
fn test_probe_compile_stable_stdlib_symbols() {
    let Some(engine) = probe_engine() else {
        return;
    };

    // Curated coverage of the registry: stdlib circuits (incl. a generic
    // with a helper), ledger ADT methods, and a kernel method. Compiles
    // cleanly on 0.23.0, so a `parse error` here means name resolution
    // never ran and the assertions below would be meaningless.
    let source = r#"
import CompactStandardLibrary;

ledger counter: Counter;

export circuit probeHash(x: Field): Bytes<32> {
    return persistentHash<Field>(x);
}

export circuit probeCommit(x: Field): Bytes<32> {
    return persistentCommit<Field>(x, pad(32, "probe"));
}

export circuit probeSome(x: Field): Maybe<Field> {
    return some<Field>(x);
}

export circuit probeEither(x: Field): Either<Field, Field> {
    return left<Field, Field>(x);
}

export circuit probeCounter(): Uint<64> {
    counter.increment(1);
    return counter.read();
}

export circuit probeKernel(): ContractAddress {
    return kernel.self();
}
"#;

    let stderr = compile_probe(&engine, source);

    assert!(
        !stderr.contains("parse error"),
        "probe did not parse; name-resolution assertions are not meaningful:\n{stderr}"
    );
    for symbol in [
        "persistentHash",
        "persistentCommit",
        "some",
        "left",
        "Counter",
        "kernel",
    ] {
        assert!(
            !stderr.contains(&format!("unbound identifier {symbol}")),
            "stable stdlib symbol `{symbol}` reported unbound:\n{stderr}"
        );
    }
}

/// The reason `keccak256` is version-gated: on a compiler older than language
/// 0.23.103 (the mainnet 0.31.1 / 0.23.0 toolchain) it is an unbound identifier.
#[test]
fn test_probe_keccak256_age_gate_consistency() {
    let Some(engine) = probe_engine() else {
        return;
    };
    let language = probe_language(&engine);

    let source = r#"
import CompactStandardLibrary;

export circuit probe(x: Field): Bytes<32> {
    return keccak256<Field>(x);
}
"#;

    let stderr = compile_probe(&engine, source);
    let rejected = stderr.contains("unbound identifier keccak256");

    if language < LanguageVersion::new(0, 23, 103) {
        assert!(
            rejected,
            "language {language} should reject keccak256 (gated in the registry):\n{stderr}"
        );
    } else {
        assert!(
            !rejected,
            "language {language} should accept keccak256 (not gated):\n{stderr}"
        );
    }
}

/// Newer stdlib symbols must be accepted by compilers at or above the
/// language version where the registry exposes them. The probe uses the
/// detected feature flags (e.g. `--feature-zkir-v3`), which the foreign
/// curve types require on toolchains 0.34.100–0.35.104.
#[test]
fn test_probe_version_gated_new_symbols() {
    let Some(engine) = probe_engine() else {
        return;
    };
    let language = probe_language(&engine);

    // (symbol, source, first language version that has it)
    let cases: &[(&str, &str, LanguageVersion)] = &[
        (
            "jubjubSchnorrVerify",
            r#"
import CompactStandardLibrary;

// Message length 1 is a placeholder; the point is name resolution.
export circuit probe(msg: Vector<1, Field>, sig: JubjubSchnorrSignature, pk: JubjubPoint): Boolean {
    return jubjubSchnorrVerify<1>(msg, sig, pk);
}
"#,
            LanguageVersion::new(0, 23, 104),
        ),
        (
            "sha512",
            r#"
import CompactStandardLibrary;

export circuit probe(x: Field): Bytes<64> {
    return sha512<Field>(x);
}
"#,
            LanguageVersion::new(0, 26, 103),
        ),
        (
            "kernel.caller",
            r#"
import CompactStandardLibrary;

export circuit probe(): Maybe<PublicAddress> {
    return kernel.caller();
}
"#,
            LanguageVersion::new(0, 26, 105),
        ),
        (
            "secp256r1EcdsaVerify",
            r#"
import CompactStandardLibrary;

export circuit probe(msg: Bytes<32>, sig: Secp256r1EcdsaSignature, pk: Secp256r1Point): Boolean {
    return secp256r1EcdsaVerify(msg, sig, pk);
}
"#,
            LanguageVersion::new(0, 26, 106),
        ),
        (
            "ed25519Verify",
            r#"
import CompactStandardLibrary;

export circuit probe(msg: Bytes<3>, sig: Ed25519Signature, pk: Curve25519Point): Boolean {
    return ed25519Verify<3>(msg, sig, pk);
}
"#,
            LanguageVersion::new(0, 26, 106),
        ),
    ];

    for (symbol, source, min) in cases {
        if language < *min {
            continue;
        }
        let stderr = compile_probe(&engine, source);
        assert!(
            !stderr.contains("parse error"),
            "probe for {symbol} did not parse on language {language}:\n{stderr}"
        );
        assert!(
            !stderr.contains("unbound identifier"),
            "language {language} (>= {min}) should accept `{symbol}`:\n{stderr}"
        );
    }
}

/// Language 0.28.0 rejects a `pure` circuit declared in a contract type;
/// 0.26.x and 0.27.x accept it. Contract types need language 0.26.0.
#[test]
fn test_probe_contract_type_pure_circuit_rejected_from_0_28() {
    let Some(engine) = probe_engine() else {
        return;
    };
    let language = probe_language(&engine);
    if language < LanguageVersion::new(0, 26, 0) {
        eprintln!("contract-type probe not applicable on language {language}");
        return;
    }

    let source = r#"
import CompactStandardLibrary;

contract PureView {
  pure circuit peek(x: Field): Field;
}

export circuit probe(): [] {
}
"#;
    let stderr = compile_probe(&engine, source);

    if language >= LanguageVersion::new(0, 28, 0) {
        assert!(
            stderr.contains("a contract type cannot declare circuit peek pure"),
            "language {language} should reject a pure circuit in a contract type:\n{stderr}"
        );
    } else {
        assert!(
            !stderr.contains("Exception"),
            "language {language} should accept a pure circuit in a contract type:\n{stderr}"
        );
    }
}

#[cfg(unix)]
#[test]
fn test_resolve_devtools_binary_uses_real_binary() {
    use std::os::unix::fs::symlink;

    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path();
    let version_dir = root.join("versions").join("0.31.1").join("triple");
    std::fs::create_dir_all(&version_dir).expect("version dir");

    // The version dir holds the real binary plus the wrapper script.
    let real_bin = version_dir.join("compactc.bin");
    std::fs::write(&real_bin, b"real").expect("real bin");
    std::fs::write(version_dir.join("compactc"), b"#!/bin/sh\n").expect("wrapper");

    let bin = root.join("bin");
    std::fs::create_dir_all(&bin).expect("bin dir");
    symlink(version_dir.join("compactc"), bin.join("compactc")).expect("symlink");

    // Must resolve past the wrapper symlink to the real binary, not the
    // broken `bin/compactc` path. `tempdir` paths are themselves symlinked
    // on macOS, so compare against the canonical path.
    let expected_bin = std::fs::canonicalize(&real_bin)
        .expect("canonical real bin")
        .to_string_lossy()
        .into_owned();
    assert_eq!(
        resolve_devtools_binary(root, "compactc", "compactc.bin"),
        Some(expected_bin)
    );

    // A missing entry resolves to None.
    assert_eq!(resolve_devtools_binary(root, "nope", "nope.bin"), None);

    // When no `<real_name>` exists, the resolved target is used as-is
    // (format-compact is symlinked straight to the real binary).
    let real_format = version_dir.join("format-compact");
    std::fs::write(&real_format, b"real").expect("format bin");
    symlink(
        version_dir.join("format-compact"),
        bin.join("format-compact"),
    )
    .expect("format symlink");
    let expected_format = std::fs::canonicalize(&real_format)
        .expect("canonical real format")
        .to_string_lossy()
        .into_owned();
    assert_eq!(
        resolve_devtools_binary(root, "format-compact", "format-compact"),
        Some(expected_format)
    );
}

#[test]
fn test_parse_error_line() {
    let line = "Exception: broken.compact line 1 char 1: parse error: found \"this\" looking for a program element or end of file";
    let (_, diag) = parse_error_line(line).expect("Should parse error line");

    assert_eq!(diag.range.start.line, 0); // 1-indexed -> 0-indexed
    assert_eq!(diag.range.start.character, 0);
    assert_eq!(diag.severity, Some(DiagnosticSeverity::ERROR));
    assert!(diag.message.contains("parse error"));
    assert_eq!(diag.source, Some("compactc".to_string()));
}

#[test]
fn test_parse_type_error() {
    let line = "Exception: broken3.compact line 4 char 3: mismatch between actual return type Bytes<12> and declared return type Uint<64> of circuit test";
    let (_, diag) = parse_error_line(line).expect("Should parse type error");

    assert_eq!(diag.range.start.line, 3); // line 4 -> index 3
    assert_eq!(diag.range.start.character, 2); // char 3 -> index 2
    assert!(diag.message.contains("mismatch"));
}

#[test]
fn test_parse_error_line_with_spaces_in_the_filename() {
    let line = "Exception: My Contract.compact line 4 char 3: mismatch between actual return type Boolean and declared return type Uint<8> of circuit f";
    let (file, diag) = parse_error_line(line).expect("a filename with spaces parses");

    assert_eq!(file, "My Contract.compact");
    assert_eq!(diag.range.start.line, 3);
    assert_eq!(diag.range.start.character, 2);
    assert!(diag.message.starts_with("mismatch"), "{}", diag.message);
}

#[test]
fn test_errors_from_other_files_move_to_the_importing_line() {
    let content = "import CompactStandardLibrary;\ninclude \"sub/Lib\";\nimport \"./M\";\n";
    let output = "Exception: Main.compact line 3 char 2: own error\n\
                  Exception: Lib.compact line 40 char 5: lib error\n\
                  Exception: M.compact line 7 char 1: module error\n\
                  Exception: Deep.compact line 2 char 9: nested error\n";

    let diagnostics = compiler_diagnostics(output.lines(), "Main.compact", content);
    let ranges: Vec<(u32, u32, u32)> = diagnostics
        .iter()
        .map(|d| {
            (
                d.range.start.line,
                d.range.start.character,
                d.range.end.character,
            )
        })
        .collect();
    let messages: Vec<&str> = diagnostics.iter().map(|d| d.message.as_str()).collect();

    assert_eq!(ranges, [(2, 1, 2), (1, 0, 18), (2, 0, 13), (0, 0, 30)]);
    assert_eq!(
        messages,
        [
            "own error",
            "Lib.compact line 40 char 5: lib error",
            "M.compact line 7 char 1: module error",
            "Deep.compact line 2 char 9: nested error",
        ]
    );
}

#[tokio::test]
async fn test_included_file_error_lands_on_the_include_line() {
    let Some(engine) = probe_engine() else {
        return;
    };

    let dir = tempfile::tempdir().expect("tempdir");
    std::fs::write(
        dir.path().join("Lib.compact"),
        "// one\n// two\ncircuit g(): Uint<8> {\n  return true;\n}\n",
    )
    .expect("write lib");
    let main = dir.path().join("Main.compact");
    let source = "import CompactStandardLibrary;\ninclude \"Lib\";\n";
    std::fs::write(&main, source).expect("write main");

    for diagnostics in [
        engine.diagnose_content(&main, source).await,
        engine.diagnose(&main, source).await,
    ] {
        assert_eq!(diagnostics.len(), 1, "{diagnostics:#?}");
        assert_eq!(diagnostics[0].range.start.line, 1, "{diagnostics:#?}");
        assert!(
            diagnostics[0]
                .message
                .starts_with("Lib.compact line 4 char 3: mismatch"),
            "{}",
            diagnostics[0].message
        );
    }
}

#[test]
fn test_parse_invalid_line() {
    let line = "This is not an error line";
    assert!(parse_error_line(line).is_none());
}

/// Two documents in one directory must not share a compiler temp input, and
/// the temp input must be removed afterwards.
#[tokio::test]
async fn test_diagnose_content_uses_unique_temp_files() {
    let Some(engine) = probe_engine() else {
        return;
    };

    let dir = tempfile::tempdir().expect("tempdir");
    let source =
        "import CompactStandardLibrary;\n\nexport circuit f(): Uint<8> {\n  return 1;\n}\n";
    let a = dir.path().join("a.compact");
    let b = dir.path().join("b.compact");

    let (a_diagnostics, b_diagnostics) = tokio::join!(
        engine.diagnose_content(&a, source),
        engine.diagnose_content(&b, source),
    );
    assert!(a_diagnostics.is_empty(), "{a_diagnostics:#?}");
    assert!(b_diagnostics.is_empty(), "{b_diagnostics:#?}");

    let leftovers: Vec<String> = std::fs::read_dir(dir.path())
        .expect("read temp dir")
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| name.starts_with(".compact-lsp-temp-"))
        .collect();
    assert!(leftovers.is_empty(), "leftover temp inputs: {leftovers:?}");
}

/// A compiler stub that records its pid in `dir/pid`, then sleeps as that pid.
///
/// `install` creates the executable, so no fd this process opened for writing
/// it can leak into a test thread's fork and fail the exec with `ETXTBSY`.
fn hanging_compiler(dir: &Path) -> String {
    let body = dir.join("hanging-compactc.sh");
    let script = dir.join("hanging-compactc");
    std::fs::write(
        &body,
        format!(
            "#!/bin/sh\necho $$ > '{}'\nexec sleep 60\n",
            dir.join("pid").display()
        ),
    )
    .expect("write the stub");
    let installed = std::process::Command::new("install")
        .args(["-m", "755"])
        .arg(&body)
        .arg(&script)
        .status()
        .expect("run install");
    assert!(installed.success(), "install the stub");
    script.to_string_lossy().into_owned()
}

async fn recorded_pid(dir: &Path) -> u32 {
    for _ in 0..250 {
        if let Some(pid) = std::fs::read_to_string(dir.join("pid"))
            .ok()
            .and_then(|text| text.trim().parse().ok())
        {
            return pid;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    panic!("the stub never recorded its pid");
}

/// Whether `pid` is gone or a zombie, polling for up to five seconds. `ps`
/// works on Linux and macOS alike.
async fn exits(pid: u32) -> bool {
    for _ in 0..250 {
        let stat = std::process::Command::new("ps")
            .args(["-o", "stat=", "-p", &pid.to_string()])
            .output()
            .expect("run ps");
        let stat = String::from_utf8_lossy(&stat.stdout);
        let stat = stat.trim();
        if stat.is_empty() || stat.starts_with('Z') {
            return true;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    false
}

#[tokio::test]
async fn test_dropping_diagnose_content_kills_the_compiler() {
    let dir = tempfile::tempdir().expect("tempdir");
    let engine = DiagnosticEngine {
        compiler_path: Some(hanging_compiler(dir.path())),
        feature_flags: Vec::new(),
        compile_timeout: COMPILE_TIMEOUT,
    };
    let source = dir.path().join("main.compact");

    let mut compile = Box::pin(engine.diagnose_content(&source, ""));
    let pid = tokio::select! {
        _ = &mut compile => panic!("the stub compiler finished"),
        pid = recorded_pid(dir.path()) => pid,
    };
    drop(compile);

    assert!(
        exits(pid).await,
        "compiler {pid} outlived its cancelled call"
    );
}

#[tokio::test]
async fn test_a_compile_past_the_timeout_is_killed_and_yields_no_diagnostics() {
    let dir = tempfile::tempdir().expect("tempdir");
    let engine = DiagnosticEngine {
        compiler_path: Some(hanging_compiler(dir.path())),
        feature_flags: Vec::new(),
        // Long enough for the stub to record its pid on a loaded host.
        compile_timeout: std::time::Duration::from_secs(2),
    };
    let source = dir.path().join("main.compact");
    std::fs::write(&source, "").expect("write source");

    let started = std::time::Instant::now();
    assert!(engine.diagnose_content(&source, "").await.is_empty());
    assert!(engine.diagnose(&source, "").await.is_empty());
    assert!(started.elapsed() < std::time::Duration::from_secs(10));

    let pid = recorded_pid(dir.path()).await;
    assert!(exits(pid).await, "compiler {pid} outlived the timeout");
}
