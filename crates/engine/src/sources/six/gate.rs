//! Wi-Fi that wants its own sign-in first (ITB's campus Wi-Fi, #381) answers for the sites the app reads with
//! something that sends the browser to that sign-in: a page that refreshes there, or a redirect. Nothing of
//! the site's came back: no connection yet, not the site changing or ending the session (#387). Ported from
//! `src/engine/http/network-sign-in.ts`, as much as SIX needs; the Edunex and ITB sources need the same, so
//! it could move to `http/` when they arrive.

use regex::Regex;
use std::sync::LazyLock;
use url::Url;

/// Microsoft's sign-in (Azure's older addresses too), where an ended session goes: never a network's own.
static MICROSOFT_SIGN_IN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(^|\.)(microsoftonline\.(com|us|cn)|microsoft\.com|live\.com|msauth\.net|msftauth\.net|windows\.net|b2clogin\.com|ciamlogin\.com)$").unwrap()
});
static META: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)<meta(?-u:\b)[^<>]*>").unwrap());
static HTTP_EQUIV: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?i)[\s"'/]http-equiv\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s"'>]+))"#).unwrap()
});
static CONTENT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?i)[\s"'/]content\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s"'>]+))"#).unwrap()
});
/// Where a refresh's `content` ("0; url=https://…") sends the browser.
static REFRESH_TO: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?i)^\s*[0-9.]*\s*[;,]?\s*(?:url\s*=\s*)?["']?([^"'\s]+)"#).unwrap()
});
static SCHEME: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^[a-z][a-z0-9+.\-]*://").unwrap());

fn attribute(tag: &str, pattern: &Regex) -> Option<String> {
    let found = pattern.captures(tag)?;
    Some(
        (1..=3)
            .find_map(|i| found.get(i))
            .map_or(String::new(), |m| m.as_str().to_string()),
    )
}

/// JavaScript's `URL.host`: the host, and its port when it isn't the scheme's own.
fn host_of(url: &Url) -> String {
    match (url.host_str(), url.port()) {
        (Some(host), Some(port)) => format!("{host}:{port}"),
        (Some(host), None) => host.to_string(),
        _ => String::new(),
    }
}

/// The site (its host) that `address`, read from `from`, leads to when that's off `from`'s own site and isn't
/// Microsoft's sign-in: a network's sign-in. With `naming`, only when the address also carries the page asked
/// for (the campus gate's "?destination_url=…"), so a site's own move elsewhere still reads as that site.
pub fn away_to(address: Option<&str>, from: &str, naming: bool) -> Option<String> {
    let address = address.filter(|a| !a.is_empty())?;
    let base = Url::parse(from).ok()?;
    let url = base.join(&address.replace("&amp;", "&")).ok()?;
    let host = url.host_str().unwrap_or("");
    if host.is_empty() || Some(host) == base.host_str() || MICROSOFT_SIGN_IN.is_match(host) {
        return None;
    }
    (!naming || carries(&url, &base)).then(|| host_of(&url))
}

/// Whether `address` carries the page `asked` back in one value of its query or fragment.
fn carries(address: &Url, asked: &Url) -> bool {
    let mut values: Vec<String> = address.query_pairs().map(|(_, v)| v.into_owned()).collect();
    if let Some(fragment) = address.fragment() {
        values
            .extend(url::form_urlencoded::parse(fragment.as_bytes()).map(|(_, v)| v.into_owned()));
    }
    let decoded: Vec<String> = values
        .iter()
        .filter_map(|value| decode_uri(value, false))
        .collect();
    values.extend(decoded);
    values.iter().any(|value| is_page(value, asked))
}

/// Whether `value` ("https://six.itb.ac.id/home?x=1", or without its scheme) is the page `asked`.
fn is_page(value: &str, asked: &Url) -> bool {
    let text = crate::html::js_trim(value);
    let full = if SCHEME.is_match(text) {
        text.to_string()
    } else {
        format!("https://{text}")
    };
    let Ok(url) = Url::parse(&full) else {
        return false;
    };
    let path = |u: &Url| decode_uri(u.path(), true).map(|p| p.trim_end_matches('/').to_string());
    url.host_str() == asked.host_str()
        && matches!((path(&url), path(asked)), (Some(a), Some(b)) if a == b)
}

/// `decodeURIComponent` (`keep_reserved` false) or `decodeURI` (true, which leaves `;/?:@&=+$,#` encoded);
/// None where JavaScript would throw.
fn decode_uri(text: &str, keep_reserved: bool) -> Option<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at] == b'%' {
            let hex = text.get(at + 1..at + 3)?;
            let byte = u8::from_str_radix(hex, 16).ok()?;
            if keep_reserved && b";/?:@&=+$,#".contains(&byte) {
                out.extend_from_slice(&bytes[at..at + 3]);
            } else {
                out.push(byte);
            }
            at += 3;
        } else {
            out.push(bytes[at]);
            at += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// The site a page asked for at `from` sends the browser off to with a `<meta http-equiv="refresh">`.
pub fn refreshes_away(html: &str, from: &str, naming: bool) -> Option<String> {
    for tag in META.find_iter(html) {
        let tag = tag.as_str();
        let refresh = attribute(tag, &HTTP_EQUIV)
            .is_some_and(|value| crate::html::js_trim(&value).to_lowercase() == "refresh");
        if !refresh {
            continue;
        }
        let content = attribute(tag, &CONTENT).unwrap_or_default();
        let to = REFRESH_TO
            .captures(&content)
            .and_then(|c| c.get(1))
            .map(|m| m.as_str().to_string());
        if let Some(gate) = away_to(to.as_deref(), from, naming) {
            return Some(gate);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    const ASKED: &str = "https://six.itb.ac.id/app/mahasiswa:1/statusmhs";

    #[test]
    fn a_gate_that_carries_the_page_asked_for_is_the_networks() {
        let gate = "https://login.itb.ac.id/?destination_url=https%3A%2F%2Fsix.itb.ac.id%2Fapp%2Fmahasiswa%3A1%2Fstatusmhs";
        assert_eq!(
            away_to(Some(gate), ASKED, true).as_deref(),
            Some("login.itb.ac.id")
        );
        // Another sign-in service with only its own callback is the site's doing.
        assert_eq!(
            away_to(
                Some("https://sso.example/?cb=https://six.itb.ac.id/home/callback"),
                ASKED,
                true
            ),
            None
        );
        assert_eq!(
            away_to(Some("https://login.microsoftonline.com/x"), ASKED, false),
            None
        );
        assert_eq!(away_to(Some("/login"), ASKED, false), None);
        assert_eq!(
            away_to(Some("https://gate.example:8443/x"), ASKED, false).as_deref(),
            Some("gate.example:8443")
        );
    }

    #[test]
    fn a_page_that_refreshes_to_a_gate_is_the_networks() {
        let page = r#"<html><head><meta http-equiv="refresh" content="0; url=https://wifi.example/login"></head></html>"#;
        assert_eq!(
            refreshes_away(page, ASKED, false).as_deref(),
            Some("wifi.example")
        );
        assert_eq!(refreshes_away(page, ASKED, true), None);
        let own = r#"<meta data-http-equiv="refresh" content="0; url=https://wifi.example/">"#;
        assert_eq!(refreshes_away(own, ASKED, false), None);
    }
}
