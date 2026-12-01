//! The time words (`makeFormat` in `src/core/format.ts`, and the Intl pieces of `src/core/intl.ts`) against
//! what the TypeScript ones say for the same moments, in both languages, on a computer set to WIB
//! (`tests/samples/format.json`, written by `gen/format-samples.ts`).

use edunex_core::format::Format;
use edunex_core::intl::{RelativeUnit, list_of, plural_of, relative_time};
use edunex_core::strings::Lang;
use serde_json::{Value, json};

/// 2026-10-08 08:12 WIB.
const NOW: f64 = 1_791_421_920_000.0;

fn wib(iso: &str) -> f64 {
    let n = |r: std::ops::Range<usize>| iso[r].parse::<f64>().unwrap();
    edunex_core::js::date_utc(
        n(0..4),
        n(5..7) - 1.0,
        n(8..10),
        n(11..13),
        n(14..16),
        n(17..19),
    ) - 7.0 * 3_600_000.0
}

const WHENS: [&str; 10] = [
    "2026-10-08T08:12:30",
    "2026-10-08T08:40:00",
    "2026-10-08T14:12:00",
    "2026-10-08T23:59:00",
    "2026-10-09T00:30:00",
    "2026-10-07T20:16:00",
    "2026-10-12T23:00:00",
    "2026-11-13T23:59:00",
    "2026-10-01T07:00:00",
    "2026-09-01T07:00:00",
];

fn ours(lang: Lang) -> Value {
    let f = Format::wib(lang, NOW);
    let whens: Vec<f64> = WHENS.iter().map(|w| wib(w)).collect();
    let each = |g: &dyn Fn(f64) -> Value| Value::Array(whens.iter().map(|&w| g(w)).collect());
    let unit = |u: &str| match u {
        "day" => RelativeUnit::Day,
        "hour" => RelativeUnit::Hour,
        _ => RelativeUnit::Minute,
    };
    let dayrange_v = [
        f.day_range("2026-10-12", "2026-10-16"),
        f.day_range("2026-11-30", "2026-12-11"),
        f.day_range("2026-10-12", "2026-10-12"),
    ];
    let greeting_v = [6, 11, 13, 16, 19]
        .map(|h| Format::wib(lang, wib(&format!("2026-10-08T{h:02}:00:00"))).greeting());
    let term_v = ["2026-1", "2026-2", "2026-3", "x"].map(|c| f.term(c));
    let filesize_v = [512.0, 2048.0, 1_990_000.0, 1_048_576.0].map(|b| f.file_size(b));
    let number_v = [f.number(3.256, 2), f.number(12345.675, 2), f.number(2.0, 1)];
    let list_v = [
        f.list(&[]),
        f.list(&["UTS"]),
        f.list(&["UTS", "UAS"]),
        f.list(&["UTS", "Tugas", "UAS"]),
    ];
    let relative_v = [
        (-2.0, "day"),
        (2.0, "day"),
        (0.0, "hour"),
        (5.0, "minute"),
        (-1.0, "hour"),
        (1234.0, "day"),
        (-1.0, "minute"),
    ]
    .map(|(v, u)| relative_time(lang, v, unit(u)));
    let plural_v = [0.0, 1.0, 2.0, -1.0].map(|n| plural_of(lang, n));
    json!({
        "time": each(&|w| json!(f.time(w))),
        "weekday": each(&|w| json!(f.weekday(w))),
        "weekdayShort": each(&|w| json!(f.weekday_short(w))),
        "dayMonth": each(&|w| json!(f.day_month(w))),
        "dateLong": each(&|w| json!(f.date_long(w))),
        "relativeDay": each(&|w| json!(f.relative_day(w))),
        "dueLabel": each(&|w| json!(f.due_label(w))),
        "dayTime": each(&|w| json!(f.day_time(w))),
        "dayTimeWord": each(&|w| json!(f.day_time_word(w))),
        "fromNow": each(&|w| json!(f.from_now(w))),
        "countdown": each(&|w| json!(f.countdown(w))),
        "dayOffset": each(&|w| json!(f.day_offset(w))),
        "dayTimeRange": f.day_time_range(whens[2], whens[3]),
        "timeRange": f.time_range(whens[1], whens[2]),
        "dayRange": dayrange_v,
        "greeting": greeting_v,
        "term": term_v,
        "fileSize": filesize_v,
        "number": number_v,
        "list": list_v,
        "relative": relative_v,
        "plural": plural_v,
    })
}

fn normalise(value: &Value) -> Value {
    match value {
        Value::Number(n) => json!(n.as_f64()),
        Value::Array(items) => Value::Array(items.iter().map(normalise).collect()),
        Value::Object(map) => {
            Value::Object(map.iter().map(|(k, v)| (k.clone(), normalise(v))).collect())
        }
        other => other.clone(),
    }
}

#[test]
fn the_time_words_are_the_typescript_ones() {
    let expected: Value = serde_json::from_str(
        &std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/samples/format.json"
        ))
        .unwrap(),
    )
    .unwrap();
    for (lang, key) in [(Lang::Id, "id"), (Lang::En, "en")] {
        let ours = normalise(&ours(lang));
        let theirs = normalise(&expected[key]);
        for (name, value) in theirs.as_object().unwrap() {
            assert_eq!(&ours[name], value, "{key} {name}");
        }
    }
    assert_eq!(list_of(Lang::En, &["A", "B", "C"]), "A, B and C");
}
