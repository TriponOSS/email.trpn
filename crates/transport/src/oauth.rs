//! OAuth2 for the providers that no longer accept passwords (Google, Microsoft 365).
//!
//! This is a public-client flow: authorization code with PKCE, a loopback redirect, and no
//! client secret. The application owns the browser step and the loopback listener; everything
//! that can be reasoned about without a network lives here.

use base64::Engine;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::MailError;

/// Endpoints and scope for one provider.
pub struct OAuthProvider {
    pub id: &'static str,
    pub auth_url: &'static str,
    pub token_url: &'static str,
    pub scope: &'static str,
}

pub const GOOGLE: OAuthProvider = OAuthProvider {
    id: "google",
    auth_url: "https://accounts.google.com/o/oauth2/v2/auth",
    token_url: "https://oauth2.googleapis.com/token",
    scope: "https://mail.google.com/ openid email",
};

pub const MICROSOFT: OAuthProvider = OAuthProvider {
    id: "microsoft",
    auth_url: "https://login.microsoftonline.com/common/oauth2/v2.0/authorize",
    token_url: "https://login.microsoftonline.com/common/oauth2/v2.0/token",
    scope: "offline_access openid email https://outlook.office.com/IMAP.AccessAsUser.All https://outlook.office.com/SMTP.Send",
};

pub fn provider(id: &str) -> Option<&'static OAuthProvider> {
    match id {
        "google" => Some(&GOOGLE),
        "microsoft" => Some(&MICROSOFT),
        _ => None,
    }
}

/// Refresh an access token this long before the provider says it expires.
pub const EXPIRY_SLACK: i64 = 90;

/// Tokens as they are kept in the OS keyring.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct OAuthTokens {
    pub access_token: String,
    pub refresh_token: Option<String>,
    /// Unix seconds when the access token stops working.
    pub expires_at: i64,
}

impl OAuthTokens {
    /// True when the token is close enough to expiry to refresh it first.
    pub fn needs_refresh(&self, now: i64) -> bool {
        self.access_token.is_empty() || self.expires_at <= now + EXPIRY_SLACK
    }
}

/// PKCE verifier and the S256 challenge derived from it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pkce {
    pub verifier: String,
    pub challenge: String,
}

impl Pkce {
    pub fn generate() -> Result<Self, MailError> {
        let verifier = base64_url(&random_bytes(32)?);
        Ok(Pkce {
            challenge: challenge_for(&verifier),
            verifier,
        })
    }
}

/// Value echoed back by the provider so a stray redirect cannot be mistaken for ours.
pub fn random_state() -> Result<String, MailError> {
    Ok(base64_url(&random_bytes(16)?))
}

fn random_bytes(count: usize) -> Result<Vec<u8>, MailError> {
    let mut bytes = vec![0u8; count];
    getrandom::getrandom(&mut bytes)
        .map_err(|error| MailError::Config(format!("no system randomness available: {error}")))?;
    Ok(bytes)
}

fn base64_url(bytes: &[u8]) -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
}

/// `BASE64URL(SHA256(verifier))`, per RFC 7636.
pub fn challenge_for(verifier: &str) -> String {
    base64_url(&Sha256::digest(verifier.as_bytes()))
}

/// Percent-encode one query value.
pub fn percent_encode(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*byte as char)
            }
            other => out.push_str(&format!("%{other:02X}")),
        }
    }
    out
}

/// Undo percent encoding, leaving malformed escapes alone.
pub fn percent_decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' && index + 2 < bytes.len() {
            let hex = std::str::from_utf8(&bytes[index + 1..index + 3]).unwrap_or("");
            if let Ok(byte) = u8::from_str_radix(hex, 16) {
                out.push(byte);
                index += 3;
                continue;
            }
        }
        if bytes[index] == b'+' {
            out.push(b' ');
        } else {
            out.push(bytes[index]);
        }
        index += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

/// The URL to open in the user's browser.
pub fn authorization_url(
    provider: &OAuthProvider,
    client_id: &str,
    redirect_uri: &str,
    state: &str,
    challenge: &str,
) -> String {
    let query = [
        ("client_id", client_id.to_string()),
        ("redirect_uri", redirect_uri.to_string()),
        ("response_type", "code".to_string()),
        ("scope", provider.scope.to_string()),
        ("state", state.to_string()),
        ("code_challenge", challenge.to_string()),
        ("code_challenge_method", "S256".to_string()),
        ("access_type", "offline".to_string()),
        ("prompt", "consent".to_string()),
    ]
    .iter()
    .map(|(key, value)| format!("{key}={}", percent_encode(value)))
    .collect::<Vec<_>>()
    .join("&");
    format!("{}?{query}", provider.auth_url)
}

/// What the loopback redirect carried back.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Redirect {
    pub code: Option<String>,
    pub state: Option<String>,
    pub error: Option<String>,
}

/// Read `code`, `state`, and `error` out of a redirect target (`/callback?code=…&state=…`).
pub fn parse_redirect(target: &str) -> Redirect {
    let query = match target.split_once('?') {
        Some((_, query)) => query,
        None => target.trim_start_matches('/'),
    };
    let mut redirect = Redirect::default();
    for pair in query.split('&') {
        let Some((key, value)) = pair.split_once('=') else {
            continue;
        };
        let value = percent_decode(value);
        if value.is_empty() {
            continue;
        }
        match key {
            "code" => redirect.code = Some(value),
            "state" => redirect.state = Some(value),
            "error" => redirect.error = Some(value),
            "error_description" => match redirect.error.take() {
                Some(error) => redirect.error = Some(format!("{error}: {value}")),
                None => redirect.error = Some(value),
            },
            _ => {}
        }
    }
    redirect
}

#[derive(Debug, Deserialize)]
struct TokenResponse {
    #[serde(default)]
    access_token: String,
    #[serde(default)]
    refresh_token: Option<String>,
    #[serde(default)]
    expires_in: Option<i64>,
    #[serde(default)]
    error: Option<String>,
    #[serde(default)]
    error_description: Option<String>,
}

fn request_tokens(
    provider: &OAuthProvider,
    form: &[(&str, String)],
) -> Result<OAuthTokens, MailError> {
    let body = form
        .iter()
        .map(|(key, value)| format!("{key}={}", percent_encode(value)))
        .collect::<Vec<_>>()
        .join("&");
    let response = ureq::post(provider.token_url)
        .set("Content-Type", "application/x-www-form-urlencoded")
        .set("Accept", "application/json")
        .set("User-Agent", "trpn.mail")
        .send_string(&body);
    let text = match response {
        Ok(response) => response
            .into_string()
            .map_err(|error| MailError::Config(format!("token response: {error}")))?,
        Err(ureq::Error::Status(_, response)) => {
            response.into_string().unwrap_or_else(|_| String::new())
        }
        Err(error) => {
            return Err(MailError::Config(format!(
                "the provider could not be reached: {error}"
            )))
        }
    };
    let parsed: TokenResponse = serde_json::from_str(&text).map_err(|_| {
        MailError::Config(format!(
            "unexpected token response from the provider: {text}"
        ))
    })?;
    if let Some(error) = parsed.error {
        let detail = parsed.error_description.unwrap_or_default();
        return Err(MailError::Config(
            format!("{error} {detail}").trim().to_string(),
        ));
    }
    if parsed.access_token.is_empty() {
        return Err(MailError::Config(
            "the provider returned no access token".to_string(),
        ));
    }
    Ok(OAuthTokens {
        access_token: parsed.access_token,
        refresh_token: parsed.refresh_token,
        expires_at: crate::now_ts() + parsed.expires_in.unwrap_or(3_600).max(60),
    })
}

/// Exchange the authorization code from the redirect for tokens.
pub fn exchange_code(
    provider: &OAuthProvider,
    client_id: &str,
    code: &str,
    verifier: &str,
    redirect_uri: &str,
) -> Result<OAuthTokens, MailError> {
    request_tokens(
        provider,
        &[
            ("client_id", client_id.to_string()),
            ("code", code.to_string()),
            ("code_verifier", verifier.to_string()),
            ("grant_type", "authorization_code".to_string()),
            ("redirect_uri", redirect_uri.to_string()),
        ],
    )
}

/// Trade a refresh token for a fresh access token, keeping the refresh token when the provider
/// does not rotate it.
pub fn refresh(
    provider: &OAuthProvider,
    client_id: &str,
    refresh_token: &str,
) -> Result<OAuthTokens, MailError> {
    let mut tokens = request_tokens(
        provider,
        &[
            ("client_id", client_id.to_string()),
            ("refresh_token", refresh_token.to_string()),
            ("grant_type", "refresh_token".to_string()),
            ("scope", provider.scope.to_string()),
        ],
    )?;
    if tokens.refresh_token.is_none() {
        tokens.refresh_token = Some(refresh_token.to_string());
    }
    Ok(tokens)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pkce_matches_the_rfc_vector() {
        // RFC 7636 appendix B.
        let verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
        assert_eq!(
            challenge_for(verifier),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
    }

    #[test]
    fn generated_pkce_uses_url_safe_base64() {
        let pkce = Pkce::generate().expect("pkce");
        assert!(pkce.verifier.len() >= 43);
        assert!(!pkce.verifier.contains('+') && !pkce.verifier.contains('/'));
        assert_eq!(challenge_for(&pkce.verifier), pkce.challenge);
        let state = random_state().expect("state");
        assert_ne!(state, random_state().expect("state"));
    }

    #[test]
    fn authorization_url_carries_every_required_parameter() {
        let url = authorization_url(
            &GOOGLE,
            "client-id.apps.googleusercontent.com",
            "http://127.0.0.1:49152/",
            "state-value",
            "challenge-value",
        );
        assert!(url.starts_with(GOOGLE.auth_url));
        assert!(url.contains("client_id=client-id.apps.googleusercontent.com"));
        assert!(url.contains("redirect_uri=http%3A%2F%2F127.0.0.1%3A49152%2F"));
        assert!(url.contains("code_challenge=challenge-value"));
        assert!(url.contains("code_challenge_method=S256"));
        assert!(url.contains("response_type=code"));
        assert!(url.contains("access_type=offline"));
        assert!(!url.contains(' '));
        assert!(provider("microsoft").is_some());
        assert!(provider("unknown").is_none());
    }

    #[test]
    fn redirects_are_parsed_and_decoded() {
        let redirect = parse_redirect("/callback?code=4/0AeanS0b&state=abc123");
        assert_eq!(redirect.code.as_deref(), Some("4/0AeanS0b"));
        assert_eq!(redirect.state.as_deref(), Some("abc123"));
        assert!(redirect.error.is_none());

        let refusal = parse_redirect(
            "/callback?error=access_denied&error_description=User%20denied%20access",
        );
        assert_eq!(
            refusal.error.as_deref(),
            Some("access_denied: User denied access")
        );
        assert!(refusal.code.is_none());

        assert_eq!(
            parse_redirect("code=plain&state=s").code.as_deref(),
            Some("plain")
        );
        assert_eq!(parse_redirect("").code, None);
    }

    #[test]
    fn percent_encoding_round_trips() {
        let raw = "https://outlook.office.com/IMAP.AccessAsUser.All a+b@c/";
        let encoded = percent_encode(raw);
        assert!(!encoded.contains(' '));
        assert!(!encoded.contains('+'));
        assert_eq!(percent_decode(&encoded), raw);
        // A truncated escape is left as written rather than mangled.
        assert_eq!(percent_decode("100%"), "100%");
    }

    #[test]
    fn tokens_report_when_they_need_refreshing() {
        let tokens = OAuthTokens {
            access_token: "token".to_string(),
            refresh_token: Some("refresh".to_string()),
            expires_at: 1_000_000,
        };
        assert!(!tokens.needs_refresh(1_000_000 - EXPIRY_SLACK - 1));
        assert!(tokens.needs_refresh(1_000_000 - EXPIRY_SLACK));
        assert!(tokens.needs_refresh(2_000_000));
        let empty = OAuthTokens {
            access_token: String::new(),
            refresh_token: None,
            expires_at: 9_000_000,
        };
        assert!(empty.needs_refresh(0));
    }
}
