//! SIX's public course catalog as one dataset (`itb/catalog.ts`). The program list comes first, then program
//! pages one at a time, at least 3.5 seconds apart, the Student's own program first. Pages are kept for
//! days; a page that doesn't answer is skipped and tried again later, and one with a new layout marks the
//! source "changed" while every other program stays usable.

use super::catalog_pages::{ListedProgram, ProgramPage, read_program_list, read_program_page};
use super::client::{ClientError, PublicClient};
use crate::clock::Millis;
use crate::errors::{EngineError, ErrorKind};
use crate::sources::source::{Datasets, Feed, SourceContext};
use edunex_core::js;
use edunex_core::models::datasets::ItbCatalog;
use edunex_core::models::{
    CatalogCourse, CatalogMinor, CatalogProgram, CatalogProgramState, CourseCatalog,
};
use regex::Regex;
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering as Atomic};
use std::sync::{Arc, LazyLock};

pub const CATALOG_URL: &str = "https://six.itb.ac.id/pub/kur2024";
pub const CATALOG_HOST: &str = "six.itb.ac.id";
/// SIX is read at human pace: never two catalog pages within this.
pub const CATALOG_GAP_MS: Millis = crate::http::pace::CATALOG_GAP_MS;

const MINUTE: Millis = 60_000;
const HOUR: Millis = 60 * MINUTE;
const DAY: Millis = 24 * HOUR;
/// Pages younger than this are used as they are.
const FRESH: f64 = (3 * DAY) as f64;
/// A page that didn't answer or changed layout is tried again after this.
const RETRY: f64 = DAY as f64;
/// Store progress every few pages, so the screens don't redraw for each one.
const SAVE_EVERY: usize = 5;

fn empty_program(listed: &ListedProgram) -> CatalogProgram {
    CatalogProgram {
        id: listed.id.clone(),
        name: listed.name.clone(),
        faculty: listed.faculty.clone(),
        state: CatalogProgramState::Pending,
        checked_at: None,
        prefix: None,
        required: Vec::new(),
        electives: Vec::new(),
        specializations: Vec::new(),
        multidisciplinary: Vec::new(),
        minors: Vec::new(),
        catalog: Vec::new(),
    }
}

/// The program list read again: programs keep what was read of them; ones no longer listed go.
pub fn with_program_list(
    previous: Option<&CourseCatalog>,
    listed: &[ListedProgram],
    now: f64,
) -> CourseCatalog {
    // `new Map(...)`: a later program with the same id wins.
    let known: HashMap<&str, &CatalogProgram> = previous
        .map(|p| p.programs.iter().map(|p| (p.id.as_str(), p)).collect())
        .unwrap_or_default();
    let programs = listed
        .iter()
        .map(|l| match known.get(l.id.as_str()) {
            Some(old) => CatalogProgram {
                id: l.id.clone(),
                name: l.name.clone(),
                faculty: l.faculty.clone(),
                ..(*old).clone()
            },
            None => empty_program(l),
        })
        .collect();
    tidy(CourseCatalog {
        checked_at: now,
        programs,
        courses: previous.map(|p| p.courses.clone()).unwrap_or_default(),
        minors: previous.map(|p| p.minors.clone()).unwrap_or_default(),
    })
}

/// The first two letters of a code, as `code.slice(0, 2)` cuts it (UTF-16 units).
fn head2(code: &str) -> String {
    let units: Vec<u16> = code.encode_utf16().take(2).collect();
    String::from_utf16_lossy(&units)
}

/// The prefix most of a program's own courses carry ("II" for Sistem dan Teknologi Informasi).
fn prefix_of(codes: &[String]) -> Option<String> {
    // A Map keeps first-seen order, and the sort is stable.
    let mut counts: Vec<(String, usize)> = Vec::new();
    for code in codes {
        let head = head2(code);
        match counts.iter_mut().find(|(h, _)| *h == head) {
            Some((_, n)) => *n += 1,
            None => counts.push((head, 1)),
        }
    }
    js::sort_by(&mut counts, &|a: &(String, usize), b: &(String, usize)| {
        b.1.cmp(&a.1).then_with(|| js::locale_compare(&a.0, &b.0))
    });
    counts.into_iter().next().map(|(head, _)| head)
}

/// A program page read.
pub fn with_program_page(
    catalog: &CourseCatalog,
    id: &str,
    page: &ProgramPage,
    now: f64,
) -> CourseCatalog {
    let own: Vec<String> = page.catalog.iter().map(|c| c.code.clone()).collect();
    let required_codes: HashSet<&str> = page.required.iter().map(|r| r.code.as_str()).collect();
    let programs = catalog
        .programs
        .iter()
        .map(|p| {
            if p.id != id {
                return p.clone();
            }
            CatalogProgram {
                state: CatalogProgramState::Ready,
                checked_at: Some(now),
                prefix: prefix_of(&own),
                required: page.required.clone(),
                electives: own
                    .iter()
                    .filter(|code| !required_codes.contains(code.as_str()))
                    .cloned()
                    .collect(),
                specializations: page.specializations.clone(),
                multidisciplinary: page.multidisciplinary.clone(),
                minors: page.minors.iter().map(|m| m.id.clone()).collect(),
                catalog: own.clone(),
                ..p.clone()
            }
        })
        .collect();
    // A Map by code: insertion order, a later set keeping the first one's place.
    let mut courses = Ordered::new(catalog.courses.iter().map(|c| (c.code.clone(), c.clone())));
    for seen in &page.courses {
        let old_owner = courses.get(&seen.code).and_then(|c| c.owner.clone());
        let known = courses.get(&seen.code).is_some();
        // A program's own catalog tab is the truth for a course; a mention elsewhere only fills a gap.
        if seen.category.is_some() {
            courses.set(
                seen.code.clone(),
                CatalogCourse {
                    code: seen.code.clone(),
                    name: seen.name.clone(),
                    sks: seen.sks,
                    category: seen.category.clone(),
                    owner: old_owner,
                },
            );
        } else if !known {
            courses.set(
                seen.code.clone(),
                CatalogCourse {
                    code: seen.code.clone(),
                    name: seen.name.clone(),
                    sks: seen.sks,
                    category: None,
                    owner: None,
                },
            );
        }
    }
    let mut minors = Ordered::new(catalog.minors.iter().map(|m| (m.id.clone(), m.clone())));
    for minor in &page.minors {
        minors.set(minor.id.clone(), minor.clone());
    }
    tidy(CourseCatalog {
        checked_at: catalog.checked_at,
        programs,
        courses: courses.into_values(),
        minors: minors.into_values(),
    })
}

/// A JavaScript Map: values in first-insertion order.
struct Ordered<T> {
    order: Vec<String>,
    values: HashMap<String, T>,
}

impl<T> Ordered<T> {
    fn new(items: impl Iterator<Item = (String, T)>) -> Self {
        let mut map = Self {
            order: Vec::new(),
            values: HashMap::new(),
        };
        for (key, value) in items {
            map.set(key, value);
        }
        map
    }

    fn get(&self, key: &str) -> Option<&T> {
        self.values.get(key)
    }

    fn set(&mut self, key: String, value: T) {
        if self.values.insert(key.clone(), value).is_none() {
            self.order.push(key);
        }
    }

    fn into_values(mut self) -> Vec<T> {
        self.order
            .iter()
            .filter_map(|key| self.values.remove(key))
            .collect()
    }
}

/// A program page that failed: missing (no answer) or changed (new layout). What was read before stays.
pub fn with_program_failure(
    catalog: &CourseCatalog,
    id: &str,
    state: CatalogProgramState,
    now: f64,
) -> CourseCatalog {
    let programs = catalog
        .programs
        .iter()
        .map(|p| {
            if p.id != id {
                return p.clone();
            }
            // A page read before that doesn't answer now keeps its copy and is tried again next time.
            if state == CatalogProgramState::Missing && p.state == CatalogProgramState::Ready {
                return p.clone();
            }
            CatalogProgram {
                state,
                checked_at: Some(now),
                ..p.clone()
            }
        })
        .collect();
    CourseCatalog {
        programs,
        ..catalog.clone()
    }
}

/// Owners and housekeeping: a course belongs to the program whose own prefix it carries (FI1101 is
/// Fisika's even when another program requires it), and courses or minors no program mentions any more are
/// dropped.
fn tidy(catalog: CourseCatalog) -> CourseCatalog {
    let mut owner_of: HashMap<String, (String, usize)> = HashMap::new();
    for p in &catalog.programs {
        let Some(prefix) = &p.prefix else { continue };
        if prefix.is_empty() {
            continue;
        }
        let count = p
            .catalog
            .iter()
            .filter(|code| code.starts_with(prefix.as_str()))
            .count();
        let best = owner_of.get(prefix);
        // Two programs with the same prefix (a campus copy): the one offering more of those courses owns them.
        let better = match best {
            None => true,
            Some((id, n)) => {
                count > *n || (count == *n && edunex_core::json::js_cmp(&p.id, id).is_lt())
            }
        };
        if better {
            owner_of.insert(prefix.clone(), (p.id.clone(), count));
        }
    }
    let minor_ids: HashSet<&str> = catalog
        .programs
        .iter()
        .flat_map(|p| p.minors.iter().map(String::as_str))
        .collect();
    let mut minors: Vec<CatalogMinor> = catalog
        .minors
        .iter()
        .filter(|m| minor_ids.contains(m.id.as_str()))
        .cloned()
        .collect();
    js::sort_by(&mut minors, &|a: &CatalogMinor, b: &CatalogMinor| {
        js::locale_compare(&a.id, &b.id)
    });
    let mut mentioned: HashSet<&str> = HashSet::new();
    for p in &catalog.programs {
        mentioned.extend(p.catalog.iter().map(String::as_str));
        mentioned.extend(p.required.iter().map(|r| r.code.as_str()));
        for track in p.specializations.iter().chain(&p.multidisciplinary) {
            mentioned.extend(track.courses.iter().map(String::as_str));
        }
    }
    for m in &minors {
        mentioned.extend(m.courses.iter().map(String::as_str));
    }
    let mut courses: Vec<CatalogCourse> = catalog
        .courses
        .iter()
        .filter(|c| mentioned.contains(c.code.as_str()))
        .map(|c| CatalogCourse {
            owner: owner_of.get(&head2(&c.code)).map(|(id, _)| id.clone()),
            ..c.clone()
        })
        .collect();
    js::sort_by(&mut courses, &|a: &CatalogCourse, b: &CatalogCourse| {
        js::locale_compare(&a.code, &b.code)
    });
    CourseCatalog {
        minors,
        courses,
        ..catalog
    }
}

fn due(p: &CatalogProgram, now: f64) -> bool {
    match p.checked_at {
        None => true,
        Some(_) if p.state == CatalogProgramState::Pending => true,
        Some(at) => {
            now - at
                >= if p.state == CatalogProgramState::Ready {
                    FRESH
                } else {
                    RETRY
                }
        }
    }
}

/// `name.toLowerCase().replace(/\s+/g, " ").trim()`.
fn normal(name: &str) -> String {
    crate::html::clean(&name.to_lowercase())
}

/// The Student's own program, once SIX has said which it is (the "six.student" dataset).
fn own_program(context: &dyn SourceContext, catalog: &CourseCatalog) -> Option<String> {
    // Read by name: the SIX side may publish it after this source started.
    let student = context.get_value("six.student")?;
    // SIX's program number is exact; the name alone is shared by a campus copy ("… (Kampus Cirebon)").
    if let Some(code) = student.get("programCode").and_then(Value::as_str)
        && !code.is_empty()
        && catalog.programs.iter().any(|p| p.id == code)
    {
        return Some(code.to_string());
    }
    let program = student
        .get("program")
        .and_then(Value::as_str)
        .filter(|p| !p.is_empty())?;
    let program = normal(program);
    catalog
        .programs
        .iter()
        .find(|p| normal(&p.name) == program)
        .map(|p| p.id.clone())
}

static DEGREE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^[A-Z][0-9][\t\n\x0B\x0C\r \u{a0}\u{1680}\u{2000}-\u{200a}\u{2028}\u{2029}\u{202f}\u{205f}\u{3000}\u{feff}]*-[\t\n\x0B\x0C\r \u{a0}\u{1680}\u{2000}-\u{200a}\u{2028}\u{2029}\u{202f}\u{205f}\u{3000}\u{feff}]*").unwrap()
});
/// `/\(kampus [^)]*\)/i`, with the ASCII-only folding JavaScript's /i has.
static CAMPUS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\((?i-u:kampus) [^)]*\)").unwrap());

/// "S1 - Perencanaan Wilayah dan Kota (Kampus Cirebon)" → "perencanaan wilayah dan kota".
fn base_name(name: &str) -> String {
    let name = DEGREE.replace(name, "");
    normal(&CAMPUS.replace(&name, ""))
}

/// The programs offering this term's Edunex courses ("S1 - Desain Komunikasi Visual" on a course's Edunex
/// page): their pages hold those courses' official names, so a Student without SIX gets them in seconds,
/// not after every program page. A campus copy's course is looked for under the main campus's program too.
fn course_programs(context: &dyn SourceContext, catalog: &CourseCatalog) -> HashSet<String> {
    let outline = context.get_value("edunex.outline");
    let named: HashSet<String> = outline
        .as_ref()
        .and_then(Value::as_object)
        .map(|outlines| {
            outlines
                .values()
                .filter_map(|o| o.get("program").and_then(Value::as_str))
                .filter(|name| !name.is_empty())
                .map(base_name)
                .collect()
        })
        .unwrap_or_default();
    catalog
        .programs
        .iter()
        .filter(|p| named.contains(&base_name(&p.name)))
        .map(|p| p.id.clone())
        .collect()
}

pub fn register_catalog_feed(context: &Arc<dyn SourceContext>) {
    // In SIX's own line: the signed-in SIX source reads the same site. Behind the Student's own SIX pages: the
    // catalog is for the planner, and may take its time. Except the pages that name the Student's own courses
    // (the list of programs the first time, their program's page, the programs of their Edunex courses): every
    // screen names a course SIX's table doesn't by them, so they keep their place in SIX's line.
    let client = PublicClient::new(
        context.transport(),
        context.clock(),
        &context.user_agent(),
        "SIX",
        CATALOG_GAP_MS,
        Some(context.pace(CATALOG_HOST)),
        true,
    );
    // Once per launch, pages whose layout looked changed are read again without waiting a day: an update may
    // read them now.
    let retry_changed = Arc::new(AtomicBool::new(true));
    let ctx = context.clone();
    let mut feed = Feed::new(
        "itb.catalog",
        6 * HOUR,
        30 * MINUTE,
        move |current, _read| run_catalog(&*ctx, &client, &retry_changed, current),
    );
    feed.background = true;
    context.feed(feed);
}

fn run_catalog(
    ctx: &dyn SourceContext,
    client: &PublicClient,
    retry_changed: &AtomicBool,
    current: &dyn Fn() -> bool,
) -> Result<(), EngineError> {
    let now = || ctx.clock().now() as f64;
    let mut catalog = ctx.get::<ItbCatalog>();
    let stale = catalog
        .as_ref()
        .is_none_or(|c| now() - c.checked_at >= FRESH);
    if stale {
        let page = client.text(CATALOG_URL, "text/html", Some(catalog.is_some()))?;
        let listed = read_program_list(&page)?;
        if !current() {
            return Ok(());
        }
        let fresh = with_program_list(catalog.as_ref(), &listed, now());
        ctx.set::<ItbCatalog>(&fresh, &[])?;
        catalog = Some(fresh);
    }
    let mut catalog = catalog.expect("read or kept");

    let mut tried: HashSet<String> = HashSet::new();
    let mut unsaved = 0;
    let save = |catalog: &CourseCatalog, unsaved: &mut usize| -> Result<(), EngineError> {
        if *unsaved > 0 && current() {
            ctx.set::<ItbCatalog>(catalog, &[])?;
        }
        *unsaved = 0;
        Ok(())
    };
    let retrying = retry_changed.load(Atomic::SeqCst);
    loop {
        if !current() {
            return Ok(());
        }
        let at = now();
        let waiting: Vec<&CatalogProgram> = catalog
            .programs
            .iter()
            .filter(|p| {
                !tried.contains(&p.id)
                    && (due(p, at) || (retrying && p.state == CatalogProgramState::Changed))
            })
            .collect();
        if waiting.is_empty() {
            break;
        }
        let own = own_program(ctx, &catalog);
        let courses = course_programs(ctx, &catalog);
        let next = waiting
            .iter()
            .find(|p| Some(&p.id) == own.as_ref())
            .or_else(|| waiting.iter().find(|p| courses.contains(&p.id)))
            .unwrap_or(&waiting[0])
            .id
            .clone();
        tried.insert(next.clone());
        let names = Some(&next) == own.as_ref() || courses.contains(&next);
        let read = client
            .text(&format!("{CATALOG_URL}/{next}"), "text/html", Some(!names))
            .and_then(|page| read_program_page(&page).map_err(ClientError::from));
        catalog = match read {
            Ok(page) => with_program_page(&catalog, &next, &page, now()),
            Err(ClientError {
                status: Some(status),
                ..
            }) if status != 429 => {
                with_program_failure(&catalog, &next, CatalogProgramState::Missing, now())
            }
            Err(ClientError {
                status: None,
                error,
            }) if error.is(ErrorKind::VendorChanged) => {
                with_program_failure(&catalog, &next, CatalogProgramState::Changed, now())
            }
            Err(failure) => {
                // Offline or asked to slow down: keep what was read and stop for now.
                save(&catalog, &mut unsaved)?;
                return Err(failure.error);
            }
        };
        unsaved += 1;
        if names || unsaved >= SAVE_EVERY {
            save(&catalog, &mut unsaved)?;
        }
    }
    save(&catalog, &mut unsaved)?;
    retry_changed.store(false, Atomic::SeqCst);

    if let Some(changed) = catalog
        .programs
        .iter()
        .find(|p| p.state == CatalogProgramState::Changed)
    {
        return Err(EngineError::new(
            ErrorKind::VendorChanged,
            format!(
                "SIX's catalog page for {} ({}) changed",
                changed.name, changed.id
            ),
        ));
    }
    Ok(())
}

/// Every program's state, by id: for tests and the report.
pub fn states(catalog: &CourseCatalog) -> BTreeMap<String, CatalogProgramState> {
    catalog
        .programs
        .iter()
        .map(|p| (p.id.clone(), p.state))
        .collect()
}
