//! What a course's page reasons with that `course_materials.rs` and `course_meetings.rs` don't have yet
//! (`src/core/course-materials.ts`, `src/core/course-meetings.ts`): what kind each material is and what opening it
//! does, the course outline's modules, a module's content counts, which day an online-class link is for, and the
//! meetings' states. Beranda reads the link's day; the course page the rest.

use crate::models::{CourseModule, CourseOutline, Material, PresenceSession};
use crate::wib::wib_day;
use regex::Regex;
use std::sync::LazyLock;

/// What a material is, as Edunex's website reads its type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MaterialKind {
    Pdf,
    Vicon,
    Note,
    Video,
    Audio,
    Link,
    File,
    Image,
    Page,
    Interactive,
    Other,
}

impl MaterialKind {
    pub fn key(self) -> &'static str {
        match self {
            MaterialKind::Pdf => "pdf",
            MaterialKind::Vicon => "vicon",
            MaterialKind::Note => "note",
            MaterialKind::Video => "video",
            MaterialKind::Audio => "audio",
            MaterialKind::Link => "link",
            MaterialKind::File => "file",
            MaterialKind::Image => "image",
            MaterialKind::Page => "page",
            MaterialKind::Interactive => "interactive",
            MaterialKind::Other => "other",
        }
    }
}

/// Edunex's online-class (Vicon) types and the service each one is.
pub const VICON_PROVIDERS: [(&str, &str); 5] = [
    ("ms-teams", "Microsoft Teams"),
    ("zoom", "Zoom"),
    ("google-meet", "Google Meet"),
    ("cloudx", "CloudX"),
    ("webex", "Webex"),
];

static UPLOAD_TYPE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[a-z0-9]{2,5}$").expect("upload type"));

pub fn material_kind(kind: &str) -> MaterialKind {
    if VICON_PROVIDERS.iter().any(|(t, _)| *t == kind) {
        return MaterialKind::Vicon;
    }
    match kind {
        "pdf" => MaterialKind::Pdf,
        "text" => MaterialKind::Note,
        "video" => MaterialKind::Video,
        "audio" => MaterialKind::Audio,
        "url" => MaterialKind::Link,
        "file" => MaterialKind::File,
        "board" => MaterialKind::Image,
        "html" => MaterialKind::Page,
        "scorm" | "h5p" => MaterialKind::Interactive,
        _ if UPLOAD_TYPE.is_match(kind) => MaterialKind::File,
        _ => MaterialKind::Other,
    }
}

/// An upload's extension as Edunex's type names it (".zip"); None for Edunex's own kinds.
pub fn upload_extension(kind: &str) -> Option<String> {
    let own = VICON_PROVIDERS.iter().any(|(t, _)| *t == kind)
        || matches!(
            kind,
            "pdf"
                | "text"
                | "video"
                | "audio"
                | "url"
                | "file"
                | "board"
                | "html"
                | "scorm"
                | "h5p"
        );
    (!own && UPLOAD_TYPE.is_match(kind)).then(|| format!(".{kind}"))
}

/// The course's introduction "module": Edunex's course page itself, keyed apart from real modules.
pub fn intro_module(course_id: f64) -> f64 {
    -course_id
}

fn month_number(name: &str) -> Option<u32> {
    Some(match name.to_lowercase().as_str() {
        "januari" | "jan" | "january" => 1,
        "februari" | "feb" | "february" => 2,
        "maret" | "mar" | "march" => 3,
        "april" | "apr" => 4,
        "mei" | "may" => 5,
        "juni" | "jun" | "june" => 6,
        "juli" | "jul" | "july" => 7,
        "agustus" | "agu" | "agt" | "ags" | "aug" | "august" => 8,
        "september" | "sep" | "sept" => 9,
        "oktober" | "okt" | "oct" | "october" => 10,
        "november" | "nov" => 11,
        "desember" | "des" | "dec" | "december" => 12,
        _ => return None,
    })
}

// "9 Oktober 2026", "Jumat, 11 September": a day a lecturer writes in a title. `\b` is JavaScript's (ASCII).
static NAMED_DAY: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?-u:\b)(\d{1,2})\s+([A-Za-z]+)\.?(?:\s+(\d{4}))?(?-u:\b)").expect("named day")
});

/// The days a text names: "2026-10-09", or "10-09" when it gives no year.
pub fn named_days(text: &str) -> Vec<String> {
    let mut days = Vec::new();
    for m in NAMED_DAY.captures_iter(text) {
        let Some(month) = month_number(&m[2]) else {
            continue;
        };
        let day: u32 = m[1].parse().unwrap_or(0);
        if !(1..=31).contains(&day) {
            continue;
        }
        let month_day = format!("{month:02}-{:0>2}", &m[1]);
        days.push(match m.get(3) {
            Some(year) => format!("{}-{month_day}", year.as_str()),
            None => month_day,
        });
    }
    days
}

/// Whether an online-class link is for a class on `day`: the day its title names, else the day it was posted or
/// changed. Last month's link is never today's meeting.
pub fn link_is_for(material: &Material, day: &str) -> bool {
    let named = named_days(&material.title);
    if !named.is_empty() {
        return named
            .iter()
            .any(|one| one == day || Some(one.as_str()) == day.get(5..));
    }
    [material.posted_at, material.updated_at]
        .iter()
        .flatten()
        .any(|at| wib_day(*at) == day)
}

/// A URL's scheme and host, as `new URL()` reads the simple ones; None for anything else (or with a user in it).
fn scheme_host(url: &str) -> Option<(&str, String)> {
    let (scheme, rest) = url.split_once("://")?;
    let authority = rest.split(['/', '?', '#']).next()?;
    if authority.contains('@') || authority.is_empty() {
        return None;
    }
    let host = authority.rsplit_once(':').map_or(authority, |(h, port)| {
        if port.bytes().all(|b| b.is_ascii_digit()) {
            h
        } else {
            authority
        }
    });
    Some((scheme, host.to_ascii_lowercase()))
}

fn host_is(host: &str, domain: &str) -> bool {
    host == domain || host.ends_with(&format!(".{domain}"))
}

/// Where Edunex keeps files: its storage on Azure, its API, ITB's own sites.
pub fn is_edunex_file(url: &str) -> bool {
    scheme_host(url).is_some_and(|(scheme, host)| {
        scheme == "https"
            && (host.ends_with(".blob.core.windows.net")
                || host == "api-edunex.cognisia.id"
                || host_is(&host, "itb.ac.id"))
    })
}

/// Edunex, SIX, ITB and the online-class services: the only pages the app's own links open (`isOfficialUrl`).
pub fn is_official_url(url: &str) -> bool {
    scheme_host(url).is_some_and(|(scheme, host)| {
        scheme == "https"
            && (host_is(&host, "itb.ac.id")
                || host == "goitb.id"
                || host == "api-edunex.cognisia.id"
                || host == "teams.microsoft.com"
                || host == "teams.live.com"
                || host_is(&host, "zoom.us")
                || host == "meet.google.com"
                || host_is(&host, "webex.com"))
    })
}

/// A web page a lecturer linked to: http or https with a host, never with a user in it (`isWebLink`).
pub fn is_web_link(url: &str) -> bool {
    scheme_host(url).is_some_and(|(scheme, _)| scheme == "https" || scheme == "http")
}

/// Where a link goes, as the Student reads it: "docs.google.com".
pub fn link_host(url: &str) -> Option<String> {
    scheme_host(url).map(|(_, host)| host.trim_start_matches("www.").to_string())
}

/// A material's own place on Edunex's website: its module's page, or the course's.
pub fn edunex_material_url(material: &Material) -> String {
    let n = crate::json::number_to_string;
    match material.module_id {
        None => crate::links::edunex_course_url(material.course_id),
        Some(module) => format!(
            "https://edunex.itb.ac.id/courses/{}/preview/{}",
            n(material.course_id),
            n(module)
        ),
    }
}

/// What opening a material does (`materialAction`).
#[derive(Debug, Clone, PartialEq)]
pub enum MaterialAction {
    Download {
        url: String,
        name: String,
    },
    Join(String),
    /// Drawn right on the page: the lecturer's HTML.
    Note(String),
    Image(String),
    Open(String),
    Edunex(String),
}

pub fn material_action(material: &Material) -> MaterialAction {
    let content = material.content.as_deref().unwrap_or("").trim().to_string();
    let edunex = MaterialAction::Edunex(edunex_material_url(material));
    let elsewhere = if is_web_link(&content) {
        MaterialAction::Open(content.clone())
    } else {
        edunex.clone()
    };
    match material_kind(&material.r#type) {
        MaterialKind::Pdf | MaterialKind::File | MaterialKind::Video | MaterialKind::Audio => {
            if is_edunex_file(&content) {
                MaterialAction::Download {
                    name: file_name(material),
                    url: content,
                }
            } else {
                elsewhere
            }
        }
        MaterialKind::Vicon => {
            if is_official_url(&content) {
                MaterialAction::Join(content)
            } else {
                edunex
            }
        }
        MaterialKind::Note => MaterialAction::Note(content),
        MaterialKind::Link => elsewhere,
        MaterialKind::Image => {
            if is_edunex_file(&content) {
                MaterialAction::Image(content)
            } else {
                elsewhere
            }
        }
        _ => edunex,
    }
}

/// A name the file system accepts, readable (`safeFileName`).
pub fn safe_file_name(name: &str, max: usize) -> String {
    let replaced: String = name
        .chars()
        .map(|c| {
            if "/\\:*?\"<>|".contains(c) || (c as u32) < 0x20 {
                '-'
            } else {
                c
            }
        })
        .collect();
    let mut clean: String = replaced.split_whitespace().collect::<Vec<_>>().join(" ");
    clean = clean.chars().take(max).collect();
    let clean = clean
        .trim_end_matches(['.', ' '])
        .trim_start_matches('.')
        .to_string();
    let reserved = ["con", "prn", "aux", "nul"].contains(&clean.to_lowercase().as_str())
        || (clean.len() == 4
            && (clean.to_lowercase().starts_with("com")
                || clean.to_lowercase().starts_with("lpt"))
            && clean.as_bytes()[3].is_ascii_digit());
    if clean.is_empty() {
        "file".into()
    } else if reserved {
        format!("{clean}-")
    } else {
        clean
    }
}

/// The file's name when saved: the lecturer's title with the file's extension (`fileName`).
pub fn file_name(material: &Material) -> String {
    let from_url = material.content.as_deref().and_then(|url| {
        let path = url.split(['?', '#']).next()?;
        let last = path.rsplit('/').next()?;
        let (_, ext) = last.rsplit_once('.')?;
        (2..=5)
            .contains(&ext.len())
            .then(|| ext.chars().all(|c| c.is_ascii_alphanumeric()))
            .filter(|ok| *ok)?;
        Some(format!(".{}", ext.to_lowercase()))
    });
    let ext = if material.r#type == "pdf" {
        ".pdf".to_string()
    } else {
        from_url
            .or_else(|| upload_extension(&material.r#type))
            .unwrap_or_default()
    };
    let mut base = material.title.trim().to_string();
    if !ext.is_empty() && base.to_lowercase().ends_with(&ext) {
        base.truncate(base.len() - ext.len());
    }
    format!("{}{ext}", safe_file_name(&base, 120))
}

/// What a module holds, by kind, for its line: Tasks, PDFs, videos… (`contentCounts`).
pub fn content_counts(materials: &[Material], tasks: usize) -> Vec<(&'static str, usize)> {
    let order = [
        "task", "pdf", "video", "vicon", "note", "link", "image", "file",
    ];
    let mut counts = [0usize; 8];
    counts[0] = tasks;
    for m in materials {
        let shown = match material_kind(&m.r#type) {
            MaterialKind::Pdf => "pdf",
            MaterialKind::Vicon => "vicon",
            MaterialKind::Note => "note",
            MaterialKind::Video => "video",
            MaterialKind::Link => "link",
            MaterialKind::Image => "image",
            _ => "file",
        };
        let i = order.iter().position(|k| *k == shown).expect("a kind");
        counts[i] += 1;
    }
    order
        .iter()
        .zip(counts)
        .filter(|(_, n)| *n > 0)
        .map(|(k, n)| (*k, n))
        .collect()
}

/// The entry the Modul tab opens on: the newest with something in it, the class's own before the joint class's.
pub fn newest_with_content(entries: &[(bool, Option<f64>, bool)]) -> usize {
    let mut best: Option<usize> = None;
    for (i, (has, at, parent)) in entries.iter().enumerate() {
        if !has {
            continue;
        }
        let Some(b) = best else {
            best = Some(i);
            continue;
        };
        let (_, b_at, b_parent) = entries[b];
        if *parent != b_parent {
            if !parent {
                best = Some(i);
            }
            continue;
        }
        if at.unwrap_or(0.0) >= b_at.unwrap_or(0.0) {
            best = Some(i);
        }
    }
    best.unwrap_or(0)
}

/// A Presence window open now on the course (`openPresence`): the first one that hasn't recorded the Student.
pub fn open_presence(presence: &[PresenceSession], now: f64) -> Option<&PresenceSession> {
    open_presences(presence, now).into_iter().next()
}

/// Every Presence window open now that hasn't recorded the Student.
pub fn open_presences(presence: &[PresenceSession], now: f64) -> Vec<&PresenceSession> {
    presence
        .iter()
        .filter(|p| {
            p.opens_at <= now
                && now < p.closes_at
                && !p.recorded.as_ref().is_some_and(|r| r.present)
        })
        .collect()
}

/// One of the course's opened modules (`OutlineEntry`).
#[derive(Debug, Clone, PartialEq)]
pub struct OutlineEntry {
    pub module: CourseModule,
    /// Its number on Edunex: its place among its own Edunex course's modules, from 1, unopened ones counted too.
    pub number: f64,
    /// It sits in the class's parent course.
    pub parent: bool,
}

/// The course's opened modules as Edunex numbers them: the class's own course first, then its parent's.
pub fn outline_entries(outline: &CourseOutline, main_course_id: f64) -> Vec<OutlineEntry> {
    // Data saved before Edunex's own numbers were kept: the place among the opened ones.
    let mut counts: Vec<(f64, f64)> = Vec::new();
    outline
        .modules
        .iter()
        .map(|module| {
            let seen = counts
                .iter()
                .find(|(c, _)| *c == module.course_id)
                .map_or(0.0, |(_, n)| *n);
            let number = module.number.unwrap_or(seen + 1.0);
            match counts.iter_mut().find(|(c, _)| *c == module.course_id) {
                Some(slot) => slot.1 = number,
                None => counts.push((module.course_id, number)),
            }
            OutlineEntry {
                module: module.clone(),
                number,
                parent: module.course_id != main_course_id,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_days_a_title_names() {
        assert_eq!(
            named_days("Link Teams Pertemuan 03: Jumat, 9 Oktober 2026"),
            ["2026-10-09"]
        );
        assert_eq!(named_days("Kuliah 11 September"), ["09-11"]);
        assert!(named_days("Pertemuan 3").is_empty());
    }

    #[test]
    fn kinds_follow_edunex() {
        assert_eq!(material_kind("ms-teams"), MaterialKind::Vicon);
        assert_eq!(material_kind("text"), MaterialKind::Note);
        assert_eq!(material_kind("pptx"), MaterialKind::File);
        assert_eq!(material_kind("something-else"), MaterialKind::Other);
        assert_eq!(upload_extension("zip").as_deref(), Some(".zip"));
        assert_eq!(upload_extension("pdf"), None);
    }
}
