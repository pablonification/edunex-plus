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

proptest! {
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
