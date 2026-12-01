//! How long the Rust engine takes over SIX's recorded pages: parsing each page and reading it, as
//! `six_bench.mjs` times the TypeScript engine on Node. Ignored in plain runs; in the shipped profile:
//!
//!   cargo test -p edunex-engine --release --test six_bench -- --ignored --nocapture

use edunex_engine::html;
use edunex_engine::sources::six::readers::{
    bills, curriculum, krs, progress, syllabus, transcript,
};
use edunex_engine::sources::six::status::read_status_page;
use edunex_engine::sources::six::timetable::read_timetable;
use edunex_engine::sources::skipped::Skipped;
use std::hint::black_box;
use std::path::Path;
use std::time::{Duration, Instant};

type Read = fn(&str);

const PAGES: [(&str, Read); 10] = [
    ("statusmhs.html", |h| {
        drop(black_box(read_status_page(h, "18223901")))
    }),
    ("kelas-jadwal-mahasiswa-2021000001.html", |h| {
        drop(black_box(read_timetable(h, "202610", &Skipped::new())))
    }),
    ("statusmhs-transkrip-historis-2021000001.html", |h| {
        let ipk = Some(transcript::SixIpk {
            value: Some(3.26),
            sks: Some(125.0),
        });
        drop(black_box(transcript::read_transcript(
            h,
            ipk,
            &Skipped::new(),
        )))
    }),
    ("statusmhs-transkrip-kurikulum-2021000001.html", |h| {
        drop(black_box(progress::read_progress(h, &Skipped::new())))
    }),
    ("registrasi-rencanastudi-2021000001.html", |h| {
        drop(black_box(krs::read_krs(h, &Skipped::new())))
    }),
    ("keuangan.html", |h| {
        drop(black_box(bills::read_bills(h, &Skipped::new())))
    }),
    ("kurikulum-kurikulum-list.html", |h| {
        drop(black_box(curriculum::read_curriculum_list(
            h,
            &Skipped::new(),
        )))
    }),
    ("kurikulum-kurikulum-1047-struktur.html", |h| {
        drop(black_box(curriculum::read_curriculum_structure(
            h,
            &Skipped::new(),
        )))
    }),
    ("statusmhs-program-integrasi-riwayat-2021000001.html", |h| {
        drop(black_box(curriculum::read_schemes(h, &Skipped::new())))
    }),
    ("kurikulum-silabus-47837-view.html", |h| {
        drop(black_box(syllabus::read_syllabus(h, "47837")))
    }),
];

/// Median time per run of `work`, after warming up, over about a second.
fn time(mut work: impl FnMut()) -> Duration {
    for _ in 0..20 {
        work();
    }
    let mut runs = Vec::new();
    let until = Instant::now() + Duration::from_secs(1);
    while Instant::now() < until || runs.len() < 20 {
        let start = Instant::now();
        work();
        runs.push(start.elapsed());
    }
    runs.sort();
    runs[runs.len() / 2]
}

#[test]
#[ignore = "a benchmark: run it in release"]
fn six_pages_parse_and_read() {
    let (mut parse_total, mut read_total) = (Duration::ZERO, Duration::ZERO);
    for (name, read) in PAGES {
        let page = std::fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../test/fixtures/six")
                .join(name),
        )
        .unwrap();
        let parse = time(|| drop(black_box(html::parse(black_box(&page)))));
        let whole = time(|| read(black_box(&page)));
        parse_total += parse;
        read_total += whole;
        println!(
            "{name:48} {:5} KB  parse {:7} us  read {:7} us",
            page.len() / 1024,
            parse.as_micros(),
            whole.as_micros()
        );
    }
    println!(
        "total parse {:.3} ms; read {:.3} ms",
        parse_total.as_secs_f64() * 1e3,
        read_total.as_secs_f64() * 1e3
    );
}
