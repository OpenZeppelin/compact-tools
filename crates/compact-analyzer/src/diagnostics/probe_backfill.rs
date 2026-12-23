//! Probe compiles proving the registry gates of the stdlib backfill and of
//! changed signatures.
//!
//! Each gate is the lowest verified toolchain language that accepts the
//! symbol or signature: below it the compiler rejects it, at or above it the
//! accepting source compiles clean. The gates must match the version bounds in
//! `compact-lsp`'s `stdlib.toml`, which `stdlib/tests.rs` pins.

use super::LanguageVersion;
use super::tests::{compile_probe, probe_engine, probe_language};

struct Case {
    symbol: &'static str,
    /// `None` when every supported toolchain accepts the symbol.
    gate: Option<LanguageVersion>,
    /// Compiles clean at or above the gate.
    accept: &'static str,
    /// Fails with `unbound identifier <symbol>` below the gate. Defaults to
    /// `accept` when that already fails on the symbol itself.
    reject: Option<&'static str>,
}

const GATE_0_26_0: Option<LanguageVersion> = Some(LanguageVersion::new(0, 26, 0));

/// Uses `x: Field` so the only unbound name below the gate is the circuit.
macro_rules! field_call {
    ($call:literal) => {
        concat!(
            "import CompactStandardLibrary;\n",
            "export circuit probe(x: Field): Field {\n  return ",
            $call,
            ";\n}\n"
        )
    };
}

/// An exported circuit with the given parameters, return type and body.
macro_rules! probe {
    ($params:literal, $ret:literal, $body:literal) => {
        concat!(
            "import CompactStandardLibrary;\n",
            "export circuit probe(",
            $params,
            "): ",
            $ret,
            " {\n  return ",
            $body,
            ";\n}\n"
        )
    };
}

fn cases() -> Vec<Case> {
    vec![
        Case {
            symbol: "constructJubjubPoint",
            gate: None,
            accept: probe!(
                "x: Field, y: Field",
                "JubjubPoint",
                "constructJubjubPoint(x, y)"
            ),
            reject: None,
        },
        Case {
            symbol: "jubjubPointX",
            gate: None,
            accept: probe!("pt: JubjubPoint", "Field", "jubjubPointX(pt)"),
            reject: None,
        },
        Case {
            symbol: "jubjubPointY",
            gate: None,
            accept: probe!("pt: JubjubPoint", "Field", "jubjubPointY(pt)"),
            reject: None,
        },
        Case {
            symbol: "JubjubScalar",
            gate: GATE_0_26_0,
            accept: probe!("s: JubjubScalar", "JubjubScalar", "s"),
            reject: None,
        },
        Case {
            symbol: "ecNeg",
            gate: GATE_0_26_0,
            accept: probe!("a: JubjubPoint", "JubjubPoint", "ecNeg(a)"),
            reject: None,
        },
        Case {
            symbol: "Secp256k1Base",
            gate: GATE_0_26_0,
            accept: probe!("b: Secp256k1Base", "Secp256k1Base", "b"),
            reject: None,
        },
        Case {
            symbol: "Secp256k1Scalar",
            gate: GATE_0_26_0,
            accept: probe!("s: Secp256k1Scalar", "Secp256k1Scalar", "s"),
            reject: None,
        },
        Case {
            symbol: "Secp256k1Point",
            gate: GATE_0_26_0,
            accept: probe!("pt: Secp256k1Point", "Secp256k1Point", "pt"),
            reject: None,
        },
        Case {
            symbol: "neg",
            gate: GATE_0_26_0,
            accept: probe!("s: Secp256k1Scalar", "Secp256k1Scalar", "neg(s)"),
            reject: Some(field_call!("neg(x)")),
        },
        Case {
            symbol: "inv",
            gate: GATE_0_26_0,
            accept: probe!("s: Secp256k1Scalar", "Secp256k1Scalar", "inv(s)"),
            reject: Some(field_call!("inv(x)")),
        },
        Case {
            symbol: "secp256k1PointX",
            gate: GATE_0_26_0,
            accept: probe!("pt: Secp256k1Point", "Secp256k1Base", "secp256k1PointX(pt)"),
            reject: Some(field_call!("secp256k1PointX(x)")),
        },
        Case {
            symbol: "secp256k1PointY",
            gate: GATE_0_26_0,
            accept: probe!("pt: Secp256k1Point", "Secp256k1Base", "secp256k1PointY(pt)"),
            reject: Some(field_call!("secp256k1PointY(x)")),
        },
        Case {
            symbol: "Secp256k1EcdsaSignature",
            gate: GATE_0_26_0,
            accept: probe!(
                "sig: Secp256k1EcdsaSignature",
                "Secp256k1EcdsaSignature",
                "Secp256k1EcdsaSignature { r: sig.r, s: sig.s }"
            ),
            reject: None,
        },
        Case {
            symbol: "secp256k1EcdsaVerify",
            gate: GATE_0_26_0,
            accept: probe!(
                "msgHash: Bytes<32>, sig: Secp256k1EcdsaSignature, pk: Secp256k1Point",
                "Boolean",
                "secp256k1EcdsaVerify(msgHash, sig, pk)"
            ),
            reject: Some(field_call!("secp256k1EcdsaVerify(x, x, x)")),
        },
        Case {
            symbol: "secp256k1EthereumAddress",
            gate: GATE_0_26_0,
            accept: probe!(
                "pk: Secp256k1Point",
                "Bytes<20>",
                "secp256k1EthereumAddress(pk)"
            ),
            reject: Some(field_call!("secp256k1EthereumAddress(x)")),
        },
        Case {
            symbol: "ShieldedSpend",
            gate: GATE_0_26_0,
            accept: probe!(
                "n: Bytes<32>",
                "ShieldedSpend",
                "ShieldedSpend { nullifier: n }"
            ),
            reject: None,
        },
        Case {
            symbol: "ShieldedReceive",
            gate: GATE_0_26_0,
            accept: probe!(
                "c: Bytes<32>, ct: Maybe<Bytes<512>>, a: Maybe<Bytes<32>>",
                "ShieldedReceive",
                "ShieldedReceive { commitment: c, ciphertext: ct, contractAddress: a }"
            ),
            reject: None,
        },
        Case {
            symbol: "ShieldedMint",
            gate: GATE_0_26_0,
            accept: probe!(
                "c: Bytes<32>, d: Bytes<32>, amount: Maybe<Uint<128>>",
                "ShieldedMint",
                "ShieldedMint { commitment: c, domainSep: d, amount: amount }"
            ),
            reject: None,
        },
        Case {
            symbol: "ShieldedBurn",
            gate: GATE_0_26_0,
            accept: probe!(
                "n: Bytes<32>, amount: Maybe<Uint<128>>",
                "ShieldedBurn",
                "ShieldedBurn { nullifier: n, amount: amount }"
            ),
            reject: None,
        },
        Case {
            symbol: "UnshieldedSpend",
            gate: GATE_0_26_0,
            accept: probe!(
                "s: Either<ZswapCoinPublicKey, ContractAddress>, d: Bytes<32>, t: Bytes<32>, amount: Uint<128>",
                "UnshieldedSpend",
                "UnshieldedSpend { sender: s, domainSep: d, tokenType: t, amount: amount }"
            ),
            reject: None,
        },
        Case {
            symbol: "UnshieldedReceive",
            gate: GATE_0_26_0,
            accept: probe!(
                "r: Either<ZswapCoinPublicKey, ContractAddress>, d: Bytes<32>, t: Bytes<32>, amount: Uint<128>",
                "UnshieldedReceive",
                "UnshieldedReceive { recipient: r, domainSep: d, tokenType: t, amount: amount }"
            ),
            reject: None,
        },
        Case {
            symbol: "UnshieldedMint",
            gate: GATE_0_26_0,
            accept: probe!(
                "d: Bytes<32>, t: Bytes<32>, amount: Uint<128>",
                "UnshieldedMint",
                "UnshieldedMint { domainSep: d, tokenType: t, amount: amount }"
            ),
            reject: None,
        },
        Case {
            symbol: "UnshieldedBurn",
            gate: GATE_0_26_0,
            accept: probe!(
                "s: Either<ZswapCoinPublicKey, ContractAddress>, t: Bytes<32>, amount: Uint<128>",
                "UnshieldedBurn",
                "UnshieldedBurn { sender: s, tokenType: t, amount: amount }"
            ),
            reject: None,
        },
        Case {
            symbol: "Paused",
            gate: GATE_0_26_0,
            accept: probe!("", "Paused", "Paused {}"),
            reject: None,
        },
        Case {
            symbol: "Unpaused",
            gate: GATE_0_26_0,
            accept: probe!("", "Unpaused", "Unpaused {}"),
            reject: None,
        },
        Case {
            symbol: "Misc",
            gate: GATE_0_26_0,
            accept: probe!(
                "name: Bytes<32>, payload: Bytes<256>",
                "Misc",
                "Misc { name: name, payload: payload }"
            ),
            reject: None,
        },
        // 32 bytes of payload, plus the two version bytes language 0.30.0 adds. Every
        // language that has `serialize` accepts the longer buffer.
        Case {
            symbol: "serialize",
            gate: GATE_0_26_0,
            accept: probe!(
                "n: Bytes<32>",
                "Bytes<34>",
                "serialize<ShieldedSpend, 34>(ShieldedSpend { nullifier: n })"
            ),
            reject: Some(field_call!("serialize<Field, 32>(x)")),
        },
        Case {
            symbol: "deserialize",
            gate: GATE_0_26_0,
            accept: probe!(
                "b: Bytes<34>",
                "Bytes<32>",
                "deserialize<ShieldedSpend, 34>(b).nullifier"
            ),
            reject: Some(field_call!("deserialize<Field, 32>(x)")),
        },
    ]
}

/// Every backfilled symbol is rejected by name below its gate and compiles
/// clean at or above it.
#[test]
fn test_probe_backfill_gates() {
    let Some(engine) = probe_engine() else {
        return;
    };
    let language = probe_language(&engine);
    let cases = cases();

    let failures: Vec<String> = std::thread::scope(|scope| {
        let handles: Vec<_> = cases
            .iter()
            .map(|case| {
                let engine = &engine;
                scope.spawn(move || {
                    let accepted = case.gate.is_none_or(|gate| language >= gate);
                    if accepted {
                        let stderr = compile_probe(engine, case.accept);
                        stderr.contains("Exception").then(|| {
                            format!(
                                "{} should compile on language {language}:\n{stderr}",
                                case.symbol
                            )
                        })
                    } else {
                        let stderr = compile_probe(engine, case.reject.unwrap_or(case.accept));
                        let expected = format!("unbound identifier {}", case.symbol);
                        (!stderr.contains(&expected)).then(|| {
                            format!(
                                "{} should be `{expected}` on language {language}:\n{stderr}",
                                case.symbol
                            )
                        })
                    }
                })
            })
            .collect();
        handles
            .into_iter()
            .filter_map(|handle| handle.join().expect("probe thread"))
            .collect()
    });

    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
    eprintln!(
        "backfill probes: {} symbols checked on language {language}",
        cases.len()
    );
}

/// `serialize` fits an event in its listed size below language 0.30.0, and needs two
/// more bytes from it on.
#[test]
fn test_probe_serialized_size() {
    let Some(engine) = probe_engine() else {
        return;
    };
    let language = probe_language(&engine);
    let stderr = compile_probe(
        &engine,
        probe!(
            "n: Bytes<32>",
            "Bytes<32>",
            "serialize<ShieldedSpend, 32>(ShieldedSpend { nullifier: n })"
        ),
    );
    let expected = if language >= LanguageVersion::new(0, 30, 0) {
        "actual serialized size 34 exceeds specified length 32"
    } else if language >= LanguageVersion::new(0, 26, 0) {
        ""
    } else {
        "unbound identifier"
    };
    assert_eq!(
        stderr.contains("Exception"),
        !expected.is_empty(),
        "language {language}:\n{stderr}"
    );
    assert!(
        stderr.contains(expected),
        "should be `{expected}` on language {language}:\n{stderr}"
    );
}

/// A circuit whose signature changed at `gate`, registered as two entries.
struct SignatureChange {
    symbol: &'static str,
    gate: LanguageVersion,
    /// Calls the signature registered from `gate` on.
    current: &'static str,
    /// Calls the signature registered below `gate`.
    previous: &'static str,
}

fn signature_changes() -> Vec<SignatureChange> {
    vec![
        SignatureChange {
            symbol: "ecMul",
            gate: LanguageVersion::new(0, 26, 0),
            current: probe!(
                "p: JubjubPoint, s: JubjubScalar",
                "JubjubPoint",
                "ecMul(p, s)"
            ),
            previous: probe!("p: JubjubPoint, f: Field", "JubjubPoint", "ecMul(p, f)"),
        },
        SignatureChange {
            symbol: "ecMulGenerator",
            gate: LanguageVersion::new(0, 26, 0),
            current: probe!("s: JubjubScalar", "JubjubPoint", "ecMulGenerator(s)"),
            previous: probe!("f: Field", "JubjubPoint", "ecMulGenerator(f)"),
        },
    ]
}

/// Each changed signature compiles only in its own version range: the
/// current one at or above the gate, the previous one below it.
#[test]
fn test_probe_signature_changes() {
    let Some(engine) = probe_engine() else {
        return;
    };
    let language = probe_language(&engine);

    let mut failures = Vec::new();
    for change in signature_changes() {
        let (accepted, rejected) = if language >= change.gate {
            (change.current, change.previous)
        } else {
            (change.previous, change.current)
        };
        let stderr = compile_probe(&engine, accepted);
        if stderr.contains("Exception") {
            failures.push(format!(
                "{} in-range signature should compile on language {language}:\n{stderr}",
                change.symbol
            ));
        }
        let stderr = compile_probe(&engine, rejected);
        if !stderr.contains("Exception") {
            failures.push(format!(
                "{} out-of-range signature should fail on language {language}",
                change.symbol
            ));
        }
        if language >= change.gate {
            let expected = format!("no compatible function named {}", change.symbol);
            if !stderr.contains(&expected) {
                failures.push(format!(
                    "{} previous signature should be `{expected}` on language {language}:\n{stderr}",
                    change.symbol
                ));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
}
