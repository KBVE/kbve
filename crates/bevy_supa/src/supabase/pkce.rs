//! Provider sign-in that returns a one-time code, spent only with a secret
//! this client kept (RFC 7636).

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use ehttp::Request;
use sha2::{Digest, Sha256};

use crate::supabase::{
    Session, SupabaseConfig, SupabaseError,
    auth::parse_auth_response,
    oauth::{authorize_url, urldecode},
};

/// A fresh secret; it must reach [`exchange_code`] and nobody else.
pub fn new_verifier() -> Result<String, SupabaseError> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes)
        .map_err(|e| SupabaseError::ClientError(format!("no random source: {e}")))?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

fn challenge(verifier: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(verifier))
}

/// The page to open. GoTrue wants the code spent within five minutes of this.
pub fn authorize_url_pkce(
    config: &SupabaseConfig,
    provider: &str,
    redirect_to: &str,
    verifier: &str,
) -> String {
    format!(
        "{}&code_challenge={}&code_challenge_method=s256",
        authorize_url(config, provider, redirect_to),
        challenge(verifier)
    )
}

/// The code in a callback address, or the provider's reason there is none.
pub fn callback_code(callback_url: &str) -> Result<String, SupabaseError> {
    let mut why = None;
    for part in callback_url.split(['?', '#']).skip(1) {
        for (key, value) in part.split('&').filter_map(|p| p.split_once('=')) {
            match key {
                "code" if !value.is_empty() => return Ok(urldecode(value)),
                "error_description" => why = Some(urldecode(value)),
                "error" => why = why.or_else(|| Some(urldecode(value))),
                _ => {}
            }
        }
    }
    Err(SupabaseError::AuthError(why.unwrap_or_else(|| {
        "the sign-in came back without a code".to_string()
    })))
}

pub fn exchange_code<F>(config: &SupabaseConfig, code: &str, verifier: &str, callback: F)
where
    F: FnOnce(Result<Session, SupabaseError>) + Send + 'static,
{
    let body = serde_json::json!({ "auth_code": code, "code_verifier": verifier });
    let mut request = Request::post(
        config.auth_url("token?grant_type=pkce"),
        body.to_string().into_bytes(),
    );
    request.headers = ehttp::Headers::new(&[
        ("Content-Type", "application/json"),
        ("apikey", &config.anon_key),
    ]);
    ehttp::fetch(request, move |result| {
        callback(
            result
                .map_err(SupabaseError::NetworkError)
                .and_then(parse_auth_response),
        );
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_challenge_is_the_one_in_the_rfc() {
        assert_eq!(
            challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
    }

    #[test]
    fn secrets_differ_and_stay_out_of_the_address() {
        let (a, b) = (new_verifier().unwrap(), new_verifier().unwrap());
        assert!(a != b && a.len() == 43, "{} long", a.len());
        let config = SupabaseConfig::new("https://s.example.com", "key");
        let url = authorize_url_pkce(&config, "github", "kbve://app/auth/callback", &a);
        assert!(url.contains("&code_challenge_method=s256") && !url.contains(&a));
    }

    #[test]
    fn a_callback_gives_its_code_or_its_reason() {
        let code = |url| callback_code(url).map_err(|e| e.to_string());
        assert_eq!(
            code("kbve://app/auth/callback?code=ab%2Dc"),
            Ok("ab-c".into())
        );
        assert_eq!(
            code(
                "kbve://app/cb?error=access_denied&error_description=You+said+no#error=access_denied"
            ),
            Err("auth error: You said no".into())
        );
        assert!(
            code("kbve://app/cb#access_token=x&refresh_token=y").is_err(),
            "no session by address"
        );
        assert!(code("kbve://app/cb").is_err());
    }
    #[test]
    fn callback_decodes_reserved_characters_only_after_splitting_fields() {
        let url = "game://callback?code=&state=ok#code=a%2Bb%26c%3Dd%23e&other=ignored";
        assert_eq!(callback_code(url).unwrap(), "a+b&c=d#e");
        assert!(callback_code("game://callback?code=#code=").is_err());
    }
}
