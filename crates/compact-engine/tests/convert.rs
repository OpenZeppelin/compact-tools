//! Conversions across the API boundary: `deserialize` refuses what does not fit exactly,
//! and `Arg::Json` arrives as ordinary JS values with one number mapping.

mod support;

use compact_engine::{Arg, EngineError, Runtime};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

fn read<T: DeserializeOwned>(runtime: &mut Runtime, source: &str) -> Result<T, EngineError> {
    let value = runtime.execute_script("value.js", source.to_owned())?;
    runtime.deserialize(&value)
}

fn refused<T: DeserializeOwned + std::fmt::Debug>(runtime: &mut Runtime, source: &str) {
    match read::<T>(runtime, source) {
        Err(EngineError::Convert { .. }) => {}
        other => panic!(
            "{source} as {}: expected Convert, got {other:?}",
            std::any::type_name::<T>()
        ),
    }
}

#[test]
fn deserialize_refuses_a_number_that_does_not_fit_or_has_the_wrong_kind() {
    support::with_runtime(|runtime| {
        refused::<u8>(runtime, "300");
        refused::<u8>(runtime, "-1");
        refused::<u32>(runtime, "-1");
        refused::<i32>(runtime, "1.9");
        refused::<i32>(runtime, "NaN");
        refused::<f64>(runtime, "Infinity");
        refused::<u64>(runtime, "2n ** 200n");
        refused::<u64>(runtime, "2n ** 64n");
        refused::<i64>(runtime, "2n ** 63n");
        refused::<i64>(runtime, "2n ** 64n - 1n");
        refused::<u64>(runtime, "-5n");
        refused::<u32>(runtime, "2n ** 40n");
        refused::<u64>(runtime, "1e30");
        refused::<bool>(runtime, "1");
        refused::<Vec<u8>>(runtime, "[1, 2, 300]");
        Ok(())
    })
    .unwrap();
}

#[test]
fn deserialize_reads_integers_at_their_bounds_exactly() {
    let values = support::with_runtime(|runtime| {
        Ok((
            read::<u8>(runtime, "255")?,
            read::<i64>(runtime, "-(2n ** 63n)")?,
            read::<u64>(runtime, "2n ** 64n - 1n")?,
            read::<i64>(runtime, "-5n")?,
            read::<u64>(runtime, "2n ** 53n + 1n")?,
            read::<u64>(runtime, "1e19")?,
            read::<f64>(runtime, "1.5")?,
            read::<Option<u32>>(runtime, "undefined")?,
            read::<bool>(runtime, "true")?,
        ))
    })
    .unwrap();
    assert_eq!(
        values,
        (
            255,
            i64::MIN,
            u64::MAX,
            -5,
            9_007_199_254_740_993,
            10_000_000_000_000_000_000,
            1.5,
            None,
            true
        )
    );
}

#[test]
fn deserialize_refuses_a_symbol_at_any_depth_and_the_runtime_survives() {
    let after = support::with_runtime(|runtime| {
        refused::<Value>(runtime, "Symbol('s')");
        refused::<Value>(runtime, "({ a: [Symbol('s')] })");
        refused::<Value>(runtime, "() => 1");
        read::<Value>(runtime, "({ ok: true })")
    })
    .unwrap();
    assert_eq!(after, json!({ "ok": true }));
}

#[test]
fn deserialize_refuses_bytes_and_reads_a_bigint_as_an_integer() {
    let (small, objects) = support::with_runtime(|runtime| {
        refused::<Vec<u8>>(runtime, "new Uint8Array([1, 2])");
        refused::<Value>(runtime, "new Uint8Array([1, 2])");
        refused::<Value>(runtime, "new ArrayBuffer(2)");
        refused::<Value>(runtime, "2n ** 70n");
        let small = read::<Value>(runtime, "10n")?;
        let objects = read::<Value>(
            runtime,
            "({ list: [1, undefined, 'x'], date: new Date(0), skipped: undefined, \
             [Symbol('hidden')]: 1 })",
        )?;
        Ok((small, objects))
    })
    .unwrap();
    assert_eq!(small, json!(10));
    assert_eq!(
        objects,
        json!({ "list": [1, null, "x"], "date": {}, "skipped": null })
    );
}

#[test]
fn deserialize_refuses_a_cycle_and_reports_a_throwing_getter() {
    let reason = support::with_runtime(|runtime| {
        refused::<Value>(runtime, "const a = {}; a.a = a; a");
        match read::<Value>(runtime, "({ get a() { throw new Error('getter'); } })") {
            Err(EngineError::Convert { reason }) => Ok(reason),
            other => panic!("{other:?}"),
        }
    })
    .unwrap();
    assert_eq!(reason, "Error: getter");
}

/// Each `Arg::Json` as `typeof:value`, plus the prototype checks for objects.
fn describe_args(args: Vec<Value>) -> Vec<String> {
    support::with_runtime(move |runtime| {
        let module = runtime.run_main_code(
            "main",
            "export const describe = (v) => `${typeof v}:${String(v)}`;",
        )?;
        args.into_iter()
            .map(|arg| {
                let text = runtime.call(&module, "describe", &[Arg::Json(arg)])?;
                runtime.value_string(&text)
            })
            .collect()
    })
    .unwrap()
}

#[test]
fn an_arg_json_integer_is_a_number_up_to_the_safe_limit_and_a_bigint_beyond() {
    let safe = (1_i64 << 53) - 1;
    let described = describe_args(vec![
        json!(safe),
        json!(safe + 1),
        json!(-safe),
        json!(-safe - 1),
        json!(u64::MAX),
        json!(i64::MIN),
        json!(1.5),
    ]);
    assert_eq!(
        described,
        [
            "number:9007199254740991",
            "bigint:9007199254740992",
            "number:-9007199254740991",
            "bigint:-9007199254740992",
            "bigint:18446744073709551615",
            "bigint:-9223372036854775808",
            "number:1.5",
        ]
    );
}

#[test]
fn an_arg_json_object_is_an_ordinary_object_with_own_keys() {
    let described = support::with_runtime(|runtime| {
        let module = runtime.run_main_code(
            "main",
            "export const check = (o) => JSON.stringify([
               Object.getPrototypeOf(o) === Object.prototype,
               Object.getPrototypeOf(o.inner) === Object.prototype,
               Array.isArray(o.list),
               String(o),
               Object.hasOwn(o, '__proto__'),
               o.__proto__,
             ]);",
        )?;
        let arg = json!({ "inner": {}, "list": [1], "__proto__": { "x": 1 } });
        let text = runtime.call(&module, "check", &[Arg::Json(arg)])?;
        runtime.value_string(&text)
    })
    .unwrap();
    assert_eq!(
        described,
        r#"[true,true,true,"[object Object]",true,{"x":1}]"#
    );
}
