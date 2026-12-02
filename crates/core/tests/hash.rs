//! `hash_of` gives what TypeScript's `hashOf` gives (vectors from `crates/core/gen/hash-vectors.mjs`),
//! and the same content gives the same hash whatever order its keys came in.

use edunex_core::hash_of;
use proptest::prelude::*;
use serde_json::{Map, Value};

#[test]
fn matches_typescript_on_every_vector() {
    let mut wrong = Vec::new();
    let mut count = 0;
    for line in include_str!("samples/hash-vectors.json").lines() {
        let vector: Value = serde_json::from_str(line).unwrap();
        count += 1;
        let got = hash_of(&vector["value"]);
        if got != vector["hash"] {
            wrong.push(format!(
                "{} → {got}, TS {}",
                &line[..line.len().min(120)],
                vector["hash"]
            ));
        }
    }
    assert!(count > 400);
    assert!(
        wrong.is_empty(),
        "{} of {count} differ: {:#?}",
        wrong.len(),
        &wrong[..wrong.len().min(5)]
    );
}

fn json() -> impl Strategy<Value = Value> {
    let leaf = prop_oneof![
        Just(Value::Null),
        any::<bool>().prop_map(Value::Bool),
        any::<i32>().prop_map(Value::from),
        (-1e12f64..1e12).prop_map(Value::from),
        "[a-z😀～é ]{0,6}".prop_map(Value::String),
    ];
    leaf.prop_recursive(4, 40, 5, |inner| {
        prop_oneof![
            prop::collection::vec(inner.clone(), 0..5).prop_map(Value::Array),
            prop::collection::vec(("[a-c0-9😀]{1,3}", inner), 0..5)
                .prop_map(|pairs| Value::Object(pairs.into_iter().collect())),
        ]
    })
}

/// The same value with every object's keys in reverse order.
fn reversed(value: &Value) -> Value {
    match value {
        Value::Object(map) => Value::Object(
            map.iter()
                .rev()
                .map(|(k, v)| (k.clone(), reversed(v)))
                .collect::<Map<_, _>>(),
        ),
        Value::Array(items) => Value::Array(items.iter().map(reversed).collect()),
        other => other.clone(),
    }
}

/// The hash the slow way: the sorted JSON as one string, then cyrb53 over its UTF-16 units.
fn hash_of_string(value: &Value) -> String {
    let units: Vec<u16> = edunex_core::json::stringify_sorted(value)
        .encode_utf16()
        .collect();
    let (mut h1, mut h2): (u32, u32) = (0xdeadbeef, 0x41c6ce57);
    for &ch in &units {
        h1 = (h1 ^ ch as u32).wrapping_mul(2654435761);
        h2 = (h2 ^ ch as u32).wrapping_mul(1597334677);
    }
    h1 = (h1 ^ (h1 >> 16)).wrapping_mul(2246822507) ^ (h2 ^ (h2 >> 13)).wrapping_mul(3266489909);
    h2 = (h2 ^ (h2 >> 16)).wrapping_mul(2246822507) ^ (h1 ^ (h1 >> 13)).wrapping_mul(3266489909);
    let base36 = |mut n: u64| {
        let mut out = Vec::new();
        loop {
            out.push(b"0123456789abcdefghijklmnopqrstuvwxyz"[(n % 36) as usize]);
            n /= 36;
            if n == 0 {
                break;
            }
        }
        out.reverse();
        String::from_utf8(out).unwrap()
    };
    format!(
        "{}-{}",
        base36(units.len() as u64),
        base36(4294967296 * (2097151 & h2 as u64) + h1 as u64)
    )
}

proptest! {
    #[test]
    fn streamed_hash_is_the_strings_hash(value in json()) {
        prop_assert_eq!(hash_of(&value), hash_of_string(&value));
    }

    #[test]
    fn key_order_never_changes_the_hash(value in json()) {
        prop_assert_eq!(hash_of(&value), hash_of(&reversed(&value)));
    }

    #[test]
    fn a_changed_leaf_changes_the_hash(value in json(), extra in "[a-z]{1,4}") {
        let wrapped = Value::Array(vec![value.clone(), Value::String(extra.clone())]);
        let changed = Value::Array(vec![value, Value::String(format!("{extra}!"))]);
        prop_assert_ne!(hash_of(&wrapped), hash_of(&changed));
    }
}
