//! Redirects for the routes chat.kbve.com used to serve itself.
//!
//! This service shipped an Astro site once -- a landing page, two MDX guides,
//! its own OAuth pages, and the chat room. The room now lives in
//! `@kbve/astro/components/chat` and is served from kbve.com/chat/, and every
//! auth page here was a duplicate of one kbve.com already had, so the site is
//! gone and what is left is an API. These routes exist so the old URLs still
//! land somewhere: bookmarks, links, and any OAuth callback still in flight.
//!
//! Only page routes are covered. `/ws`, `/webirc`, `/minechat`, `/gamechat`,
//! `/api/v1/*` and `/health` are this origin's real surface and are wired in
//! `transport::https` ahead of the fallback below.

use axum::{
    extract::{OriginalUri, Request},
    http::{header, StatusCode, Uri},
    response::{IntoResponse, Redirect},
    routing::get,
    Router,
};

/// Where the site went. Overridable so a preview environment can point at its
/// own deployment rather than production.
pub fn web_origin() -> String {
    std::env::var("WEB_ORIGIN")
        .ok()
        .map(|s| s.trim_end_matches('/').to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "https://kbve.com".to_string())
}

fn with_query(base: String, uri: &Uri) -> String {
    match uri.query() {
        Some(q) if !q.is_empty() => format!("{base}?{q}"),
        _ => base,
    }
}

/// The room's new home. Permanent (308, axum's method-preserving spelling of
/// it): this is not coming back, and a permanent redirect is the signal search
/// engines need to move the ranking to kbve.com/chat/.
async fn to_chat(OriginalUri(uri): OriginalUri) -> impl IntoResponse {
    Redirect::permanent(&with_query(format!("{}/chat/", web_origin()), &uri))
}

/// The old OAuth pages. 307, not 308: a permanent redirect here would be cached
/// by the browser forever, and an auth route is exactly the kind of thing worth
/// being able to repoint later. The query survives so a `?code=` is not
/// dropped, and the browser carries the fragment across on its own -- which is
/// what actually matters, since Supabase returns the token in one.
async fn to_auth(OriginalUri(uri): OriginalUri) -> impl IntoResponse {
    let rest = uri
        .path()
        .trim_start_matches("/auth")
        .trim_start_matches('/');
    let base = if rest.is_empty() {
        format!("{}/auth/", web_origin())
    } else {
        format!("{}/auth/{rest}", web_origin())
    };
    Redirect::temporary(&with_query(base, &uri)).into_response()
}

/// Anything else. A JSON body rather than the old 404.html: there is no site
/// here to render one, and every remaining caller is a program.
async fn not_found(req: Request) -> impl IntoResponse {
    (
        StatusCode::NOT_FOUND,
        [(header::CONTENT_TYPE, "application/json")],
        format!(
            r#"{{"error":"not_found","path":{:?},"hint":"chat.kbve.com serves the chat API; the site moved to {}/chat/"}}"#,
            req.uri().path(),
            web_origin()
        ),
    )
}

pub fn build_web_router() -> Router {
    Router::new()
        .route("/", get(to_chat))
        .route("/chat", get(to_chat))
        .route("/chat/", get(to_chat))
        .route("/auth", get(to_auth))
        .route("/auth/", get(to_auth))
        .route("/auth/{*rest}", get(to_auth))
        // The two MDX guides the site carried. Their content did not move, so
        // these go to the room rather than pretending a page exists.
        .route("/guides", get(to_chat))
        .route("/guides/{*rest}", get(to_chat))
        .fallback(not_found)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{body::Body, http::header::LOCATION};
    use serial_test::serial;
    use tower::ServiceExt;

    async fn get(uri: &str) -> axum::response::Response {
        build_web_router()
            .oneshot(Request::builder().uri(uri).body(Body::empty()).unwrap())
            .await
            .unwrap()
    }

    fn location(res: &axum::response::Response) -> &str {
        res.headers().get(LOCATION).unwrap().to_str().unwrap()
    }

    #[tokio::test]
    #[serial]
    async fn room_routes_redirect_permanently() {
        for uri in [
            "/",
            "/chat",
            "/chat/",
            "/guides",
            "/guides/getting-started/",
        ] {
            let res = get(uri).await;
            assert_eq!(res.status(), StatusCode::PERMANENT_REDIRECT, "{uri}");
            assert_eq!(location(&res), "https://kbve.com/chat/", "{uri}");
        }
    }

    #[tokio::test]
    #[serial]
    async fn the_query_survives_a_redirect() {
        let res = get("/chat?channel=%23general").await;
        assert_eq!(location(&res), "https://kbve.com/chat/?channel=%23general");
    }

    /// 307 rather than 301: a permanent redirect on an auth route is cached by
    /// the browser for good, and this target is worth being able to repoint.
    #[tokio::test]
    #[serial]
    async fn auth_routes_redirect_temporarily_and_keep_their_path() {
        for (uri, want) in [
            ("/auth", "https://kbve.com/auth/"),
            ("/auth/", "https://kbve.com/auth/"),
            ("/auth/logout", "https://kbve.com/auth/logout"),
            ("/auth/callback", "https://kbve.com/auth/callback"),
        ] {
            let res = get(uri).await;
            assert_eq!(res.status(), StatusCode::TEMPORARY_REDIRECT, "{uri}");
            assert_eq!(location(&res), want, "{uri}");
        }
    }

    /// An OAuth callback in flight when this shipped arrives with its code in
    /// the query. Dropping it would strand the sign-in.
    #[tokio::test]
    #[serial]
    async fn an_in_flight_callback_keeps_its_code() {
        let res = get("/auth/callback?code=abc123").await;
        assert_eq!(location(&res), "https://kbve.com/auth/callback?code=abc123");
    }

    #[tokio::test]
    async fn unknown_routes_are_json() {
        let res = get("/nope").await;
        assert_eq!(res.status(), StatusCode::NOT_FOUND);
        assert_eq!(
            res.headers().get(header::CONTENT_TYPE).unwrap(),
            "application/json"
        );
    }

    #[test]
    #[serial]
    fn web_origin_is_overridable_and_loses_its_trailing_slash() {
        unsafe { std::env::remove_var("WEB_ORIGIN") };
        assert_eq!(web_origin(), "https://kbve.com");

        unsafe { std::env::set_var("WEB_ORIGIN", "https://preview.kbve.com/") };
        assert_eq!(web_origin(), "https://preview.kbve.com");

        unsafe { std::env::set_var("WEB_ORIGIN", "") };
        assert_eq!(web_origin(), "https://kbve.com");

        unsafe { std::env::remove_var("WEB_ORIGIN") };
    }
}
