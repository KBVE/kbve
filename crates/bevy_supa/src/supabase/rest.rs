//! One PostgREST call over the session transport.
//!
//! `crate::SupaClient` already speaks PostgREST, but it is service-role
//! shaped: async, reqwest, a key rather than a session. A game holding a
//! player's session and no async runtime cannot reach it, and a browser build
//! cannot link it at all. This is the same request over `ehttp`, carrying the
//! session the way GoTrue calls in this module already do.
//!
//! RPC only. Table reads want the query builder, and a builder whose every
//! terminal is a callback is a different design than the one next door.

use crate::supabase::{SupabaseConfig, SupabaseError};
use ehttp::Request;

/// POST `/rest/v1/rpc/{function}`.
///
/// `schema` names a non-`public` schema, sent as `Content-Profile`: PostgREST
/// resolves the function in that schema only if it is exposed and the caller's
/// role holds `USAGE` on it, so a wrong name here is a 404 and never a wider
/// reach than the role already has.
pub fn rpc<F>(
    config: &SupabaseConfig,
    function: &str,
    schema: Option<&str>,
    body: &serde_json::Value,
    access_token: Option<&str>,
    callback: F,
) where
    F: FnOnce(Result<Vec<u8>, SupabaseError>) + Send + 'static,
{
    let body_bytes = match serde_json::to_vec(body) {
        Ok(bytes) => bytes,
        Err(error) => {
            callback(Err(SupabaseError::from(error)));
            return;
        }
    };

    let request = rpc_request(config, function, schema, body_bytes, access_token);
    ehttp::fetch(request, move |result| match result {
        Ok(response) if response.ok => callback(Ok(response.bytes)),
        Ok(response) => callback(Err(SupabaseError::HttpError {
            status: response.status,
            message: String::from_utf8_lossy(&response.bytes).to_string(),
        })),
        Err(error) => callback(Err(SupabaseError::NetworkError(error))),
    });
}

fn rpc_request(
    config: &SupabaseConfig,
    function: &str,
    schema: Option<&str>,
    body_bytes: Vec<u8>,
    access_token: Option<&str>,
) -> Request {
    let mut request = Request::post(config.rest_rpc_url(function), body_bytes);

    let auth_value;
    let mut headers = vec![
        ("Content-Type", "application/json"),
        ("apikey", config.anon_key.as_str()),
    ];
    if let Some(token) = access_token {
        auth_value = format!("Bearer {token}");
        headers.push(("Authorization", auth_value.as_str()));
    }
    if let Some(schema) = schema {
        headers.push(("Content-Profile", schema));
    }
    request.headers = ehttp::Headers::new(&headers);
    request
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_rpc_url_is_under_rest_v1() {
        let config = SupabaseConfig::new("https://supabase.example/", "anon");

        assert_eq!(
            config.rest_rpc_url("proxy_add_username"),
            "https://supabase.example/rest/v1/rpc/proxy_add_username"
        );
    }
    #[test]
    fn rpc_keeps_the_schema_and_session_out_of_the_url() {
        let config = SupabaseConfig::new("https://service.example/", "anonymous");
        let body = br#"{"score":42}"#.to_vec();
        let request = rpc_request(&config, "save", Some("game"), body.clone(), Some("fixture"));
        assert_eq!(request.method, "POST");
        assert_eq!(request.url, "https://service.example/rest/v1/rpc/save");
        assert_eq!(request.body, body);
        assert_eq!(
            request.headers.get("Content-Type"),
            Some("application/json")
        );
        assert_eq!(request.headers.get("apikey"), Some("anonymous"));
        assert_eq!(request.headers.get("Authorization"), Some("Bearer fixture"));
        assert_eq!(request.headers.get("Content-Profile"), Some("game"));
    }

    #[test]
    fn public_rpc_omits_optional_headers() {
        let config = SupabaseConfig::new("https://service.example", "anonymous");
        let request = rpc_request(&config, "list", None, vec![], None);
        assert_eq!(request.headers.get("apikey"), Some("anonymous"));
        assert_eq!(request.headers.get("Authorization"), None);
        assert_eq!(request.headers.get("Content-Profile"), None);
    }
}
