//! How an Edunex session is picked up after the Student signs in (`edunex/signin.ts`). Edunex's sign-in goes
//! sso-edunex.itb.ac.id → Microsoft → back to edunex.itb.ac.id, whose website then keeps `localStorage.auth`
//! = { accessToken, refreshToken, expirationDate, verified, accounts }. Only the access token is kept; the
//! refresh token is never used, so never stored.

use serde_json::Value;

pub const EDUNEX_SIGN_IN_URL: &str = "https://sso-edunex.itb.ac.id/";
pub const EDUNEX_SITE_HOST: &str = "edunex.itb.ac.id";

/// `/^[\w-]+\.[\w-]+\.[\w-]+$/`: a JWT's three parts.
fn is_jwt(token: &str) -> bool {
    let part = |p: &str| {
        !p.is_empty()
            && p.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    };
    let parts: Vec<&str> = token.split('.').collect();
    parts.len() == 3 && parts.iter().all(|p| part(p))
}

/// The access token from the website's saved `auth` value, or None while sign-in hasn't finished.
pub fn read_sign_in_token(raw: &Value) -> Option<String> {
    let parsed;
    let value = match raw {
        Value::String(text) => {
            parsed = serde_json::from_str::<Value>(text).ok()?;
            &parsed
        }
        other => other,
    };
    let token = value.as_object()?.get("accessToken")?.as_str()?;
    is_jwt(token).then(|| token.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const TOKEN: &str = "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiI5MDAwMDEifQ.c2lnbmF0dXJl";

    fn saved(token: Value) -> Value {
        json!({
            "accessToken": token,
            "refreshToken": "eyJhbGciOiJIUzI1NiJ9.eyJyZWZyZXNoIjp0cnVlfQ.c2lnbmF0dXJl",
            "expirationDate": "2027-09-06T10:00:00.000Z",
            "verified": true,
            "accounts": [{ "id": 900001, "username": "18223901", "level": "student" }],
        })
    }

    // test/engine/edunex-signin.test.ts
    #[test]
    fn takes_only_the_access_token() {
        assert_eq!(
            read_sign_in_token(&Value::from(saved(json!(TOKEN)).to_string())).as_deref(),
            Some(TOKEN)
        );
    }

    #[test]
    fn waits_while_sign_in_hasnt_finished() {
        assert_eq!(read_sign_in_token(&Value::Null), None);
        assert_eq!(read_sign_in_token(&json!("")), None);
        assert_eq!(read_sign_in_token(&json!("{")), None);
        assert_eq!(
            read_sign_in_token(&Value::from(saved(json!("")).to_string())),
            None
        );
    }

    #[test]
    fn ignores_anything_that_isnt_a_session_token() {
        assert_eq!(
            read_sign_in_token(&Value::from(saved(json!("not a token")).to_string())),
            None
        );
        assert_eq!(
            read_sign_in_token(&Value::from(saved(json!(12345)).to_string())),
            None
        );
        assert_eq!(
            read_sign_in_token(&Value::from(json!([TOKEN]).to_string())),
            None
        );
    }
}
