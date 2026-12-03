//! Exact conversions between JS values and `serde_json::Value`.
//!
//! [`to_json`] backs `Runtime::deserialize`: a typed read goes through `serde_json`, whose
//! integer, float and bool readers check ranges and types where `serde_v8` casts. Anything
//! JSON cannot hold exactly is refused here instead of rounded. [`from_json`] backs
//! `Arg::Json`: plain objects with `Object.prototype` and one number mapping.

use deno_core::v8;
use serde_json::{Map, Number, Value};

/// The nesting `serde_json` itself accepts when it parses text.
const MAX_DEPTH: usize = 128;

/// `Number.MAX_SAFE_INTEGER`: every integer up to it has an exact `Number`.
const MAX_SAFE_INTEGER: u64 = (1 << 53) - 1;

/// Why a value was refused. `None`: a getter or proxy trap threw or JS was terminated;
/// the caller's `TryCatch` holds the reason.
pub(crate) type Refused = Option<String>;

fn refused<T>(reason: &str) -> Result<T, Refused> {
    Err(Some(reason.to_owned()))
}

/// The value as JSON. Objects give their own enumerable string-keyed properties, as
/// `Object.keys`; `undefined` gives `null`; `toJSON` is not called. A `Number` that holds
/// an integer, and a `BigInt` within `i64` or `u64`, give a JSON integer. `NaN`,
/// `Infinity`, larger `BigInt`s, symbols, functions, `ArrayBuffer`s and their views, and
/// nesting deeper than 128 are refused.
pub(crate) fn to_json<'s>(
    scope: &v8::PinScope<'s, '_>,
    value: v8::Local<'s, v8::Value>,
    depth: usize,
) -> Result<Value, Refused> {
    if depth > MAX_DEPTH {
        return refused("the value nests deeper than 128 levels");
    }
    if value.is_null_or_undefined() {
        Ok(Value::Null)
    } else if value.is_boolean() {
        Ok(Value::Bool(value.is_true()))
    } else if let Ok(number) = v8::Local::<v8::Number>::try_from(value) {
        number_to_json(number.value())
    } else if let Ok(bigint) = v8::Local::<v8::BigInt>::try_from(value) {
        match (bigint.i64_value(), bigint.u64_value()) {
            ((small, true), _) => Ok(Value::from(small)),
            (_, (large, true)) => Ok(Value::from(large)),
            _ => refused("a BigInt outside the i64 and u64 ranges"),
        }
    } else if value.is_string() {
        Ok(Value::String(value.to_rust_string_lossy(scope)))
    } else if value.is_symbol() {
        refused("a symbol has no JSON form")
    } else if value.is_function() {
        refused("a function has no JSON form")
    } else if value.is_array_buffer() || value.is_array_buffer_view() {
        refused("an ArrayBuffer or a view on one; read it with value_bytes")
    } else if let Ok(array) = v8::Local::<v8::Array>::try_from(value) {
        (0..array.length())
            .map(|index| to_json(scope, array.get_index(scope, index).ok_or(None)?, depth + 1))
            .collect::<Result<Vec<_>, _>>()
            .map(Value::Array)
    } else if let Ok(object) = v8::Local::<v8::Object>::try_from(value) {
        object_to_json(scope, object, depth)
    } else {
        refused("a value of a kind JSON cannot hold")
    }
}

fn number_to_json(number: f64) -> Result<Value, Refused> {
    const TWO_POW_63: f64 = 9_223_372_036_854_775_808.0;
    const TWO_POW_64: f64 = 18_446_744_073_709_551_616.0;
    if number.fract() == 0.0 && (-TWO_POW_63..TWO_POW_64).contains(&number) {
        // In range and integral, so the cast is exact.
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "checked above"
        )]
        return Ok(if number < 0.0 {
            Value::from(number as i64)
        } else {
            Value::from(number as u64)
        });
    }
    Number::from_f64(number)
        .map(Value::Number)
        .ok_or_else(|| Some(format!("{number} has no JSON form")))
}

fn object_to_json<'s>(
    scope: &v8::PinScope<'s, '_>,
    object: v8::Local<'s, v8::Object>,
    depth: usize,
) -> Result<Value, Refused> {
    let keys = object
        .get_own_property_names(
            scope,
            v8::GetPropertyNamesArgs {
                mode: v8::KeyCollectionMode::OwnOnly,
                property_filter: v8::PropertyFilter::ONLY_ENUMERABLE
                    | v8::PropertyFilter::SKIP_SYMBOLS,
                index_filter: v8::IndexFilter::IncludeIndices,
                key_conversion: v8::KeyConversionMode::ConvertToString,
            },
        )
        .ok_or(None)?;
    let mut map = Map::new();
    for index in 0..keys.length() {
        let key = keys.get_index(scope, index).ok_or(None)?;
        let value = object.get(scope, key).ok_or(None)?;
        map.insert(
            key.to_rust_string_lossy(scope),
            to_json(scope, value, depth + 1)?,
        );
    }
    Ok(Value::Object(map))
}

/// The JSON value as JS. Objects and arrays are ordinary, with their usual prototypes,
/// and every key is an own data property, `__proto__` included. An integer within
/// `Number.MAX_SAFE_INTEGER` either way, and any float, gives a `Number`; a larger integer
/// gives a `BigInt`, which holds it exactly.
pub(crate) fn from_json<'s>(
    scope: &v8::PinScope<'s, '_>,
    value: &Value,
) -> Result<v8::Local<'s, v8::Value>, String> {
    Ok(match value {
        Value::Null => v8::null(scope).into(),
        Value::Bool(flag) => v8::Boolean::new(scope, *flag).into(),
        Value::Number(number) => number_from_json(scope, number),
        Value::String(text) => v8::String::new(scope, text)
            .ok_or_else(|| "V8 refused a string this long".to_owned())?
            .into(),
        Value::Array(items) => {
            let items = items
                .iter()
                .map(|item| from_json(scope, item))
                .collect::<Result<Vec<_>, _>>()?;
            v8::Array::new_with_elements(scope, &items).into()
        }
        Value::Object(map) => {
            let object = v8::Object::new(scope);
            for (key, item) in map {
                let key = v8::String::new(scope, key)
                    .ok_or_else(|| "V8 refused a key this long".to_owned())?;
                let item = from_json(scope, item)?;
                object
                    .create_data_property(scope, key.into(), item)
                    .ok_or_else(|| "V8 refused a property".to_owned())?;
            }
            object.into()
        }
    })
}

#[expect(
    clippy::cast_precision_loss,
    reason = "only safe integers become a Number"
)]
fn number_from_json<'s>(scope: &v8::PinScope<'s, '_>, number: &Number) -> v8::Local<'s, v8::Value> {
    if let Some(small) = number.as_i64() {
        if small.unsigned_abs() <= MAX_SAFE_INTEGER {
            v8::Number::new(scope, small as f64).into()
        } else {
            v8::BigInt::new_from_i64(scope, small).into()
        }
    } else if let Some(large) = number.as_u64() {
        // Above i64::MAX, so never safe.
        v8::BigInt::new_from_u64(scope, large).into()
    } else {
        v8::Number::new(scope, number.as_f64().unwrap_or(f64::NAN)).into()
    }
}
