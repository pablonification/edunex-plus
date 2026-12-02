//! Links into the app: `edunex-plus://<route>/<key>?tab=<tab>`, as the OS hands them over (a notification, the
//! `.desktop` file's `%u`, macOS's open-URL event, a second launch's argument). Parsed into the window's routes
//! (`src/route.rs`, `src/core/route.ts`); anything else is ignored, never followed.

/// The URL scheme the packages register.
pub const SCHEME: &str = "edunex-plus";

/// The window's routes a link may open (`route::ROUTES`).
const ROUTES: [&str; 9] = [
    "home", "tasks", "task", "exam", "course", "schedule", "presence", "grades", "plan",
];

/// Where a link goes: the route, its key (a Task's id, a course's code), its tab.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link {
    pub route: String,
    pub key: String,
    pub tab: String,
}

fn decode(part: &str) -> Option<String> {
    let bytes = part.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'%' => {
                let hex = std::str::from_utf8(bytes.get(i + 1..i + 3)?).ok()?;
                out.push(u8::from_str_radix(hex, 16).ok()?);
                i += 3;
            }
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8(out).ok()
}

/// Only what a route's key or tab can be: letters, digits, `-`, `_`, `.`, and not too long.
fn plain(text: &str) -> bool {
    text.len() <= 64
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

/// The route a link names, or `None` for anything that isn't one of the app's own.
pub fn parse(url: &str) -> Option<Link> {
    let rest = url
        .strip_prefix(SCHEME)
        .and_then(|r| r.strip_prefix(':'))?
        .trim_start_matches('/');
    let (path, query) = rest.split_once('?').unwrap_or((rest, ""));
    let path = path.split('#').next().unwrap_or(path);
    let mut parts = path.split('/').filter(|p| !p.is_empty());
    let route = decode(parts.next().unwrap_or("home"))?.to_ascii_lowercase();
    if !ROUTES.contains(&route.as_str()) {
        return None;
    }
    let key = parts.next().map(decode).unwrap_or(Some(String::new()))?;
    let mut tab = String::new();
    for pair in query.split('#').next().unwrap_or("").split('&') {
        if let Some(("tab", value)) = pair.split_once('=') {
            tab = decode(value)?;
        }
    }
    (plain(&key) && plain(&tab) && parts.next().is_none()).then_some(Link { route, key, tab })
}

/// The link among a launch's arguments, if any.
pub fn from_args<I: IntoIterator<Item = String>>(args: I) -> Option<Link> {
    args.into_iter().find_map(|a| parse(&a))
}

/// A link to a route (for notifications and the tray).
pub fn link(route: &str, key: &str, tab: &str) -> String {
    let mut url = format!("{SCHEME}://{route}");
    if !key.is_empty() {
        url.push('/');
        url.push_str(key);
    }
    if !tab.is_empty() {
        url.push_str("?tab=");
        url.push_str(tab);
    }
    url
}
