//! How a SIX session is picked up after the Student signs in (`six/signin.ts`): SIX's "Login dengan ITB
//! Account" goes to Microsoft and back to SIX, which then keeps the session in its `khongguan` cookie (about
//! 30 days). The app keeps that cookie as a Cookie header, the way every SIX page is asked for.

use url::Url;

/// Where SIX's "Login dengan ITB Account" button leads: on to Microsoft.
pub const SIX_SIGN_IN_URL: &str = "https://six.itb.ac.id/login/MS365";
/// SIX's own sign-in page, with that button.
pub const SIX_LOGIN_PAGE: &str = "https://six.itb.ac.id/login";
pub const SIX_SESSION_COOKIE: &str = "khongguan";

/// Whether the sign-in window shows SIX itself again: not its sign-in, sign-out or public pages.
pub fn is_six_after_sign_in(url: &str) -> bool {
    let Ok(parsed) = Url::parse(url) else {
        return false;
    };
    let path = parsed.path().to_ascii_lowercase();
    let first = path.trim_start_matches('/').split('/').next().unwrap_or("");
    parsed.scheme() == "https"
        && parsed.host_str() == Some(super::client::SIX_HOST)
        && parsed.port().is_none()
        && !matches!(first, "login" | "logout" | "pub")
}

/// The session the engine keeps ("khongguan=…"), from SIX's cookies; None until SIX has set it.
pub fn read_six_session<'a>(
    cookies: impl IntoIterator<Item = (&'a str, &'a str)>,
) -> Option<String> {
    let value = cookies
        .into_iter()
        .find(|(name, _)| *name == SIX_SESSION_COOKIE)?
        .1;
    let fine = !value.is_empty()
        && value.chars().all(|c| {
            c.is_ascii_alphanumeric() || matches!(c, '_' | '%' | '+' | '/' | '=' | '.' | '-')
        });
    fine.then(|| format!("{SIX_SESSION_COOKIE}={value}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn six_itself_after_sign_in() {
        assert!(is_six_after_sign_in("https://six.itb.ac.id/home"));
        assert!(!is_six_after_sign_in("https://six.itb.ac.id/login/MS365"));
        assert!(!is_six_after_sign_in("https://six.itb.ac.id/pub/locale/id"));
        assert!(!is_six_after_sign_in("http://six.itb.ac.id/home"));
        assert!(is_six_after_sign_in("https://six.itb.ac.id/loginx"));
        assert_eq!(
            read_six_session([("x", "1"), ("khongguan", "ab%2B=")]).as_deref(),
            Some("khongguan=ab%2B=")
        );
        assert_eq!(read_six_session([("khongguan", "a b")]), None);
    }
}
