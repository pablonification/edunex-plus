//! SIX's public course catalog (`test/engine/itb-catalog.test.ts`, `reachability.test.ts`): every Sarjana
//! program's required courses, own courses, specializations and minors, read politely (one page at a time,
//! at least 3.5 s apart), kept for days, and robust to pages that fail. Feeds run by hand on the pretend ITB.

mod itb_world;

use edunex_core::models::{CatalogProgram, CatalogProgramState, CourseCatalog};
use edunex_engine::errors::ErrorKind;
use itb_world::{DAY, HOUR, Launch};
use regex::Regex;
use serde_json::{Value, json};

fn catalog(h: &Launch) -> CourseCatalog {
    serde_json::from_value(h.dataset("itb.catalog").expect("a catalog")).unwrap()
}

fn program(h: &Launch, id: &str) -> CatalogProgram {
    catalog(h)
        .programs
        .into_iter()
        .find(|p| p.id == id)
        .unwrap()
}

fn course(h: &Launch, code: &str) -> Option<Value> {
    let catalog = h.dataset("itb.catalog")?;
    catalog["courses"]
        .as_array()?
        .iter()
        .find(|c| c["code"] == code)
        .cloned()
}

fn ids(h: &Launch, state: CatalogProgramState) -> Vec<String> {
    let mut ids: Vec<String> = catalog(h)
        .programs
        .into_iter()
        .filter(|p| p.state == state)
        .map(|p| p.id)
        .collect();
    ids.sort();
    ids
}

#[test]
fn reads_every_sarjana_program_and_the_recorded_program_pages() {
    let h = Launch::new(&[]);
    h.run("itb.catalog").unwrap();
    let all = catalog(&h);
    assert_eq!(all.programs.len(), 53);
    assert_eq!(ids(&h, CatalogProgramState::Ready), ["154", "174", "182"]);
    // The others aren't in the recording (the pretend SIX answers 404): skipped, not failed.
    assert_eq!(ids(&h, CatalogProgramState::Missing).len(), 50);

    let sti = program(&h, "182");
    assert_eq!(
        (
            sti.name.as_str(),
            sti.faculty.as_str(),
            sti.prefix.as_deref()
        ),
        ("Sistem dan Teknologi Informasi", "STEI", Some("II"))
    );
    let required: Vec<(String, f64)> = sti
        .required
        .iter()
        .map(|r| (r.code.clone(), r.semester))
        .collect();
    assert_eq!(
        required[..4],
        [
            ("MA1101".into(), 1.0),
            ("II1200".into(), 2.0),
            ("FI1101".into(), 1.0),
            ("IF1210".into(), 2.0)
        ]
    );
    assert!(
        sti.required
            .iter()
            .any(|r| r.semester == 7.0 && r.code == "II4090")
    );
    assert_eq!(sti.specializations.len(), 2);
    assert_eq!(sti.specializations[0].name, "Keamanan dan Privasi Siber");
    assert_eq!(sti.specializations[0].sks, 12.0);
    assert_eq!(
        sti.specializations[0].courses,
        ["II4021", "II4022", "II4023", "II4024"]
    );
    assert_eq!(
        (
            sti.specializations[1].name.as_str(),
            sti.specializations[1].sks
        ),
        ("Sistem Informasi Cerdas", 12.0)
    );
    // Electives: its own courses that aren't required.
    assert!(sti.electives.contains(&"II4021".into()) && sti.electives.contains(&"II4010".into()));
    assert!(!sti.electives.contains(&"II1200".into()));
    assert!(sti.minors.contains(&"1810".into()));
    let minor = all.minors.iter().find(|m| m.id == "1810").unwrap();
    assert_eq!(
        serde_json::to_value(minor).unwrap(),
        json!({ "id": "1810", "program": "Matematika", "name": "Program Minor Matematika", "sks": 16.0, "courses": ["MA2121", "MA2181", "MA2231", "MA3131"] })
    );
    // Desain Komunikasi Visual has a multidisciplinary package.
    let dkv = program(&h, "174");
    assert_eq!(dkv.multidisciplinary.len(), 1);
    assert_eq!(
        (
            dkv.multidisciplinary[0].name.as_str(),
            dkv.multidisciplinary[0].sks
        ),
        ("Bisnis DKV Digital", 30.0)
    );

    assert_eq!(
        course(&h, "II2210").unwrap(),
        json!({ "code": "II2210", "name": "Teknologi Platform", "sks": 3.0, "category": "Kuliah", "owner": "182" })
    );
    assert_eq!(course(&h, "II4090").unwrap()["category"], "Kerja Praktik");
    assert_eq!(course(&h, "II4090").unwrap()["owner"], "182");
    assert_eq!(course(&h, "PL4111").unwrap()["owner"], "154");
    // Listed in this program's semester 1, but not its course: its own program (Matematika, Fisika) isn't read.
    let ma = course(&h, "MA1101").unwrap();
    assert_eq!(
        (
            ma["name"].as_str(),
            ma["sks"].as_f64(),
            &ma["category"],
            &ma["owner"]
        ),
        (Some("Matematika I"), Some(4.0), &Value::Null, &Value::Null)
    );
    assert_eq!(course(&h, "FI1101").unwrap()["owner"], Value::Null);
}

#[test]
fn a_course_belongs_to_the_program_whose_code_prefix_it_carries() {
    let h = Launch::new(&[]);
    // Fisika's page, made from a recorded one with its own courses renamed to Fisika's prefix.
    let renamed = Regex::new(r"(>\s*)II(\d{3}[0-9X]\s*<)")
        .unwrap()
        .replace_all(&h.itb.page("/pub/kur2024/182"), "${1}FI${2}")
        .into_owned();
    h.itb.set_page("/pub/kur2024/102", renamed);
    h.run("itb.catalog").unwrap();
    assert_eq!(program(&h, "102").prefix.as_deref(), Some("FI"));
    // FI1101 is required in semester 1 by Sistem dan Teknologi Informasi, and owned by Fisika.
    assert!(
        program(&h, "182")
            .required
            .iter()
            .any(|r| r.code == "FI1101" && r.semester == 1.0)
    );
    assert_eq!(course(&h, "FI1101").unwrap()["owner"], "102");
    assert_eq!(course(&h, "II2210").unwrap()["owner"], "182");
}

#[test]
fn fetches_one_page_at_a_time_at_least_three_and_a_half_seconds_apart() {
    let h = Launch::new(&[]);
    h.run("itb.catalog").unwrap();
    let seen = h.itb.seen("six.itb.ac.id");
    assert_eq!(seen[0].path, "/pub/kur2024");
    assert_eq!(seen.len(), 54);
    let gaps: Vec<i64> = seen.windows(2).map(|w| w[1].at - w[0].at).collect();
    assert!(*gaps.iter().min().unwrap() >= 3_500, "{gaps:?}");
}

#[test]
fn is_kept_for_days_nothing_is_fetched_again_the_same_day_or_on_restart() {
    let h = Launch::new(&[]);
    h.run("itb.catalog").unwrap();
    let before = h.itb.catalog_paths().len();
    h.wait(13 * HOUR);
    h.run("itb.catalog").unwrap();
    let again = h.again();
    again.run("itb.catalog").unwrap();
    assert_eq!(h.itb.catalog_paths().len(), before);
    assert_eq!(ids(&again, CatalogProgramState::Ready).len(), 3);
    // After a few days it's read again.
    again.wait(3 * DAY);
    again.run("itb.catalog").unwrap();
    assert!(h.itb.catalog_paths().len() > before);
}

#[test]
fn a_program_page_answering_500_is_skipped_the_rest_is_read_and_its_tried_again_later() {
    let h = Launch::new(&[]);
    h.itb.fail(r"^/pub/kur2024/174$", 500, 1);
    h.run("itb.catalog").unwrap();
    let dkv = program(&h, "174");
    assert_eq!(dkv.state, CatalogProgramState::Missing);
    assert!(dkv.required.is_empty());
    assert_eq!(program(&h, "182").state, CatalogProgramState::Ready);
    assert_eq!(program(&h, "154").state, CatalogProgramState::Ready);
    h.wait(DAY);
    h.run("itb.catalog").unwrap();
    assert_eq!(program(&h, "174").state, CatalogProgramState::Ready);
}

#[test]
fn a_changed_layout_says_six_changed_for_that_program_and_the_others_stay_usable() {
    let h = Launch::new(&[]);
    h.itb
        .change_layout("/pub/kur2024/182", "<th>Kategori</th>", "<th>Jenis</th>");
    let error = h.run("itb.catalog").unwrap_err();
    assert_eq!(program(&h, "182").state, CatalogProgramState::Changed);
    assert_eq!(program(&h, "154").state, CatalogProgramState::Ready);
    assert_eq!(course(&h, "PL4111").unwrap()["owner"], "154");
    assert_eq!(course(&h, "PL4111").unwrap()["category"], "Kuliah");
    assert_eq!(error.kind, ErrorKind::VendorChanged);
    assert_eq!(
        error.message,
        "SIX's catalog page for Sistem dan Teknologi Informasi (182) changed"
    );
}

/// The required courses' and own courses' tables of a recorded page, emptied as SIX shows a new program.
fn emptied_new_program(h: &Launch) {
    let page = h.itb.page("/pub/kur2024/174");
    let table_in = |pane: &str| {
        let start = page[page.find(&format!("id=\"{pane}\"")).unwrap()..]
            .find("<table")
            .unwrap()
            + page.find(&format!("id=\"{pane}\"")).unwrap();
        let end = start + page[start..].find("</table>").unwrap();
        page[start..end].to_string()
    };
    let required = table_in("wajib");
    let own = table_in("katalog");
    let no_required = Regex::new(r"<tr><td[\s\S]*?</tr>")
        .unwrap()
        .replace_all(
            &required,
            r#"<tr><td colspan="3"></td><td colspan="3"></td></tr>"#,
        )
        .into_owned();
    let no_own = Regex::new(r"<tr><td[\s\S]*$")
        .unwrap()
        .replace(&own, "")
        .into_owned();
    for (table, emptied) in [(&required, &no_required), (&own, &no_own)] {
        assert!(table.contains("<a href"));
        assert!(emptied.contains("<th"));
        assert!(!emptied.contains("<a href"));
    }
    h.itb
        .change_layout("/pub/kur2024/174", &required, &no_required);
    h.itb.change_layout("/pub/kur2024/174", &own, &no_own);
}

#[test]
fn a_new_program_six_hasnt_filled_in_reads_as_no_required_courses_not_a_changed_page() {
    let h = Launch::new(&[]);
    emptied_new_program(&h);
    let ran = h.run("itb.catalog");
    let dkv = program(&h, "174");
    assert_eq!(dkv.state, CatalogProgramState::Ready);
    assert!(dkv.required.is_empty());
    assert!(
        catalog(&h)
            .courses
            .iter()
            .all(|c| c.owner.as_deref() != Some("174"))
    );
    assert!(ran.is_ok(), "{ran:?}");
}

#[test]
fn a_changed_page_is_read_again_at_the_next_launch_not_before_a_day_within_one() {
    let h = Launch::new(&[]);
    h.itb
        .change_layout("/pub/kur2024/182", "<th>Kategori</th>", "<th>Jenis</th>");
    let _ = h.run("itb.catalog");
    assert_eq!(program(&h, "182").state, CatalogProgramState::Changed);
    h.wait(7 * HOUR);
    let _ = h.run("itb.catalog");
    let reads_of_182 = |h: &Launch| {
        h.itb
            .catalog_paths()
            .iter()
            .filter(|p| *p == "/pub/kur2024/182")
            .count()
    };
    assert_eq!(reads_of_182(&h), 1);
    let before = h.itb.catalog_paths().len();
    // The next launch: say, an update that reads the new layout.
    h.itb
        .change_layout("/pub/kur2024/182", "<th>Jenis</th>", "<th>Kategori</th>");
    let again = h.again();
    again.run("itb.catalog").unwrap();
    assert_eq!(program(&again, "182").state, CatalogProgramState::Ready);
    // Only that page was read again.
    assert_eq!(h.itb.catalog_paths().len(), before + 1);
}

#[test]
fn reads_elective_slot_codes_with_x_y_or_z_inside() {
    let h = Launch::new(&[]);
    h.itb.change_layout("/pub/kur2024/182", "II4090", "II40X0");
    h.itb.change_layout("/pub/kur2024/154", "PL4111", "PL4XYZ");
    h.run("itb.catalog").unwrap();
    assert_eq!(program(&h, "182").state, CatalogProgramState::Ready);
    assert!(
        program(&h, "182")
            .required
            .iter()
            .any(|r| r.code == "II40X0" && r.semester == 7.0)
    );
    assert_eq!(program(&h, "154").state, CatalogProgramState::Ready);
    assert_eq!(course(&h, "PL4XYZ").unwrap()["owner"], "154");
}

#[test]
fn a_changed_program_list_is_a_vendor_change_and_stores_nothing() {
    let h = Launch::new(&[]);
    h.itb
        .change_layout("/pub/kur2024", "No Prodi", "Kode Prodi");
    let error = h.run("itb.catalog").unwrap_err();
    assert!(h.dataset("itb.catalog").is_none());
    assert_eq!(error.kind, ErrorKind::VendorChanged);
    assert_eq!(
        error.message,
        "SIX's catalog program list: columns are \"Fakultas, Kode Prodi, Program Studi\""
    );
    assert!(h.itb.catalog_paths().iter().all(|p| p == "/pub/kur2024"));
}

#[test]
fn offline_with_a_cached_copy_the_catalog_stays_and_the_run_says_offline() {
    let first = Launch::new(&[]);
    first.run("itb.catalog").unwrap();
    first.wait(4 * DAY);
    *first.itb.offline.lock().unwrap() = true;
    let again = first.again();
    let error = again.run("itb.catalog").unwrap_err();
    assert_eq!(error.kind, ErrorKind::Offline);
    assert_eq!(ids(&again, CatalogProgramState::Ready).len(), 3);
    assert_eq!(course(&again, "II2210").unwrap()["owner"], "182");
}

#[test]
fn dropping_offline_halfway_keeps_the_programs_already_read_and_tries_again_quietly() {
    let h = Launch::new(&[]);
    *h.itb.offline_after.lock().unwrap() = Some("/pub/kur2024/182".into());
    let error = h.run("itb.catalog").unwrap_err();
    // A background read: nothing the Student can act on, and the calendar they see is fine.
    assert!(h.context.feed_named("itb.catalog").unwrap().background);
    assert_eq!(error.kind, ErrorKind::Offline);
    // Sistem dan Teknologi Informasi comes before Perencanaan Wilayah dan Kota in SIX's list.
    assert_eq!(program(&h, "182").state, CatalogProgramState::Ready);
    assert_eq!(program(&h, "154").state, CatalogProgramState::Pending);
    // Back online, the next run reads the rest.
    *h.itb.offline.lock().unwrap() = false;
    h.wait(6 * HOUR);
    h.run("itb.catalog").unwrap();
    assert_eq!(program(&h, "154").state, CatalogProgramState::Ready);
}

#[test]
fn reads_the_students_own_program_first() {
    let student = json!({
        "nim": "18223901", "name": "Dimas Pratama", "studentId": "2021000001", "term": "2026-1",
        "program": "Perencanaan Wilayah dan Kota", "programCode": "154",
    });
    let h = Launch::new(&[("six.student", student)]);
    h.run("itb.catalog").unwrap();
    assert_eq!(
        h.itb.catalog_paths()[..2],
        ["/pub/kur2024", "/pub/kur2024/154"]
    );
    assert_eq!(program(&h, "154").state, CatalogProgramState::Ready);
}

#[test]
fn without_six_reads_first_the_programs_offering_the_students_edunex_courses() {
    let outline = |program: &str| json!({ "lecturer": null, "credits": null, "program": program, "modules": [], "grade": null });
    let value = json!({
        "DK4073": outline("S1 - Desain Komunikasi Visual"),
        "PL3002": outline("S1 - Perencanaan Wilayah dan Kota (Kampus Cirebon)"),
        "KU5014": outline("Mata Kuliah Umum (MKU)"),
    });
    let h = Launch::new(&[("edunex.outline", value)]);
    h.run("itb.catalog").unwrap();
    // In SIX's list order: Perencanaan Wilayah dan Kota (and its Cirebon copy), then Desain Komunikasi Visual.
    assert_eq!(
        h.itb.catalog_paths()[..4],
        [
            "/pub/kur2024",
            "/pub/kur2024/154",
            "/pub/kur2024/156",
            "/pub/kur2024/174"
        ]
    );
    assert_eq!(
        course(&h, "DK4073").unwrap()["name"],
        "Komunikasi Pemasaran"
    );
    assert_eq!(
        course(&h, "PL3002").unwrap()["name"],
        "Ekonomi dan Inovasi dalam Perencanaan"
    );
}

#[test]
fn a_run_whose_session_ended_stores_nothing_more() {
    let h = Launch::new(&[]);
    // The run ends (the engine stopped) after the program list and two pages.
    let current = || h.itb.catalog_paths().len() < 3;
    h.run_while("itb.catalog", &current).unwrap();
    let saved = catalog(&h);
    assert!(
        saved
            .programs
            .iter()
            .all(|p| p.state == CatalogProgramState::Pending)
    );
}
