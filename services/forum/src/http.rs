use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use axum::{
    Json, Router,
    extract::{OriginalUri, Path, Query, State},
    http::{HeaderMap, HeaderName, HeaderValue, StatusCode, header},
    response::{IntoResponse, Redirect, Response},
    routing::{get, patch, post, put},
};
use serde_json::json;
use tower_http::set_header::SetResponseHeaderLayer;

use crate::api::{Authors, feed_thread, thread_detail};
use crate::auth::{extract_request_token, require_service_role};
use crate::compose::{self, NewThread, SpaceRef};
use crate::error_page::site_error_page;
use crate::forum::{
    FeedPage, FeedQuery, ForumService, LookupError, SpaceRow, TagRow, is_uuid, looks_like_thread_id,
};
use crate::limits::Write;
use crate::page::{
    FEED_PAGE_SIZE, META_DESCRIPTION_CHARS, build_comments_html, build_feed_items_html,
    build_listed_in_html, build_recent_html, build_tag_cards_html, build_tag_chips_html,
    forum_render_ctx, forum_thread_ctx, humanize_opt, humanize_ts, newer_replies_html,
    normalize_sort, pagination_html, plain_excerpt, recent_spaces, resolve_username, sort_label,
    thread_path,
};
use crate::state::AppState;
use crate::templates::{
    ForumComposeTemplate, ForumFeedTemplate, ForumSpaceNotFoundTemplate, ForumTagsIndexTemplate,
    ForumThreadTemplate, TemplateResponse,
};
use crate::visibility::{feed_row_is_listable, is_feed_cursor, refusal_reason};
use jedi::key_auth;
use kbve_proto::kbve::forum::v1 as wire;

type AppStateRef = Arc<AppState>;

const PERMANENT_REDIRECTS: &[(&str, &str)] = &[
    ("/forum", "/forum/"),
    ("/forum/compose/", "/forum/compose"),
    ("/forum/tags/", "/forum/tags"),
    ("/forum/c/", "/forum/"),
    ("/api/v1/forum/tags/", "/api/v1/forum/tags"),
    ("/api/v1/forum/spaces/", "/api/v1/forum/spaces"),
];

pub fn router(state: AppStateRef) -> Router {
    let max_inflight = std::thread::available_parallelism().map_or(1, |n| n.get()) * 1024;

    let middleware = tower::ServiceBuilder::new()
        .layer(
            tower_http::trace::TraceLayer::new_for_http().make_span_with(
                tower_http::trace::DefaultMakeSpan::new().level(tracing::Level::INFO),
            ),
        )
        .layer(tower_http::cors::CorsLayer::permissive())
        .layer(SetResponseHeaderLayer::overriding(
            header::X_CONTENT_TYPE_OPTIONS,
            HeaderValue::from_static("nosniff"),
        ))
        .layer(SetResponseHeaderLayer::overriding(
            header::X_FRAME_OPTIONS,
            HeaderValue::from_static("DENY"),
        ))
        .layer(SetResponseHeaderLayer::overriding(
            HeaderName::from_static("referrer-policy"),
            HeaderValue::from_static("strict-origin-when-cross-origin"),
        ))
        .layer(axum::error_handling::HandleErrorLayer::new(
            |err: tower::BoxError| async move {
                if err.is::<tower::timeout::error::Elapsed>() {
                    (StatusCode::REQUEST_TIMEOUT, "request timed out")
                } else if err.is::<tower::load_shed::error::Overloaded>() {
                    (StatusCode::SERVICE_UNAVAILABLE, "service overloaded")
                } else {
                    tracing::warn!(error = %err, "middleware error");
                    (StatusCode::INTERNAL_SERVER_ERROR, "internal server error")
                }
            },
        ))
        // Shed at the shared limit; the timeout counts only admitted work.
        .load_shed()
        .layer(tower::limit::GlobalConcurrencyLimitLayer::new(max_inflight))
        .timeout(Duration::from_secs(10))
        .layer(tower_http::limit::RequestBodyLimitLayer::new(1024 * 1024));

    let router = Router::new()
        .route("/health", get(health))
        .route("/forum/", get(forum_feed))
        .route("/forum/compose", get(forum_compose))
        .route("/forum/s/{slug}", get(forum_space))
        .route("/forum/s/{slug}/", get(trailing_slash))
        .route("/forum/tag/{slug}", get(forum_tag))
        .route("/forum/tag/{slug}/", get(trailing_slash))
        .route("/forum/tags", get(forum_tags_index))
        .route("/forum/t/{slug_or_id}", get(forum_thread))
        .route("/forum/t/{slug_or_id}/", get(trailing_slash))
        .route("/forum/t/{id}/{slug}", get(forum_thread_at_path))
        .route("/forum/t/{id}/{slug}/", get(trailing_slash))
        .route("/forum/c/{slug}", get(forum_c_redirect))
        .route("/forum/c/{slug}/", get(forum_c_redirect))
        .route("/api/v1/forum/threads", post(api_create_thread))
        .route("/api/v1/forum/preview", post(api_preview))
        .route(
            "/api/v1/forum/t/{thread_id}/listings",
            put(api_set_thread_listings),
        )
        .route(
            "/api/v1/forum/t/{thread_id}/listings/{space}/unlist",
            post(api_unlist_thread),
        )
        .route(
            "/api/v1/forum/t/{thread_id}/listings/{space}/relist",
            post(api_relist_thread),
        )
        .route(
            "/api/v1/forum/t/{slug_or_id}/comments",
            post(api_create_comment),
        )
        .route(
            "/api/v1/forum/c/{comment_id}",
            patch(api_edit_comment).delete(api_remove_comment),
        )
        .route(
            "/api/v1/forum/c/{comment_id}/moderate",
            patch(api_staff_edit_comment),
        )
        .route("/api/v1/forum/spaces", get(api_list_spaces))
        .route("/api/v1/forum/tags", get(api_list_tags))
        .route("/api/v1/forum/feed", get(api_feed))
        .route(
            "/api/v1/forum/t/{slug_or_id}",
            get(api_thread).head(api_thread_exists),
        )
        .route(
            "/api/v1/forum/service/threads",
            post(api_service_create_thread),
        )
        .route(
            "/api/v1/forum/service/t/{slug_or_id}/comments",
            post(api_service_create_comment),
        )
        // In-cluster only: the gateway forwards /forum and /api/v1/forum.
        .route("/internal/articles/sync", post(articles_sync));

    PERMANENT_REDIRECTS
        .iter()
        .fold(router, |router, &(source, target)| {
            router.route(
                source,
                get(move || async move { Redirect::permanent(target) }),
            )
        })
        .layer(axum::middleware::from_fn_with_state(
            state.clone(),
            purge_after_writes,
        ))
        .with_state(state)
        .layer(middleware)
}

async fn health(State(state): State<AppStateRef>) -> Json<serde_json::Value> {
    Json(json!({
        "status": "ok",
        "kv_l2": jedi::state::kv::health_detail(state.kv.as_deref()),
    }))
}

/// Redirects to the path as the client sent it, still percent-encoded, so a
/// slug holding anything cannot make an invalid `Location`. The query is
/// dropped, as axum-kbve dropped it.
async fn trailing_slash(OriginalUri(uri): OriginalUri) -> Redirect {
    Redirect::permanent(uri.path().trim_end_matches('/'))
}

/// `/forum/c/{slug}` was the space URL before spaces moved under `/forum/s/`.
async fn forum_c_redirect(OriginalUri(uri): OriginalUri) -> Redirect {
    let slug = uri
        .path()
        .trim_start_matches("/forum/c/")
        .trim_end_matches('/');
    Redirect::permanent(&format!("/forum/s/{slug}"))
}

fn reply(status: StatusCode, body: serde_json::Value) -> Response {
    (status, Json(body)).into_response()
}

fn page_unavailable() -> Response {
    (StatusCode::SERVICE_UNAVAILABLE, "forum service unavailable").into_response()
}

fn page_upstream_error() -> Response {
    (StatusCode::BAD_GATEWAY, "forum upstream error").into_response()
}

fn api_unavailable() -> Response {
    reply(
        StatusCode::SERVICE_UNAVAILABLE,
        json!({"error": "Forum service unavailable"}),
    )
}

fn api_upstream_error() -> Response {
    reply(StatusCode::BAD_GATEWAY, json!({"error": "upstream error"}))
}

#[derive(serde::Deserialize, Default)]
struct FeedSortQuery {
    sort: Option<String>,
    cursor: Option<String>,
}

/// Looks for article threads to make. Takes no body and no key; see `publish`.
async fn articles_sync(State(state): State<AppStateRef>) -> Response {
    let (Some(forum), Some(members), Some(feeds)) = (&state.forum, &state.members, &state.feeds)
    else {
        return api_unavailable();
    };
    let sites: serde_json::Map<_, _> = feeds
        .sync(forum, members)
        .await
        .into_iter()
        .map(|(name, answer)| {
            let answer = match answer {
                Ok(report) => {
                    let mut report = json!(report);
                    report["state"] = json!("ok");
                    report
                }
                Err(crate::publish::SyncError::Busy) => json!({"state": "busy"}),
                Err(crate::publish::SyncError::Failed) => json!({"state": "failed"}),
            };
            (name.to_string(), answer)
        })
        .collect();
    reply(StatusCode::OK, json!({"sites": sites}))
}

async fn forum_feed(
    State(state): State<AppStateRef>,
    headers: HeaderMap,
    Query(q): Query<FeedSortQuery>,
) -> Response {
    render_feed_page(&state, &headers, None, None, &q).await
}

async fn forum_space(
    State(state): State<AppStateRef>,
    headers: HeaderMap,
    Path(slug): Path<String>,
    Query(q): Query<FeedSortQuery>,
) -> Response {
    render_feed_page(&state, &headers, Some(slug), None, &q).await
}

async fn forum_tag(
    State(state): State<AppStateRef>,
    headers: HeaderMap,
    Path(slug): Path<String>,
    Query(q): Query<FeedSortQuery>,
) -> Response {
    render_feed_page(&state, &headers, None, Some(slug), &q).await
}

/// The spaces a feed page's rows sit in, and whether that answer is
/// complete: when it is, a row whose space is missing is in a closed one.
async fn feed_spaces(
    svc: &ForumService,
    space: Option<SpaceRow>,
    rows: &[crate::forum::FeedRow],
    what: &str,
) -> (HashMap<String, SpaceRow>, bool) {
    // A space's feed also holds threads listed into it, whose home is elsewhere.
    let ids: Vec<String> = rows.iter().map(|r| r.space_id.clone()).collect();
    let (mut spaces, known) = match svc.get_spaces_by_ids(&ids).await {
        Ok(map) => (map, true),
        Err(e) => {
            tracing::warn!("forum {}: spaces lookup failed: {}", what, e);
            (HashMap::new(), false)
        }
    };
    if let Some(s) = space {
        spaces.insert(s.id.clone(), s);
    }
    (spaces, known)
}

fn listable(row: &crate::forum::FeedRow, spaces: &HashMap<String, SpaceRow>, known: bool) -> bool {
    match spaces.get(&row.space_id) {
        Some(space) => feed_row_is_listable(row, Some(space), false),
        None => !known && feed_row_is_listable(row, None, false),
    }
}

/// Held by who is on the page, the whole of a feed page being one lookup.
async fn cached_usernames(
    state: &AppState,
    svc: &crate::members::MemberService,
    ids: &[String],
) -> Result<HashMap<String, String>, String> {
    let mut who: Vec<&str> = ids.iter().map(String::as_str).collect();
    who.sort_unstable();
    who.dedup();
    if who.is_empty() || who.len() > USERNAMES_CACHED {
        return svc.get_usernames_by_ids(ids).await;
    }
    let key = format!("forum:usernames:{}", who.join(","));
    cached(state, &key, LIST_TTL, None, || {
        svc.get_usernames_by_ids(ids)
    })
    .await
}

/// Longer pages are threads few read twice, and their key would be kilobytes.
const USERNAMES_CACHED: usize = 25;

async fn usernames(state: &AppState, ids: &[String], what: &str) -> HashMap<String, String> {
    match &state.members {
        Some(svc) => cached_usernames(state, svc, ids).await.unwrap_or_else(|e| {
            tracing::warn!("forum {}: username batch failed: {}", what, e);
            HashMap::new()
        }),
        None => HashMap::new(),
    }
}

async fn render_feed_page(
    state: &AppState,
    headers: &HeaderMap,
    space_slug: Option<String>,
    tag_slug: Option<String>,
    q: &FeedSortQuery,
) -> Response {
    let Some(svc) = &state.forum else {
        return page_unavailable();
    };

    let space = match space_slug.as_deref() {
        Some(slug) => match svc.get_space_by_slug(slug).await {
            Ok(Some(space)) => Some(space),
            Ok(None) => {
                return (
                    StatusCode::NOT_FOUND,
                    [(header::CACHE_CONTROL, "public, max-age=60")],
                    TemplateResponse(ForumSpaceNotFoundTemplate {
                        space_slug: slug.to_string(),
                    }),
                )
                    .into_response();
            }
            Err(e) => {
                tracing::error!("forum: get_space_by_slug({}) failed: {}", slug, e);
                return page_upstream_error();
            }
        },
        None => None,
    };

    let tag = match tag_slug.as_deref() {
        Some(slug) => match svc.get_tag_by_slug(slug).await {
            Ok(Some(t)) => Some(t),
            Ok(None) => {
                return (StatusCode::NOT_FOUND, format!("tag '{}' not found", slug))
                    .into_response();
            }
            Err(e) => {
                tracing::error!("forum: get_tag_by_slug({}) failed: {}", slug, e);
                return page_upstream_error();
            }
        },
        None => None,
    };

    let sort = normalize_sort(q.sort.as_deref());
    let query = FeedQuery {
        space_id: space.as_ref().map(|s| s.id.as_str()),
        tag_id: tag.as_ref().map(|t| t.id),
        sort,
        cursor: q.cursor.as_deref(),
        limit: FEED_PAGE_SIZE,
        ..FeedQuery::default()
    };

    let (page, live_spaces, recent) = tokio::join!(
        feed_page(state, svc, &query),
        svc.list_spaces(),
        recent_threads(state, svc),
    );
    let FeedPage {
        mut rows,
        cursor,
        full,
    } = match page {
        Ok(page) => page,
        Err(e) => {
            tracing::error!("forum: fetch_feed failed: {}", e);
            return page_upstream_error();
        }
    };

    let (spaces_by_id, spaces_known) = feed_spaces(svc, space.clone(), &rows, "feed").await;

    let feed_base_path = match (&space, &tag) {
        (Some(s), _) => format!("/forum/s/{}", s.slug),
        (_, Some(t)) => format!("/forum/tag/{}", t.slug),
        _ => "/forum/".to_string(),
    };
    let pagination_html =
        pagination_html(cursor.as_deref().filter(|_| full), sort, &feed_base_path);
    rows.retain(|r| listable(r, &spaces_by_id, spaces_known));

    let author_ids: Vec<String> = rows.iter().map(|r| r.author_id.clone()).collect();
    let (usernames_by_id, avatars_by_id) = tokio::join!(
        usernames(state, &author_ids, "feed"),
        avatars(state, &author_ids),
    );
    let live_spaces = live_spaces
        .inspect_err(|e| tracing::warn!("forum: list_spaces failed: {}", e))
        .unwrap_or_default();
    let recent = recent
        .inspect_err(|e| tracing::warn!("forum: recent threads failed: {}", e))
        .unwrap_or_default();
    let recent_html = build_recent_html(&recent_spaces(&recent, &live_spaces));
    let feed_items_html =
        build_feed_items_html(&rows, &spaces_by_id, &usernames_by_id, &avatars_by_id);

    let (heading, og_title, canonical_suffix) = match (&space, &tag) {
        (Some(s), _) => (
            s.name.clone(),
            format!("{} — KBVE Forum", s.name),
            format!("s/{}", s.slug),
        ),
        (_, Some(t)) => (
            format!("#{}", t.slug),
            format!("#{} — KBVE Forum", t.slug),
            format!("tag/{}", t.slug),
        ),
        _ => (
            "KBVE Forum".to_string(),
            "KBVE Forum — Hot threads".to_string(),
            String::new(),
        ),
    };

    let meta_description = match (&space, &tag) {
        (Some(s), _) => s
            .description
            .clone()
            .unwrap_or_else(|| format!("{} discussions on KBVE.", s.name)),
        (_, Some(t)) => t
            .description
            .clone()
            .unwrap_or_else(|| format!("Threads tagged #{} on KBVE.", t.slug)),
        _ => "Discuss, trade, and play across KBVE communities.".to_string(),
    };

    page_cached(
        headers,
        Some(FEED_CACHE_CONTROL),
        &ForumFeedTemplate {
            feed_heading: heading,
            feed_og_title: og_title,
            feed_meta_description: meta_description,
            feed_canonical_suffix: canonical_suffix,
            compose_href: match &space {
                Some(s) => format!("/forum/compose?space={}", s.slug),
                None => "/forum/compose".to_string(),
            },
            active_sort_label: sort_label(sort).to_string(),
            feed_items_html,
            recent_html,
            pagination_html,
        },
    )
}

async fn forum_tags_index(State(state): State<AppStateRef>) -> Response {
    let Some(svc) = &state.forum else {
        return page_unavailable();
    };

    let rows = match svc.list_tags(200).await {
        Ok(rows) => rows,
        Err(e) => {
            tracing::error!("forum: list_tags failed: {}", e);
            return page_upstream_error();
        }
    };

    TemplateResponse(ForumTagsIndexTemplate {
        tags_html: build_tag_cards_html(&rows),
        tag_count: rows.len(),
    })
    .into_response()
}

/// An old `/forum/t/{slug}` link, or a bare id: both answer with a redirect
/// to the thread's path, except a slugless thread, whose path is its id.
#[derive(serde::Deserialize, Default)]
struct CommentsQuery {
    after: Option<String>,
}

async fn forum_thread(
    State(state): State<AppStateRef>,
    headers: HeaderMap,
    Path(slug_or_id): Path<String>,
    Query(q): Query<CommentsQuery>,
) -> Response {
    thread_page(
        state,
        &headers,
        &slug_or_id,
        &slug_or_id,
        q.after.as_deref(),
    )
    .await
}

/// Found by the id alone, so a renamed or mistyped slug still lands, then
/// redirects to the slug the thread has now.
async fn forum_thread_at_path(
    State(state): State<AppStateRef>,
    headers: HeaderMap,
    Path((id, slug)): Path<(String, String)>,
    Query(q): Query<CommentsQuery>,
) -> Response {
    if !looks_like_thread_id(&id) {
        return site_error_page(StatusCode::NOT_FOUND).await;
    }
    thread_page(
        state,
        &headers,
        &id,
        &format!("{id}/{slug}"),
        q.after.as_deref(),
    )
    .await
}

async fn thread_page(
    state: AppStateRef,
    headers: &HeaderMap,
    slug_or_id: &str,
    requested: &str,
    after: Option<&str>,
) -> Response {
    let Some(svc) = &state.forum else {
        return page_unavailable();
    };

    let (thread, space) = match svc.get_thread_by_slug_or_id(None, slug_or_id).await {
        Ok(Some(pair)) => pair,
        Ok(None) | Err(LookupError::Ambiguous) => {
            return site_error_page(StatusCode::NOT_FOUND).await;
        }
        Err(e) => {
            tracing::error!(
                "forum: get_thread_by_slug_or_id({}) failed: {}",
                slug_or_id,
                e
            );
            return site_error_page(StatusCode::BAD_GATEWAY).await;
        }
    };

    let path = thread_path(&thread.id, thread.slug.as_deref());
    if path != requested {
        let query = after
            .filter(|c| crate::forum::comment_cursor(c).is_some())
            .map(|c| format!("?after={}", crate::page::url_encode_component(c)))
            .unwrap_or_default();
        return Redirect::permanent(&format!("/forum/t/{path}{query}")).into_response();
    }

    let (comments, tag_rows, listed, known_tags) = tokio::join!(
        async {
            svc.get_comments_for_thread(&thread.id, after)
                .await
                .unwrap_or_else(|e| {
                    tracing::warn!(
                        "forum: get_comments_for_thread({}) failed: {}",
                        thread.id,
                        e
                    );
                    crate::forum::CommentPage {
                        rows: Vec::new(),
                        next: None,
                    }
                })
        },
        async {
            svc.get_thread_tags(&thread.id).await.unwrap_or_else(|e| {
                tracing::warn!("forum: get_thread_tags({}) failed: {}", thread.id, e);
                Vec::new()
            })
        },
        listed_in(svc, &thread.id),
        tag_list(&state, svc),
    );
    let known_tags: HashSet<String> = known_tags
        .unwrap_or_else(|e| {
            tracing::warn!("forum: tag list for links failed: {}", e);
            Vec::new()
        })
        .iter()
        .chain(&tag_rows)
        .map(|t| t.slug.clone())
        .collect();

    let crate::forum::CommentPage {
        rows: comments,
        next: newer,
    } = comments;
    let author_ids: Vec<String> = std::iter::once(thread.author_id.clone())
        .chain(comments.iter().map(|c| c.author_id.clone()))
        .collect();
    let (usernames_by_id, avatars_by_id) = tokio::join!(
        usernames(&state, &author_ids, "thread"),
        avatars(&state, &author_ids),
    );

    let body_rendered = kbve::markdown::render(&thread.body, &forum_thread_ctx(Some(&known_tags)));

    page_cached(
        headers,
        None,
        &ForumThreadTemplate {
            thread_slug_or_id: thread.id.clone(),
            thread_path: path.clone(),
            thread_meta_description: plain_excerpt(&body_rendered.html, META_DESCRIPTION_CHARS),
            space_slug: space.slug,
            space_name: space.name,
            author_username: resolve_username(&usernames_by_id, &thread.author_id),
            author_avatar_url: avatars_by_id
                .get(&thread.author_id)
                .cloned()
                .unwrap_or_default(),
            created_at_human: humanize_ts(&thread.created_at),
            last_activity_human: humanize_opt(thread.last_activity_at.as_deref()),
            last_activity_iso: thread.last_activity_at.clone().unwrap_or_default(),
            created_at_iso: thread.created_at,
            comment_count: thread.comment_count,
            thread_body_html: body_rendered.html,
            tags_html: build_tag_chips_html(&tag_rows),
            listed_in_html: build_listed_in_html(&listed),
            comments_html: build_comments_html(
                &comments,
                &usernames_by_id,
                &avatars_by_id,
                &known_tags,
            ) + &newer_replies_html(&path, newer.as_deref()),
            thread_title: thread.title,
        },
    )
}

#[derive(serde::Deserialize, Default)]
struct ComposeQuery {
    space: Option<String>,
}

/// The form posts to `/api/v1/forum/threads` with the reader's token, so the
/// page itself needs neither the service nor a session.
async fn forum_compose(Query(q): Query<ComposeQuery>) -> Response {
    TemplateResponse(ForumComposeTemplate {
        compose_title: "New thread".to_string(),
        compose_meta_description: "Start a new thread on the KBVE Forum. Markdown supported."
            .to_string(),
        default_space_slug: q.space.unwrap_or_default(),
    })
    .into_response()
}

/// Serves the list through the KV read-through when there is one, tagged so a
/// write can purge it.
const LIST_TTL: Duration = Duration::from_secs(300);

async fn cached_list<T, F, Fut>(
    state: &AppState,
    key: &str,
    tag: &str,
    fetch: F,
) -> Result<T, String>
where
    T: serde::Serialize + serde::de::DeserializeOwned + Send,
    F: FnOnce() -> Fut + Send,
    Fut: std::future::Future<Output = Result<T, String>> + Send,
{
    // As long as the response tells clients to keep it: a shorter server
    // TTL only sent more misses to PostgREST for a list nobody would see.
    cached(state, key, LIST_TTL, Some(tag), fetch).await
}

async fn cached<T, F, Fut>(
    state: &AppState,
    key: &str,
    ttl: Duration,
    tag: Option<&str>,
    fetch: F,
) -> Result<T, String>
where
    T: serde::Serialize + serde::de::DeserializeOwned + Send,
    F: FnOnce() -> Fut + Send,
    Fut: std::future::Future<Output = Result<T, String>> + Send,
{
    let Some(kv) = &state.kv else {
        return fetch().await;
    };
    let tags: Vec<String> = tag.map(str::to_string).into_iter().collect();
    kv.get_or_fetch_json_tagged(
        key,
        Some(ttl),
        || async {
            fetch()
                .await
                .map_err(|e| jedi::entity::error::JediError::Database(e.into()))
        },
        move |_: &T| tags,
    )
    .await
    .map_err(|e| e.to_string())
}

/// What a write to the forum can change on a feed.
const TAG_FEED: &str = "forum:feed";
const TAG_TAGS: &str = "forum:tags";
/// A backstop for what is written past this service.
const FEED_TTL: Duration = Duration::from_secs(30);
const RECENT_TTL: Duration = Duration::from_secs(60);
/// Read back this far for the spaces to name, newest first.
const RECENT_THREADS: usize = 100;
/// Long enough for a link's hover to have fetched the page it opens.
const FEED_CACHE_CONTROL: &str = "public, max-age=15";

async fn recent_threads(
    state: &AppState,
    svc: &ForumService,
) -> Result<Vec<crate::forum::RecentThread>, String> {
    cached(state, "forum:recent", RECENT_TTL, Some(TAG_FEED), || {
        svc.recent_threads(RECENT_THREADS)
    })
    .await
}

/// A feed's first page, which is nearly all that is read, is held; a row's
/// body only as far as its excerpt reads it.
async fn feed_page(
    state: &AppState,
    svc: &ForumService,
    q: &FeedQuery<'_>,
) -> Result<FeedPage, String> {
    if q.cursor.is_some() {
        return svc.fetch_feed(q).await;
    }
    let key = format!(
        "forum:feed:{}:{}:{}",
        q.space_id.unwrap_or("-"),
        q.tag_id.map_or_else(|| "-".to_string(), |t| t.to_string()),
        q.sort,
    );
    cached(state, &key, FEED_TTL, Some(TAG_FEED), || async {
        let mut page = svc.fetch_feed(q).await?;
        for row in &mut page.rows {
            let keep = crate::page::excerpt_source(&row.body).len();
            row.body.truncate(keep);
        }
        Ok(page)
    })
    .await
}

/// Any write that took drops what the feeds were holding, so its author sees
/// it on the next page. Here rather than in each handler, so a new one cannot
/// forget.
async fn purge_after_writes(
    State(state): State<AppStateRef>,
    request: axum::extract::Request,
    next: axum::middleware::Next,
) -> Response {
    let reads = request.method().is_safe() || request.uri().path() == "/api/v1/forum/preview";
    let response = next.run(request).await;
    if !reads
        && response.status().is_success()
        && let Some(kv) = &state.kv
    {
        for tag in [TAG_FEED, TAG_TAGS] {
            if let Err(e) = kv.invalidate_tag(tag).await {
                tracing::warn!("forum: purge of {} failed: {}", tag, e);
            }
        }
    }
    response
}

fn tag_summary(t: TagRow) -> wire::ForumTagSummary {
    wire::ForumTagSummary {
        id: t.id,
        slug: t.slug,
        name: t.name,
        description: t.description,
        thread_count: t.thread_count,
    }
}

fn space_summary(s: SpaceRow) -> wire::ForumSpaceSummary {
    wire::ForumSpaceSummary {
        id: s.id,
        slug: s.slug,
        name: s.name,
        description: s.description,
        status: s.status,
        allowed_types: s.allowed_types,
        post_policy: s.post_policy,
        thread_count: s.thread_count,
    }
}

async fn tag_list(state: &AppState, svc: &ForumService) -> Result<Vec<TagRow>, String> {
    cached_list(state, "forum:tags:limit=200", TAG_TAGS, || {
        svc.list_tags(200)
    })
    .await
}

/// Feeds the site's build-time top-tags fetch.
async fn api_list_tags(State(state): State<AppStateRef>) -> Response {
    let Some(svc) = &state.forum else {
        return reply(
            StatusCode::SERVICE_UNAVAILABLE,
            json!({"error": "forum service unavailable"}),
        );
    };

    match tag_list(&state, svc).await {
        Ok(rows) => (
            StatusCode::OK,
            [(header::CACHE_CONTROL, "public, max-age=300")],
            Json(wire::ForumTags {
                tags: rows.into_iter().map(tag_summary).collect(),
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::warn!("forum.list_tags api failed: {}", e);
            api_upstream_error()
        }
    }
}

/// Feeds the site's build-time spaces.json.
async fn api_list_spaces(State(state): State<AppStateRef>) -> Response {
    let Some(svc) = &state.forum else {
        return reply(
            StatusCode::SERVICE_UNAVAILABLE,
            json!({"error": "forum service unavailable"}),
        );
    };

    let (result, settings) = tokio::join!(
        cached_list(&state, "forum:spaces", "forum:spaces", || svc.list_spaces()),
        svc.settings(),
    );
    let result: Result<Vec<SpaceRow>, String> = result;
    // Null rather than a guess, so a composer offers no listings it cannot
    // vouch for.
    let max_thread_listings = settings
        .map_err(|e| tracing::warn!("forum.settings read failed: {}", e))
        .ok()
        .map(|s| s.max_thread_listings);
    match result {
        Ok(rows) => (
            StatusCode::OK,
            [(header::CACHE_CONTROL, "public, max-age=300")],
            Json(wire::ForumSpaces {
                spaces: rows.into_iter().map(space_summary).collect(),
                max_thread_listings,
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::warn!("forum.list_spaces api failed: {}", e);
            api_upstream_error()
        }
    }
}

/// A session, or a KBVE API key with `forum:write` when `keys` allows one. A
/// key is checked against the database on every write, since the forum
/// writes with the service role.
// The error is the early-return response itself, built at most once a request.
#[allow(clippy::result_large_err)]
async fn auth_user_id(
    state: &AppState,
    headers: &HeaderMap,
    keys: bool,
) -> Result<(String, bool), Response> {
    let token = extract_request_token(headers).ok_or_else(|| {
        reply(
            StatusCode::UNAUTHORIZED,
            json!({"error": "Missing authentication"}),
        )
    })?;

    if jedi::api_key::is_api_key(&token) {
        if !keys {
            return Err(reply(
                StatusCode::FORBIDDEN,
                json!({"error": "an api key cannot moderate"}),
            ));
        }
        return key_auth::authenticate_key(headers, &token, "forum:write", key_auth::Check::Fresh)
            .await
            .map(|info| (info.user_id.clone(), true))
            .map_err(key_refused);
    }

    let jwt = state.jwt.as_ref().ok_or_else(|| {
        reply(
            StatusCode::SERVICE_UNAVAILABLE,
            json!({"error": "Auth service unavailable"}),
        )
    })?;

    jwt.verify_and_cache(&token)
        .await
        .map(|info| (info.user_id.clone(), false))
        .map_err(|e| {
            tracing::warn!(error = %e, "JWT verify failed in forum write");
            reply(
                StatusCode::UNAUTHORIZED,
                json!({"error": "Invalid or expired token"}),
            )
        })
}

fn key_refused(r: key_auth::KeyRefusal) -> Response {
    let status = StatusCode::from_u16(r.status).unwrap_or(StatusCode::UNAUTHORIZED);
    let mut res = reply(status, json!({"error": r.reason}));
    if let Some(wait) = r.retry_after {
        res.headers_mut().insert(
            axum::http::header::RETRY_AFTER,
            wait.as_secs().max(1).into(),
        );
    }
    res
}

/// The verified caller and the forum, in the order axum-kbve checked them. A
/// session is counted against `write`; a key was counted when it was checked.
#[allow(clippy::result_large_err)]
async fn writer<'a>(
    state: &'a AppState,
    headers: &HeaderMap,
    write: Option<Write>,
) -> Result<(String, &'a ForumService, bool), Response> {
    let (user_id, by_key) = auth_user_id(state, headers, true).await?;
    let svc = state.forum.as_ref().ok_or_else(api_unavailable)?;
    if let Some(write) = write.filter(|_| !by_key) {
        admit(state, write, &user_id).await?;
    }
    Ok((user_id, svc, by_key))
}

#[allow(clippy::result_large_err)]
async fn admit(state: &AppState, write: Write, user_id: &str) -> Result<(), Response> {
    state.limits.admit(write, user_id).await.map_err(|wait| {
        let mut res = reply(
            StatusCode::TOO_MANY_REQUESTS,
            json!({"error": "too many posts, try again shortly"}),
        );
        res.headers_mut()
            .insert(header::RETRY_AFTER, wait.as_secs().max(1).into());
        res
    })
}

/// The forum's RPCs grant staff by the caller's id, and a key's id is its
/// owner's. So a key is kept out of every space that is not open to all
/// members, whoever owns it.
#[allow(clippy::result_large_err)]
async fn key_may_use(svc: &ForumService, spaces: &[SpaceRef]) -> Result<(), Response> {
    let mut ids = Vec::with_capacity(spaces.len());
    for space in spaces {
        ids.push(space_id_of(svc, space).await?);
    }
    let rows = svc.get_spaces_by_ids(&ids).await.map_err(|e| {
        tracing::error!("forum: key space check failed: {}", e);
        api_upstream_error()
    })?;
    if !open_to_keys(&ids, &rows) {
        return Err(reply(
            StatusCode::FORBIDDEN,
            json!({"error": "an api key can only post in open spaces"}),
        ));
    }
    Ok(())
}

fn open_to_keys(ids: &[String], spaces: &HashMap<String, crate::forum::SpaceRow>) -> bool {
    ids.iter()
        .all(|id| spaces.get(id).is_some_and(|s| s.post_policy == "open"))
}

/// Whether a key's owner may change `author`'s listings: only their own.
fn key_may_list(by_key: bool, author: &str, caller: &str) -> bool {
    !by_key || author == caller
}

/// As [`writer`], for staff and moderator routes: a key never moderates, whoever owns it.
#[allow(clippy::result_large_err)]
async fn moderator<'a>(
    state: &'a AppState,
    headers: &HeaderMap,
    write: Option<Write>,
) -> Result<(String, &'a ForumService), Response> {
    let (user_id, _) = auth_user_id(state, headers, false).await?;
    let svc = state.forum.as_ref().ok_or_else(api_unavailable)?;
    if let Some(write) = write {
        admit(state, write, &user_id).await?;
    }
    Ok((user_id, svc))
}

/// Answered here as well as in the RPC, so a non-staff caller is refused
/// without a write being attempted.
#[allow(clippy::result_large_err)]
async fn require_staff(svc: &ForumService, user_id: &str) -> Result<(), Response> {
    match svc.is_staff(user_id).await {
        Ok(true) => Ok(()),
        Ok(false) => Err(reply(
            StatusCode::FORBIDDEN,
            json!({"error": "staff permissions required"}),
        )),
        Err(e) => {
            tracing::error!("forum.is_staff lookup failed: {}", e);
            Err(reply(
                StatusCode::BAD_GATEWAY,
                json!({"error": "staff check upstream error"}),
            ))
        }
    }
}

fn invalid_payload(errors: Vec<holy::FieldError>) -> Response {
    reply(
        StatusCode::BAD_REQUEST,
        json!({
            "error": "invalid payload",
            "fields": errors.iter().map(|e| e.to_string()).collect::<Vec<_>>(),
        }),
    )
}

#[derive(holy::Sanitize)]
struct CreateThreadBody {
    #[holy(sanitize = "trim, lowercase, slug, truncate(50)")]
    space_slug: String,
    // Not escaped here: askama escapes on render, and doing both would show
    // `&amp;` to readers.
    #[holy(sanitize = "trim, control_strip, truncate(180)")]
    title: String,
    #[holy(sanitize = "nul_strip, truncate(50000)")]
    body: String,
    #[holy(sanitize = "trim, lowercase, truncate(32)")]
    thread_type: String,
    tags: Vec<String>,
    also_in: Vec<String>,
}

impl From<wire::CreateThreadRequest> for CreateThreadBody {
    fn from(r: wire::CreateThreadRequest) -> Self {
        Self {
            space_slug: r.space_slug,
            title: r.title,
            body: r.body,
            thread_type: thread_type_or_default(r.thread_type),
            tags: r.tags,
            also_in: r.also_in,
        }
    }
}

fn thread_type_or_default(t: String) -> String {
    if t.trim().is_empty() {
        "discussion".to_string()
    } else {
        t
    }
}

async fn api_create_thread(
    State(state): State<AppStateRef>,
    headers: HeaderMap,
    Json(request): Json<wire::CreateThreadRequest>,
) -> Response {
    let mut payload = CreateThreadBody::from(request);
    if let Err(errors) = payload.sanitize() {
        return invalid_payload(errors);
    }
    let thread = NewThread {
        space: SpaceRef::Slug(payload.space_slug),
        title: payload.title,
        body: payload.body,
        thread_type: payload.thread_type,
        type_data: json!({}),
        tags: payload.tags,
        slug: None,
        locale: None,
        nsfw: false,
        also_in: payload
            .also_in
            .iter()
            .map(|s| SpaceRef::Slug(s.trim().to_ascii_lowercase()))
            .collect(),
    };
    let (user_id, svc, by_key) = match writer(&state, &headers, Some(Write::Thread)).await {
        Ok(w) => w,
        Err(resp) => return resp,
    };
    if let Err(errors) = thread.validate() {
        return compose_invalid(errors);
    }
    if by_key {
        let spaces: Vec<SpaceRef> = std::iter::once(thread.space.clone())
            .chain(thread.also_in.iter().cloned())
            .collect();
        if let Err(resp) = key_may_use(svc, &spaces).await {
            return resp;
        }
    }
    create_thread_as(svc, &user_id, &thread).await
}

#[derive(serde::Deserialize, holy::Sanitize)]
struct PreviewBody {
    #[holy(sanitize = "nul_strip, truncate(50000)")]
    body: String,
    #[serde(default)]
    #[holy(sanitize = "trim, lowercase, slug, truncate(50)")]
    space_slug: String,
}

/// The compose page's preview, rendered by the thread page's own renderer so
/// what the author sees is what gets posted. Signed-in only: it is a write's
/// rehearsal, not a free markdown service.
async fn api_preview(
    State(state): State<AppStateRef>,
    headers: HeaderMap,
    Json(mut payload): Json<PreviewBody>,
) -> Response {
    if let Err(errors) = payload.sanitize() {
        return invalid_payload(errors);
    }
    if let Err(resp) = writer(&state, &headers, None).await {
        return resp;
    }
    let rendered = kbve::markdown::render(&payload.body, &forum_thread_ctx(None));
    let space = Some(payload.space_slug.as_str()).filter(|s| !s.is_empty());
    reply(
        StatusCode::OK,
        json!({
            "html": rendered.html,
            "tags": compose::tag_slugs(space, &[], &rendered.hashtags),
        }),
    )
}

/// A write the RPC refused. `refused` tells a client, such as the BBS, that
/// `error` is a rule to show the author rather than a fault.
fn refused(e: &str) -> Response {
    reply(
        StatusCode::BAD_REQUEST,
        json!({"error": refusal_reason(e), "refused": true}),
    )
}

fn ambiguous_slug(slug: &str) -> Response {
    reply(
        StatusCode::CONFLICT,
        json!({"error": format!("more than one thread is called '{slug}'; use its id")}),
    )
}

fn compose_invalid(errors: Vec<compose::FieldError>) -> Response {
    reply(
        StatusCode::BAD_REQUEST,
        json!({
            "error": "invalid payload",
            "fields": errors.iter().map(|e| e.to_string()).collect::<Vec<_>>(),
        }),
    )
}

/// The one way a thread is made, from the compose page, the BBS or a game,
/// so every author's hashtags and tags are resolved alike. The RPC's error
/// goes back verbatim: callers show it to the author.
async fn create_thread_as(svc: &ForumService, user_id: &str, thread: &NewThread) -> Response {
    match create_thread_id(svc, user_id, thread).await {
        Ok(thread_id) => created(StatusCode::CREATED, &thread_id),
        Err(resp) => resp,
    }
}

fn created(status: StatusCode, thread_id: &str) -> Response {
    let body = wire::ThreadCreated {
        thread_id: thread_id.to_owned(),
        url: format!("/forum/t/{thread_id}"),
    };
    (status, Json(body)).into_response()
}

#[allow(clippy::result_large_err)]
async fn create_thread_id(
    svc: &ForumService,
    user_id: &str,
    thread: &NewThread,
) -> Result<String, Response> {
    let space_id = space_id_of(svc, &thread.space).await?;
    let mut also_ids = Vec::with_capacity(thread.also_in.len());
    for space in &thread.also_in {
        also_ids.push(space_id_of(svc, space).await?);
    }
    let space_slug = match &thread.space {
        SpaceRef::Slug(slug) => Some(slug.clone()),
        SpaceRef::Id(id) => svc
            .get_spaces_by_ids(std::slice::from_ref(id))
            .await
            .unwrap_or_else(|e| {
                tracing::warn!("forum: space slug lookup failed, not tagged: {}", e);
                Default::default()
            })
            .remove(id)
            .map(|s| s.slug),
    };

    let body_render = kbve::markdown::render(&thread.body, &forum_render_ctx());
    let slugs = thread.tag_slugs(space_slug.as_deref(), &body_render.hashtags);

    svc.create_thread(user_id, &space_id, thread, &slugs, &also_ids)
        .await
        .map_err(|e| {
            tracing::warn!("forum.service_create_thread error: {}", e);
            refused(&e)
        })
}

#[allow(clippy::result_large_err)]
async fn space_id_of(svc: &ForumService, space: &SpaceRef) -> Result<String, Response> {
    match space {
        SpaceRef::Id(id) => Ok(id.clone()),
        SpaceRef::Slug(slug) => match svc.get_space_by_slug(slug).await {
            Ok(Some(s)) => Ok(s.id),
            Ok(None) => Err(reply(
                StatusCode::NOT_FOUND,
                json!({"error": format!("space '{slug}' not found or inactive")}),
            )),
            Err(e) => {
                tracing::error!("forum: space lookup failed: {}", e);
                Err(api_upstream_error())
            }
        },
    }
}

/// A service caller names a space by id or by slug, and an id is the one
/// that parses as one.
fn space_ref(s: &str) -> SpaceRef {
    let s = s.trim();
    if crate::forum::is_uuid(s) {
        SpaceRef::Id(s.to_string())
    } else {
        SpaceRef::Slug(s.to_ascii_lowercase())
    }
}

#[derive(serde::Deserialize)]
struct ListingsBody {
    /// Every space it should be listed in beyond its home; any left out are
    /// taken back.
    spaces: Vec<String>,
}

async fn api_set_thread_listings(
    State(state): State<AppStateRef>,
    headers: HeaderMap,
    Path(thread_id): Path<String>,
    Json(payload): Json<ListingsBody>,
) -> Response {
    let wanted: Vec<SpaceRef> = payload.spaces.iter().map(|s| space_ref(s)).collect();
    let (user_id, svc, by_key) = match writer(&state, &headers, Some(Write::Edit)).await {
        Ok(w) => w,
        Err(resp) => return resp,
    };
    if !looks_like_thread_id(&thread_id) {
        return reply(StatusCode::NOT_FOUND, json!({"error": "thread not found"}));
    }
    let home = match svc.get_thread_by_slug_or_id(None, &thread_id).await {
        // Staff may relist anyone's thread; a key never acts as staff.
        Ok(Some((thread, _))) if !key_may_list(by_key, &thread.author_id, &user_id) => {
            return reply(
                StatusCode::FORBIDDEN,
                json!({"error": "an api key can only list its owner's threads"}),
            );
        }
        Ok(Some((_, space))) => SpaceRef::Id(space.id),
        Ok(None) => return reply(StatusCode::NOT_FOUND, json!({"error": "thread not found"})),
        Err(e) => {
            tracing::error!("forum: listings thread lookup failed: {}", e);
            return api_upstream_error();
        }
    };
    let mut ids = Vec::with_capacity(wanted.len());
    for space in &wanted {
        match space_id_of(svc, space).await {
            Ok(id) => ids.push(SpaceRef::Id(id)),
            Err(resp) => return resp,
        }
    }
    if by_key && let Err(resp) = key_may_use(svc, &ids).await {
        return resp;
    }
    if let Some(message) = compose::listing_problem(&home, &ids) {
        return compose_invalid(vec![compose::FieldError {
            field: "spaces",
            message,
        }]);
    }
    let ids: Vec<String> = ids
        .into_iter()
        .filter_map(|s| match s {
            SpaceRef::Id(id) => Some(id),
            SpaceRef::Slug(_) => None,
        })
        .collect();
    if let Err(e) = svc.set_thread_listings(&user_id, &thread_id, &ids).await {
        tracing::warn!("forum.service_set_thread_listings error: {}", e);
        return refused(&e);
    }
    let listed = listed_in(svc, &thread_id).await;
    reply(
        StatusCode::OK,
        json!({"listed_in": listed
            .iter()
            .map(|s| json!({"id": s.id, "slug": s.slug, "name": s.name}))
            .collect::<Vec<_>>()}),
    )
}

#[derive(serde::Deserialize, Default)]
struct ListingModerationBody {
    #[serde(default)]
    reason: Option<String>,
}

async fn api_unlist_thread(
    state: State<AppStateRef>,
    headers: HeaderMap,
    path: Path<(String, String)>,
    body: Option<Json<ListingModerationBody>>,
) -> Response {
    moderate_listing(false, state, headers, path, body).await
}

async fn api_relist_thread(
    state: State<AppStateRef>,
    headers: HeaderMap,
    path: Path<(String, String)>,
    body: Option<Json<ListingModerationBody>>,
) -> Response {
    moderate_listing(true, state, headers, path, body).await
}

/// Staff or the space's own moderators; the RPC decides which, since only it
/// reads `moderator_ids`.
async fn moderate_listing(
    relist: bool,
    State(state): State<AppStateRef>,
    headers: HeaderMap,
    Path((thread_id, space)): Path<(String, String)>,
    body: Option<Json<ListingModerationBody>>,
) -> Response {
    let reason = body
        .and_then(|Json(b)| b.reason)
        .map(|r| r.trim().chars().take(2000).collect::<String>())
        .filter(|r| !r.is_empty());
    let (user_id, svc) = match moderator(&state, &headers, Some(Write::Moderation)).await {
        Ok(w) => w,
        Err(resp) => return resp,
    };
    if !looks_like_thread_id(&thread_id) {
        return reply(StatusCode::NOT_FOUND, json!({"error": "thread not found"}));
    }
    let space_id = match space_id_of(svc, &space_ref(&space)).await {
        Ok(id) => id,
        Err(resp) => return resp,
    };
    match svc
        .moderate_listing(relist, &user_id, &thread_id, &space_id, reason.as_deref())
        .await
    {
        Ok(()) => reply(StatusCode::OK, json!({"ok": true})),
        Err(e) => {
            tracing::warn!("forum listing moderation error: {}", e);
            refused(&e)
        }
    }
}

#[derive(holy::Sanitize)]
struct CreateCommentBody {
    #[holy(sanitize = "nul_strip, truncate(50000)")]
    body: String,
    parent_comment_id: Option<String>,
}

async fn api_create_comment(
    State(state): State<AppStateRef>,
    Path(slug_or_id): Path<String>,
    headers: HeaderMap,
    Json(request): Json<wire::CreateCommentRequest>,
) -> Response {
    let mut payload = CreateCommentBody {
        body: request.body,
        parent_comment_id: request.parent_comment_id,
    };
    if let Err(errors) = payload.sanitize() {
        return invalid_payload(errors);
    }
    let (user_id, svc, _) = match writer(&state, &headers, Some(Write::Comment)).await {
        Ok(w) => w,
        Err(resp) => return resp,
    };
    create_comment_as(
        svc,
        &user_id,
        &slug_or_id,
        &payload.body,
        payload.parent_comment_id.as_deref(),
    )
    .await
}

async fn create_comment_as(
    svc: &ForumService,
    user_id: &str,
    slug_or_id: &str,
    body: &str,
    parent_comment_id: Option<&str>,
) -> Response {
    let thread = match svc.get_thread_by_slug_or_id(None, slug_or_id).await {
        Ok(Some((t, _))) => t,
        Ok(None) => {
            return reply(
                StatusCode::NOT_FOUND,
                json!({"error": format!("thread '{}' not found", slug_or_id)}),
            );
        }
        Err(LookupError::Ambiguous) => return ambiguous_slug(slug_or_id),
        Err(e) => {
            tracing::error!("forum: thread lookup failed: {}", e);
            return api_upstream_error();
        }
    };

    match svc
        .create_comment(user_id, &thread.id, body, parent_comment_id)
        .await
    {
        Ok(comment_id) => (
            StatusCode::CREATED,
            Json(wire::CommentCreated {
                comment_id,
                thread_id: thread.id,
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::warn!("forum.service_create_comment error: {}", e);
            refused(&e)
        }
    }
}

#[derive(serde::Deserialize, holy::Sanitize)]
struct EditCommentBody {
    #[holy(sanitize = "nul_strip, truncate(50000)")]
    body: String,
    /// Read only on the staff paths.
    #[serde(default)]
    #[holy(sanitize = "trim, control_strip, truncate(500)")]
    reason: Option<String>,
}

/// The RPC re-checks that the caller wrote the comment.
async fn api_edit_comment(
    State(state): State<AppStateRef>,
    Path(comment_id): Path<String>,
    headers: HeaderMap,
    Json(mut payload): Json<EditCommentBody>,
) -> Response {
    if let Err(errors) = payload.sanitize() {
        return invalid_payload(errors);
    }
    let (user_id, svc, _) = match writer(&state, &headers, Some(Write::Edit)).await {
        Ok(w) => w,
        Err(resp) => return resp,
    };

    match svc
        .edit_comment_as_author(&user_id, &comment_id, &payload.body)
        .await
    {
        Ok(()) => reply(StatusCode::OK, json!({"comment_id": comment_id})),
        Err(e) => {
            tracing::warn!("forum edit_comment_as_author error: {}", e);
            refused(&e)
        }
    }
}

async fn api_remove_comment(
    State(state): State<AppStateRef>,
    Path(comment_id): Path<String>,
    headers: HeaderMap,
    Json(mut payload): Json<EditCommentBody>,
) -> Response {
    if let Err(errors) = payload.sanitize() {
        return invalid_payload(errors);
    }
    let (user_id, svc) = match moderator(&state, &headers, None).await {
        Ok(w) => w,
        Err(resp) => return resp,
    };
    if let Err(resp) = require_staff(svc, &user_id).await {
        return resp;
    }

    match svc
        .staff_remove_comment(&user_id, &comment_id, payload.reason.as_deref())
        .await
    {
        Ok(action_id) => reply(
            StatusCode::OK,
            json!({"action_id": action_id, "comment_id": comment_id}),
        ),
        Err(e) => {
            tracing::warn!("forum staff_remove_comment error: {}", e);
            refused(&e)
        }
    }
}

async fn api_staff_edit_comment(
    State(state): State<AppStateRef>,
    Path(comment_id): Path<String>,
    headers: HeaderMap,
    Json(mut payload): Json<EditCommentBody>,
) -> Response {
    if let Err(errors) = payload.sanitize() {
        return invalid_payload(errors);
    }
    let (user_id, svc) = match moderator(&state, &headers, None).await {
        Ok(w) => w,
        Err(resp) => return resp,
    };
    if let Err(resp) = require_staff(svc, &user_id).await {
        return resp;
    }

    match svc
        .staff_edit_comment(
            &user_id,
            &comment_id,
            &payload.body,
            payload.reason.as_deref(),
        )
        .await
    {
        Ok(()) => reply(StatusCode::OK, json!({"comment_id": comment_id})),
        Err(e) => {
            tracing::warn!("forum staff_edit_comment error: {}", e);
            refused(&e)
        }
    }
}

fn list_unavailable() -> Response {
    reply(
        StatusCode::SERVICE_UNAVAILABLE,
        json!({"error": "forum service unavailable"}),
    )
}

fn json_cached(headers: &HeaderMap, body: serde_json::Value) -> Response {
    with_etag(
        headers,
        Some("public, max-age=30"),
        "application/json",
        body.to_string(),
    )
}

/// A page the reader's open copy can ask after, as the JSON reads are.
fn page_cached<T: askama::Template>(
    headers: &HeaderMap,
    cache_control: Option<&'static str>,
    page: &T,
) -> Response {
    match page.render() {
        Ok(html) => with_etag(headers, cache_control, "text/html; charset=utf-8", html),
        Err(err) => {
            tracing::error!("Template rendering error: {}", err);
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                "Template rendering error",
            )
                .into_response()
        }
    }
}

/// 304 when `If-None-Match` names the body's ETag.
fn with_etag(
    headers: &HeaderMap,
    cache_control: Option<&'static str>,
    content_type: &'static str,
    body: String,
) -> Response {
    use sha2::{Digest, Sha256};
    let etag = format!(
        "\"{}\"",
        hex::encode(&Sha256::digest(body.as_bytes())[..16])
    );
    let mut res = if etag_matches(headers, &etag) {
        StatusCode::NOT_MODIFIED.into_response()
    } else {
        ([(header::CONTENT_TYPE, content_type)], body).into_response()
    };
    let out = res.headers_mut();
    if let Some(cache) = cache_control {
        out.insert(header::CACHE_CONTROL, HeaderValue::from_static(cache));
    }
    if let Ok(etag) = HeaderValue::from_str(&etag) {
        out.insert(header::ETAG, etag);
    }
    res
}

/// Weak comparison, as RFC 9110 has for `If-None-Match`: a compressing proxy
/// may hand the client back `W/"..."`.
fn etag_matches(headers: &HeaderMap, etag: &str) -> bool {
    headers
        .get_all(header::IF_NONE_MATCH)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(','))
        .map(str::trim)
        .any(|tag| tag == "*" || tag.trim_start_matches("W/") == etag)
}

async fn avatars(state: &AppState, ids: &[String]) -> HashMap<String, String> {
    match &state.members {
        Some(svc) => svc.get_avatars_by_ids(ids, state.kv.as_deref()).await,
        None => HashMap::new(),
    }
}

/// In sequence, as the avatars are, to keep the PostgREST pool calm. A thread
/// whose lookup failed shows no tags, as on its page.
/// Concurrently, a few at a time: one at a time, a full page waited on every
/// round trip in turn; all at once, it would open a page's worth of
/// connections to PostgREST per request.
async fn tags_by_thread(svc: &ForumService, ids: &[String]) -> HashMap<String, Vec<TagRow>> {
    use futures_util::stream::{self, StreamExt};
    stream::iter(ids.iter().cloned())
        .map(|id| async move {
            let result = svc.get_thread_tags(&id).await;
            (id, result)
        })
        .buffer_unordered(TAG_FETCH_CONCURRENCY)
        .filter_map(|(id, result)| async move {
            match result {
                Ok(rows) => Some((id, rows)),
                Err(e) => {
                    tracing::warn!("forum: get_thread_tags({}) failed: {}", id, e);
                    None
                }
            }
        })
        .collect()
        .await
}

const TAG_FETCH_CONCURRENCY: usize = 8;

#[derive(serde::Deserialize, Default)]
struct FeedApiQuery {
    space: Option<String>,
    space_id: Option<String>,
    tag: Option<String>,
    /// A thread type, so a game can read just a space's announcements.
    #[serde(rename = "type")]
    thread_type: Option<String>,
    sort: Option<String>,
    cursor: Option<String>,
    limit: Option<i32>,
}

/// The `/forum/` feed as JSON. `next` is null on a short page as well as
/// under `hot`, so a consumer can stop without one more empty request.
async fn api_feed(
    State(state): State<AppStateRef>,
    headers: HeaderMap,
    Query(q): Query<FeedApiQuery>,
) -> Response {
    let Some(svc) = &state.forum else {
        return list_unavailable();
    };
    let given = |v: &Option<String>| v.clone().filter(|s| !s.is_empty());

    // `space_id` wins over `space`: a caller holding the id skips the lookup.
    let (space_id, space) = match (given(&q.space_id), given(&q.space)) {
        (Some(id), _) if !is_uuid(&id) => {
            return reply(
                StatusCode::BAD_REQUEST,
                json!({"error": "space_id must be a UUID"}),
            );
        }
        (Some(id), _) => (Some(id), None),
        (None, Some(slug)) => match svc.get_space_by_slug(&slug).await {
            Ok(Some(space)) => (Some(space.id.clone()), Some(space)),
            Ok(None) => {
                return reply(StatusCode::NOT_FOUND, json!({"error": "space not found"}));
            }
            Err(e) => {
                tracing::error!("forum: get_space_by_slug({}) failed: {}", slug, e);
                return api_upstream_error();
            }
        },
        (None, None) => (None, None),
    };

    let tag = match given(&q.tag) {
        Some(slug) => match svc.get_tag_by_slug(&slug).await {
            Ok(Some(t)) => Some(t),
            Ok(None) => return reply(StatusCode::NOT_FOUND, json!({"error": "tag not found"})),
            Err(e) => {
                tracing::error!("forum: get_tag_by_slug({}) failed: {}", slug, e);
                return api_upstream_error();
            }
        },
        None => None,
    };

    let thread_type = given(&q.thread_type).map(|t| t.to_ascii_lowercase());
    if let Some(t) = &thread_type
        && !compose::THREAD_TYPES.contains(&t.as_str())
    {
        return reply(
            StatusCode::BAD_REQUEST,
            json!({"error": format!("type must be one of {}", compose::THREAD_TYPES.join(", "))}),
        );
    }

    let cursor = q.cursor.as_deref().filter(|c| !c.is_empty());
    if cursor.is_some_and(|c| !is_feed_cursor(c)) {
        return reply(StatusCode::BAD_REQUEST, json!({"error": "invalid cursor"}));
    }

    let sort = normalize_sort(q.sort.as_deref());
    let limit = q.limit.unwrap_or(FEED_PAGE_SIZE).clamp(1, FEED_PAGE_SIZE);
    let query = FeedQuery {
        space_id: space_id.as_deref(),
        tag_id: tag.as_ref().map(|t| t.id),
        thread_type: thread_type.as_deref(),
        sort,
        cursor,
        limit,
        ..FeedQuery::default()
    };

    let FeedPage {
        mut rows,
        cursor,
        full,
    } = match svc.fetch_feed(&query).await {
        Ok(page) => page,
        Err(e) => {
            tracing::error!("forum: fetch_feed api failed: {}", e);
            return api_upstream_error();
        }
    };
    let next = if full { cursor } else { None };

    let (spaces_by_id, spaces_known) = feed_spaces(svc, space, &rows, "feed api").await;
    rows.retain(|r| listable(r, &spaces_by_id, spaces_known));

    let author_ids: Vec<String> = rows.iter().map(|r| r.author_id.clone()).collect();
    let thread_ids: Vec<String> = rows.iter().map(|r| r.id.clone()).collect();
    let (usernames_by_id, avatars_by_id, tags) = tokio::join!(
        usernames(&state, &author_ids, "feed api"),
        avatars(&state, &author_ids),
        tags_by_thread(svc, &thread_ids),
    );
    let authors = Authors {
        usernames: &usernames_by_id,
        avatars: &avatars_by_id,
    };

    let threads: Vec<serde_json::Value> = rows
        .iter()
        .map(|row| {
            let tags = tags.get(&row.id).map(Vec::as_slice).unwrap_or_default();
            feed_thread(row, &spaces_by_id, &authors, tags)
        })
        .collect();

    json_cached(&headers, json!({"threads": threads, "next": next}))
}

/// Unlike the page, a failed comments read is a 502: an empty list here would
/// tell a consumer the thread has no replies.
async fn api_thread(
    State(state): State<AppStateRef>,
    Path(slug_or_id): Path<String>,
    headers: HeaderMap,
    Query(q): Query<CommentsQuery>,
) -> Response {
    let Some(svc) = &state.forum else {
        return list_unavailable();
    };
    if q.after
        .as_deref()
        .is_some_and(|c| crate::forum::comment_cursor(c).is_none())
    {
        return reply(
            StatusCode::BAD_REQUEST,
            json!({"error": "after is not a comment cursor"}),
        );
    }

    let (thread, space) = match svc.get_thread_by_slug_or_id(None, &slug_or_id).await {
        Ok(Some(pair)) => pair,
        Ok(None) => return reply(StatusCode::NOT_FOUND, json!({"error": "thread not found"})),
        Err(LookupError::Ambiguous) => return ambiguous_slug(&slug_or_id),
        Err(e) => {
            tracing::error!(
                "forum: get_thread_by_slug_or_id({}) api failed: {}",
                slug_or_id,
                e
            );
            return api_upstream_error();
        }
    };

    let comments = match svc
        .get_comments_for_thread(&thread.id, q.after.as_deref())
        .await
    {
        Ok(page) => page,
        Err(e) => {
            tracing::error!(
                "forum: get_comments_for_thread({}) api failed: {}",
                thread.id,
                e
            );
            return api_upstream_error();
        }
    };

    let author_ids: Vec<String> = std::iter::once(thread.author_id.clone())
        .chain(comments.rows.iter().map(|c| c.author_id.clone()))
        .collect();
    let (usernames_by_id, avatars_by_id, tag_rows, listed) = tokio::join!(
        usernames(&state, &author_ids, "thread api"),
        avatars(&state, &author_ids),
        async {
            svc.get_thread_tags(&thread.id).await.unwrap_or_else(|e| {
                tracing::warn!("forum: get_thread_tags({}) failed: {}", thread.id, e);
                Vec::new()
            })
        },
        listed_in(svc, &thread.id),
    );
    let authors = Authors {
        usernames: &usernames_by_id,
        avatars: &avatars_by_id,
    };

    let mut detail = thread_detail(
        &thread,
        &space,
        &authors,
        &tag_rows,
        &listed,
        &comments.rows,
    );
    detail["next_comments"] = json!(comments.next);
    json_cached(&headers, detail)
}

/// Whether the thread can be read, for a page that only links to it.
async fn api_thread_exists(
    State(state): State<AppStateRef>,
    Path(slug_or_id): Path<String>,
) -> Response {
    let Some(svc) = &state.forum else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let status = match svc.get_thread_by_slug_or_id(None, &slug_or_id).await {
        Ok(Some(_)) => StatusCode::OK,
        Ok(None) => StatusCode::NOT_FOUND,
        Err(LookupError::Ambiguous) => StatusCode::CONFLICT,
        Err(e) => {
            tracing::error!("forum: thread {slug_or_id} head failed: {e}");
            return StatusCode::BAD_GATEWAY.into_response();
        }
    };
    (status, [(header::CACHE_CONTROL, "public, max-age=30")]).into_response()
}

/// Open spaces only, in the order the thread was listed in them: a closed
/// space's listing leads nowhere.
async fn listed_in(svc: &ForumService, thread_id: &str) -> Vec<SpaceRow> {
    let ids = match svc.thread_listings(thread_id).await {
        Ok(ids) if !ids.is_empty() => ids,
        Ok(_) => return Vec::new(),
        Err(e) => {
            tracing::warn!("forum: thread_listings({}) failed: {}", thread_id, e);
            return Vec::new();
        }
    };
    let spaces = svc.list_spaces().await.unwrap_or_default();
    ids.iter()
        .filter_map(|id| spaces.iter().find(|s| &s.id == id).cloned())
        .collect()
}

/// Holy has no uuid rule, so these are reported in its shape by hand.
#[allow(clippy::result_large_err)]
fn require_uuids(fields: &[(&'static str, &str)]) -> Result<(), Response> {
    let errors: Vec<holy::FieldError> = fields
        .iter()
        .filter(|(_, value)| !is_uuid(value))
        .map(|&(field, _)| holy::FieldError {
            field,
            rule: "uuid",
            message: "not a valid UUID",
        })
        .collect();
    if errors.is_empty() {
        Ok(())
    } else {
        Err(invalid_payload(errors))
    }
}

/// The trusted backend and the forum, in the order `writer` checks the user
/// routes.
#[allow(clippy::result_large_err)]
async fn service_writer<'a>(
    state: &'a AppState,
    headers: &HeaderMap,
) -> Result<&'a ForumService, Response> {
    require_service_role(state, headers).await?;
    state.forum.as_ref().ok_or_else(api_unavailable)
}

/// `user_id` is taken on trust: the caller has already authenticated the
/// member some other way, such as the BBS's telnet claim, or is posting as its
/// own account, as a game's news does.
#[derive(holy::Sanitize)]
struct ServiceThreadBody {
    #[holy(sanitize = "trim")]
    user_id: String,
    space_id: Option<String>,
    space: Option<String>,
    #[holy(sanitize = "trim, control_strip, truncate(180)")]
    title: String,
    #[holy(sanitize = "nul_strip, truncate(50000)")]
    body: String,
    #[holy(sanitize = "trim, lowercase, truncate(32)")]
    thread_type: String,
    type_data: serde_json::Value,
    tags: Vec<String>,
    slug: Option<String>,
    locale: Option<String>,
    nsfw: bool,
    also_in: Vec<String>,
    idempotency_key: Option<String>,
}

impl From<wire::ServiceCreateThreadRequest> for ServiceThreadBody {
    fn from(r: wire::ServiceCreateThreadRequest) -> Self {
        Self {
            user_id: r.user_id,
            space_id: r.space_id,
            space: r.space,
            title: r.title,
            body: r.body,
            thread_type: thread_type_or_default(r.thread_type),
            // The wire holds an object's text, checked as one when it was read.
            type_data: serde_json::from_str(&r.type_data).unwrap_or_else(|_| json!({})),
            tags: r.tags,
            slug: r.slug,
            locale: r.locale,
            nsfw: r.nsfw,
            also_in: r.also_in,
            idempotency_key: r.idempotency_key,
        }
    }
}

/// How long a key answers with its thread: longer than any sane retry loop.
const IDEMPOTENCY_TTL: Duration = Duration::from_secs(24 * 3600);
/// What a key holds while its write is in flight.
const IDEMPOTENCY_PENDING: &str = "pending";

fn is_idempotency_key(k: &str) -> bool {
    (8..=128).contains(&k.len())
        && k.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b':'))
}

async fn api_service_create_thread(
    State(state): State<AppStateRef>,
    headers: HeaderMap,
    Json(request): Json<wire::ServiceCreateThreadRequest>,
) -> Response {
    let mut payload = ServiceThreadBody::from(request);
    if let Err(errors) = payload.sanitize() {
        return invalid_payload(errors);
    }
    if let Err(resp) = require_uuids(&[("user_id", &payload.user_id)]) {
        return resp;
    }
    let trimmed = |v: Option<String>| v.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    let space = match (trimmed(payload.space_id), trimmed(payload.space)) {
        (Some(id), _) => SpaceRef::Id(id),
        (None, Some(slug)) => SpaceRef::Slug(slug.to_ascii_lowercase()),
        (None, None) => SpaceRef::Slug(String::new()),
    };
    let key = trimmed(payload.idempotency_key);
    if key.as_deref().is_some_and(|k| !is_idempotency_key(k)) {
        return compose_invalid(vec![compose::FieldError {
            field: "idempotency_key",
            message: "8 to 128 of letters, digits and -_.:".into(),
        }]);
    }
    let thread = NewThread {
        space,
        title: payload.title,
        body: payload.body,
        thread_type: payload.thread_type,
        type_data: payload.type_data,
        tags: payload.tags,
        slug: trimmed(payload.slug),
        locale: trimmed(payload.locale),
        nsfw: payload.nsfw,
        also_in: payload.also_in.iter().map(|s| space_ref(s)).collect(),
    };
    let svc = match service_writer(&state, &headers).await {
        Ok(svc) => svc,
        Err(resp) => return resp,
    };
    if let Err(errors) = thread.validate() {
        return compose_invalid(errors);
    }

    let Some(key) = key else {
        return create_thread_as(svc, &payload.user_id, &thread).await;
    };
    // Scoped to the author, so two callers' keys cannot collide.
    let claim_key = format!("forum:idem:thread:{}:{key}", payload.user_id);
    let Some(kv) = &state.kv else {
        return reply(
            StatusCode::SERVICE_UNAVAILABLE,
            json!({"error": "idempotency unavailable"}),
        );
    };
    match kv
        .kv_claim(&claim_key, IDEMPOTENCY_PENDING, IDEMPOTENCY_TTL)
        .await
    {
        None => reply(
            StatusCode::SERVICE_UNAVAILABLE,
            json!({"error": "idempotency unavailable"}),
        ),
        Some(Some(held)) if held.is_empty() || held == IDEMPOTENCY_PENDING => reply(
            StatusCode::CONFLICT,
            json!({"error": "a request with this idempotency_key is in flight"}),
        ),
        Some(Some(thread_id)) => created(StatusCode::OK, &thread_id),
        Some(None) => match create_thread_id(svc, &payload.user_id, &thread).await {
            Ok(thread_id) => {
                if kv
                    .kv_set_str_ttl(&claim_key, &thread_id, IDEMPOTENCY_TTL)
                    .await
                    .is_none()
                {
                    tracing::warn!(thread_id, "forum: idempotency result not stored");
                }
                created(StatusCode::CREATED, &thread_id)
            }
            Err(resp) => {
                kv.kv_delete(&claim_key).await;
                resp
            }
        },
    }
}

#[derive(holy::Sanitize)]
struct ServiceCommentBody {
    #[holy(sanitize = "trim")]
    user_id: String,
    #[holy(sanitize = "nul_strip, truncate(50000)")]
    body: String,
    parent_id: Option<String>,
}

async fn api_service_create_comment(
    State(state): State<AppStateRef>,
    Path(slug_or_id): Path<String>,
    headers: HeaderMap,
    Json(request): Json<wire::ServiceCreateCommentRequest>,
) -> Response {
    let mut payload = ServiceCommentBody {
        user_id: request.user_id,
        body: request.body,
        parent_id: request.parent_id,
    };
    if let Err(errors) = payload.sanitize() {
        return invalid_payload(errors);
    }
    if let Err(resp) = require_uuids(&[("user_id", &payload.user_id)]) {
        return resp;
    }
    let svc = match service_writer(&state, &headers).await {
        Ok(svc) => svc,
        Err(resp) => return resp,
    };

    create_comment_as(
        svc,
        &payload.user_id,
        &slug_or_id,
        &payload.body,
        payload.parent_id.as_deref(),
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::auth::{JwtCache, JwtVerifier};
    use axum::body::Body;
    use axum::http::Request;
    use base64::Engine;
    use http_body_util::BodyExt;
    use tower::ServiceExt;

    async fn send(state: AppState, req: Request<Body>) -> (StatusCode, HeaderMap, String) {
        let res = router(Arc::new(state)).oneshot(req).await.unwrap();
        let status = res.status();
        let headers = res.headers().clone();
        let bytes = res.into_body().collect().await.unwrap().to_bytes();
        (
            status,
            headers,
            String::from_utf8_lossy(&bytes).into_owned(),
        )
    }

    async fn fetch(state: AppState, uri: &str) -> (StatusCode, HeaderMap, String) {
        send(state, Request::get(uri).body(Body::empty()).unwrap()).await
    }

    fn json_of(body: &str) -> serde_json::Value {
        serde_json::from_str(body).unwrap()
    }

    /// A GoTrue on loopback that accepts any token as user `u1`, so the routes
    /// past verification can be reached without Supabase.
    async fn fake_gotrue() -> JwtCache {
        let app = Router::new().route(
            "/auth/v1/user",
            get(|| async {
                Json(json!({"id": "u1", "email": "u1@kbve.com", "role": "authenticated"}))
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        JwtCache::new(format!("http://{addr}"), "anon".into())
    }

    fn token() -> String {
        let claims = base64::engine::general_purpose::URL_SAFE_NO_PAD
            .encode(json!({"sub": "u1", "exp": 4_102_444_800_i64}).to_string());
        format!("e30.{claims}.sig")
    }

    fn request(method: &str, uri: &str, body: &str, token: Option<&str>) -> Request<Body> {
        let mut req = Request::builder()
            .method(method)
            .uri(uri)
            .header(header::CONTENT_TYPE, "application/json");
        if let Some(t) = token {
            req = req.header(header::AUTHORIZATION, format!("Bearer {t}"));
        }
        req.body(Body::from(body.to_string())).unwrap()
    }

    const WRITES: &[(&str, &str, &str)] = &[
        (
            "POST",
            "/api/v1/forum/threads",
            r#"{"space_slug":"support","title":"Hi","body":"hello"}"#,
        ),
        ("POST", "/api/v1/forum/preview", r#"{"body":"hi"}"#),
        (
            "POST",
            "/api/v1/forum/t/welcome/comments",
            r#"{"body":"hi"}"#,
        ),
        ("PATCH", "/api/v1/forum/c/c1", r#"{"body":"hi"}"#),
        (
            "DELETE",
            "/api/v1/forum/c/c1",
            r#"{"body":"","reason":"spam"}"#,
        ),
        ("PATCH", "/api/v1/forum/c/c1/moderate", r#"{"body":"x"}"#),
    ];

    #[tokio::test]
    async fn health_is_ok() {
        let (status, _, body) = fetch(AppState::default(), "/health").await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(json_of(&body), json!({"status": "ok", "kv_l2": null}));
    }

    #[tokio::test]
    async fn a_valkey_outage_shows_in_health_and_stays_ready() {
        use jedi::state::kv::{KvCache, KvCacheConfig, connect_valkey_pool};

        let pool = connect_valkey_pool("redis://127.0.0.1:1", 1).await.unwrap();
        let config = KvCacheConfig {
            l2_enabled: true,
            ..KvCacheConfig::from_env()
        };
        let state = AppState {
            kv: Some(KvCache::new(config, Some(pool))),
            ..AppState::default()
        };
        let (status, _, body) = fetch(state, "/health").await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(json_of(&body), json!({"status": "ok", "kv_l2": false}));
    }

    #[tokio::test]
    async fn responses_carry_the_security_headers() {
        let (_, headers, _) = fetch(AppState::default(), "/forum/").await;
        assert_eq!(headers[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
        assert_eq!(headers[header::X_FRAME_OPTIONS], "DENY");
        assert_eq!(
            headers["referrer-policy"],
            "strict-origin-when-cross-origin"
        );
    }

    #[tokio::test]
    async fn redirects_are_permanent() {
        for (from, to) in [
            ("/forum", "/forum/"),
            ("/forum/compose/", "/forum/compose"),
            ("/forum/tags/", "/forum/tags"),
            ("/forum/s/support/", "/forum/s/support"),
            ("/forum/s/support/?sort=new", "/forum/s/support"),
            ("/forum/tag/rust/", "/forum/tag/rust"),
            ("/forum/t/welcome/", "/forum/t/welcome"),
            ("/forum/s/a%0Ab/", "/forum/s/a%0Ab"),
            ("/forum/c/", "/forum/"),
            ("/forum/c/support", "/forum/s/support"),
            ("/forum/c/support/", "/forum/s/support"),
            ("/forum/c/a%0Ab", "/forum/s/a%0Ab"),
            ("/api/v1/forum/tags/", "/api/v1/forum/tags"),
            ("/api/v1/forum/spaces/", "/api/v1/forum/spaces"),
        ] {
            let (status, headers, _) = fetch(AppState::default(), from).await;
            assert_eq!(status, StatusCode::PERMANENT_REDIRECT, "{from}");
            assert_eq!(headers[header::LOCATION], to, "{from}");
        }
    }

    #[tokio::test]
    async fn pages_without_the_service_are_503() {
        for uri in [
            "/forum/",
            "/forum/?sort=top",
            "/forum/s/support",
            "/forum/tag/rust",
            "/forum/tags",
            "/forum/t/welcome",
        ] {
            let (status, _, body) = fetch(AppState::default(), uri).await;
            assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{uri}");
            assert_eq!(body, "forum service unavailable", "{uri}");
        }
    }

    #[tokio::test]
    async fn the_compose_page_needs_no_service() {
        let (status, headers, html) =
            fetch(AppState::default(), "/forum/compose?space=support").await;
        assert_eq!(status, StatusCode::OK);
        assert!(
            headers[header::CONTENT_TYPE]
                .to_str()
                .unwrap()
                .starts_with("text/html")
        );
        assert!(html.contains("New thread"));
        assert!(html.contains(r#"value="support""#));

        let (_, _, html) = fetch(
            AppState::default(),
            "/forum/compose?space=%22%3E%3Cscript%3E",
        )
        .await;
        assert!(!html.contains("\"><script>"));
    }

    #[tokio::test]
    async fn the_json_lists_without_the_service_are_503() {
        for uri in ["/api/v1/forum/tags", "/api/v1/forum/spaces"] {
            let (status, _, body) = fetch(AppState::default(), uri).await;
            assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{uri}");
            assert_eq!(
                json_of(&body),
                json!({"error": "forum service unavailable"}),
                "{uri}"
            );
        }
    }

    #[tokio::test]
    async fn writes_without_a_token_are_401() {
        for (method, uri, body) in WRITES {
            let (status, _, resp) =
                send(AppState::default(), request(method, uri, body, None)).await;
            assert_eq!(status, StatusCode::UNAUTHORIZED, "{method} {uri}");
            assert_eq!(
                json_of(&resp),
                json!({"error": "Missing authentication"}),
                "{method} {uri}"
            );
        }
    }

    #[tokio::test]
    async fn writes_without_a_verifier_are_503() {
        for (method, uri, body) in WRITES {
            let (status, _, resp) = send(
                AppState::default(),
                request(method, uri, body, Some(&token())),
            )
            .await;
            assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{method} {uri}");
            assert_eq!(json_of(&resp), json!({"error": "Auth service unavailable"}));
        }
    }

    #[tokio::test]
    async fn a_rejected_token_is_401() {
        let app = Router::new().route(
            "/auth/v1/user",
            get(|| async { (StatusCode::UNAUTHORIZED, "bad jwt") }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let state = AppState {
            jwt: Some(JwtCache::new(format!("http://{addr}"), "anon".into())),
            ..AppState::default()
        };
        let (method, uri, body) = WRITES[0];
        let (status, _, resp) = send(state, request(method, uri, body, Some(&token()))).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        assert_eq!(json_of(&resp), json!({"error": "Invalid or expired token"}));
    }

    #[test]
    fn a_key_posts_only_where_every_member_may() {
        let space = |id: &str, policy: &str| {
            let mut row: crate::forum::SpaceRow = serde_json::from_value(json!({
                "id": id, "slug": id, "name": id, "status": "active",
                "post_policy": policy, "thread_count": 0
            }))
            .unwrap();
            row.post_policy = policy.into();
            (id.to_string(), row)
        };
        let spaces: HashMap<_, _> = [space("open1", "open"), space("news", "staff")].into();
        assert!(open_to_keys(&["open1".into()], &spaces));
        assert!(!open_to_keys(&["open1".into(), "news".into()], &spaces));
        assert!(
            !open_to_keys(&["gone".into()], &spaces),
            "an unknown space is not open"
        );
    }

    #[test]
    fn a_key_lists_only_its_owners_threads() {
        assert!(key_may_list(true, "u1", "u1"));
        assert!(
            !key_may_list(true, "someone-else", "u1"),
            "staff relisting is not a key's to do"
        );
        assert!(
            key_may_list(false, "someone-else", "u1"),
            "a session keeps what the RPC allows"
        );
    }

    #[tokio::test]
    async fn a_key_never_reaches_a_moderation_route() {
        let key = "kbve_0a1b2c3d_AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";
        for (method, uri, body) in [
            (
                "DELETE",
                "/api/v1/forum/c/c1",
                r#"{"body":"","reason":"spam"}"#,
            ),
            ("PATCH", "/api/v1/forum/c/c1/moderate", r#"{"body":"x"}"#),
            ("POST", "/api/v1/forum/t/t1/listings/support/unlist", "{}"),
            ("POST", "/api/v1/forum/t/t1/listings/support/relist", "{}"),
        ] {
            let (status, _, resp) =
                send(AppState::default(), request(method, uri, body, Some(key))).await;
            assert_eq!(status, StatusCode::FORBIDDEN, "{method} {uri}: {resp}");
            assert_eq!(
                json_of(&resp),
                json!({"error": "an api key cannot moderate"})
            );
        }
    }

    #[tokio::test]
    async fn a_key_on_a_write_goes_to_the_key_resolver_not_gotrue() {
        let key = "kbve_0a1b2c3d_AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";
        let state = AppState {
            jwt: Some(fake_gotrue().await),
            ..AppState::default()
        };
        let (method, uri, body) = WRITES[0];
        let (status, _, resp) = send(state, request(method, uri, body, Some(key))).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{resp}");
        assert_eq!(
            json_of(&resp),
            json!({"error": "authentication unavailable"})
        );
    }

    #[tokio::test]
    async fn verified_writes_without_the_service_are_503() {
        for (method, uri, body) in WRITES {
            let state = AppState {
                jwt: Some(fake_gotrue().await),
                ..AppState::default()
            };
            let (status, _, resp) = send(state, request(method, uri, body, Some(&token()))).await;
            assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{method} {uri}");
            assert_eq!(
                json_of(&resp),
                json!({"error": "Forum service unavailable"})
            );
        }
    }

    #[tokio::test]
    async fn a_malformed_write_is_refused_before_auth() {
        for (method, uri, _) in WRITES {
            let (status, _, _) = send(
                AppState::default(),
                request(method, uri, r#"{"nope":1}"#, None),
            )
            .await;
            assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{method} {uri}");

            let (status, _, _) = send(AppState::default(), request(method, uri, "{", None)).await;
            assert_eq!(status, StatusCode::BAD_REQUEST, "{method} {uri}");

            let (status, _, _) = send(
                AppState::default(),
                Request::builder()
                    .method(*method)
                    .uri(*uri)
                    .body(Body::from("{}"))
                    .unwrap(),
            )
            .await;
            assert_eq!(status, StatusCode::UNSUPPORTED_MEDIA_TYPE, "{method} {uri}");
        }
    }

    #[tokio::test]
    async fn the_wrong_method_is_405() {
        for (method, uri) in [
            ("GET", "/api/v1/forum/threads"),
            ("POST", "/api/v1/forum/c/c1"),
            ("DELETE", "/api/v1/forum/c/c1/moderate"),
            ("POST", "/forum/"),
        ] {
            let (status, _, _) = send(
                AppState::default(),
                Request::builder()
                    .method(method)
                    .uri(uri)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await;
            assert_eq!(status, StatusCode::METHOD_NOT_ALLOWED, "{method} {uri}");
        }
    }

    /// A PostgREST on loopback that knows one space, one tag, no threads, and
    /// says nobody is staff.
    async fn fake_postgrest() -> ForumService {
        let space = json!({"id": "s1", "slug": "support", "name": "Support",
                           "description": null, "status": "active",
                           "allowed_types": ["discussion", "question"]});
        let tag = json!({"id": 1, "slug": "rust", "name": "Rust",
                         "description": null, "thread_count": 4});
        let app = Router::new()
            .route(
                "/rest/v1/spaces",
                get(move |Query(q): Query<HashMap<String, String>>| {
                    let space = space.clone();
                    async move {
                        match q.get("slug").map(String::as_str) {
                            Some("eq.support") | None => Json(json!([space])),
                            Some(_) => Json(json!([])),
                        }
                    }
                }),
            )
            .route("/rest/v1/threads", get(|| async { Json(json!([])) }))
            .route(
                "/rest/v1/rpc/service_list_tags",
                post(move || {
                    let tag = tag.clone();
                    async move { Json(json!([tag])) }
                }),
            )
            .route(
                "/rest/v1/rpc/service_get_tag_by_slug",
                post(|| async { Json(json!([])) }),
            )
            .route("/rest/v1/rpc/is_staff", post(|| async { "false" }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        ForumService::from_config(&jedi::supabase::SupabaseConfig {
            url: format!("http://{addr}"),
            service_role_key: Some("service".into()),
        })
        .unwrap()
    }

    async fn with_forum() -> AppState {
        AppState {
            forum: Some(fake_postgrest().await),
            jwt: Some(fake_gotrue().await),
            ..AppState::default()
        }
    }

    #[tokio::test]
    async fn an_unknown_space_gets_its_page_as_a_404() {
        let (status, headers, html) = fetch(with_forum().await, "/forum/s/nope").await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(headers[header::CACHE_CONTROL], "public, max-age=60");
        assert!(html.contains("s/nope"));
    }

    #[tokio::test]
    async fn a_space_shows_threads_listed_into_it() {
        let (state, _) = upstream().await;
        let (status, _, body) = fetch(state, "/api/v1/forum/feed?space=tech&sort=new").await;
        assert_eq!(status, StatusCode::OK);
        let threads = json_of(&body)["threads"].clone();
        assert_eq!(threads.as_array().unwrap().len(), 1, "{threads}");
        assert_eq!(threads[0]["id"], "T1");
        assert_eq!(threads[0]["space"]["slug"], "support");

        let (state, _) = upstream().await;
        let (status, _, html) = fetch(state, "/forum/s/tech?sort=new").await;
        assert_eq!(status, StatusCode::OK);
        assert!(html.contains("Thread 1"), "{html}");
        assert!(!html.contains("Thread 2"), "{html}");
    }

    #[tokio::test]
    async fn an_unknown_tag_or_thread_is_a_404() {
        let (status, _, body) = fetch(with_forum().await, "/forum/tag/nope").await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(body, "tag 'nope' not found");

        let (status, _, _) = fetch(with_forum().await, "/forum/t/nope").await;
        assert_eq!(status, StatusCode::NOT_FOUND);

        let (status, _, body) = send(
            with_forum().await,
            request(
                "POST",
                "/api/v1/forum/t/nope/comments",
                r#"{"body":"hi"}"#,
                Some(&token()),
            ),
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(json_of(&body), json!({"error": "thread 'nope' not found"}));

        let (status, _, body) = send(
            with_forum().await,
            request(
                "POST",
                "/api/v1/forum/threads",
                r#"{"space_slug":"Nope","title":"Title","body":"b"}"#,
                Some(&token()),
            ),
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(
            json_of(&body),
            json!({"error": "space 'nope' not found or inactive"})
        );
    }

    #[tokio::test]
    async fn the_json_lists_keep_their_shape_and_cache_header() {
        let (status, headers, body) = fetch(with_forum().await, "/api/v1/forum/tags").await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(headers[header::CACHE_CONTROL], "public, max-age=300");
        assert_eq!(
            json_of(&body),
            json!({"tags": [{"id": 1, "slug": "rust", "name": "Rust",
                             "description": null, "thread_count": 4}]})
        );

        let (status, headers, body) = fetch(with_forum().await, "/api/v1/forum/spaces").await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(headers[header::CACHE_CONTROL], "public, max-age=300");
        assert_eq!(json_of(&body)["spaces"][0]["slug"], "support");
        assert_eq!(
            json_of(&body)["spaces"][0]["allowed_types"],
            json!(["discussion", "question"])
        );

        let (status, _, html) = fetch(with_forum().await, "/forum/tags").await;
        assert_eq!(status, StatusCode::OK);
        assert!(html.contains("/forum/tag/rust"));
    }

    #[tokio::test]
    async fn a_preview_is_the_post_it_will_be() {
        let (status, _, body) = send(
            with_forum().await,
            request(
                "POST",
                "/api/v1/forum/preview",
                r#"{"body":"**hi** #Rust and #rust <script>x</script>"}"#,
                Some(&token()),
            ),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let body = json_of(&body);
        let html = body["html"].as_str().unwrap();
        assert!(html.contains("<strong>hi</strong>"), "{html}");
        assert!(!html.contains("<script>"), "{html}");
        assert!(html.contains(r#"href="/forum/tag/rust""#), "{html}");
        assert_eq!(body["tags"], json!(["rust"]));

        let (_, _, body) = send(
            with_forum().await,
            request(
                "POST",
                "/api/v1/forum/preview",
                r##"{"body":"#rust","space_slug":"support"}"##,
                Some(&token()),
            ),
        )
        .await;
        assert_eq!(json_of(&body)["tags"], json!(["support", "rust"]));
    }

    #[tokio::test]
    async fn staff_writes_refuse_a_member() {
        for (method, uri, body) in &WRITES[4..] {
            let (status, _, resp) = send(
                with_forum().await,
                request(method, uri, body, Some(&token())),
            )
            .await;
            assert_eq!(status, StatusCode::FORBIDDEN, "{method} {uri}");
            assert_eq!(
                json_of(&resp),
                json!({"error": "staff permissions required"})
            );
        }
    }

    #[tokio::test]
    async fn an_unreachable_upstream_is_502() {
        let state = AppState {
            forum: ForumService::from_config(&jedi::supabase::SupabaseConfig {
                url: "http://127.0.0.1:1".into(),
                service_role_key: Some("service".into()),
            }),
            ..AppState::default()
        };
        let (status, _, body) = fetch(state, "/forum/").await;
        assert_eq!(status, StatusCode::BAD_GATEWAY);
        assert_eq!(body, "forum upstream error");
    }

    #[test]
    fn write_bodies_are_cleaned_before_use() {
        let mut body = CreateThreadBody::from(
            serde_json::from_value::<wire::CreateThreadRequest>(json!({
                "space_slug": "  Support Desk ",
                "title": " Hi\u{7}there ",
                "body": "a\u{0}b",
            }))
            .unwrap(),
        );
        assert!(body.sanitize().is_ok());
        assert_eq!(body.thread_type, "discussion");
        assert!(!body.title.contains('\u{7}'));
        assert_eq!(body.title.trim(), body.title);
        assert_eq!(body.body, "ab");
        assert!(
            body.space_slug
                .chars()
                .all(|c| c.is_ascii_lowercase() || c == '-')
        );

        let mut edit: EditCommentBody = serde_json::from_value(
            json!({"body": "x", "reason": format!(" {} ", "r".repeat(600))}),
        )
        .unwrap();
        assert!(edit.sanitize().is_ok());
        assert_eq!(edit.reason.unwrap().chars().count(), 500);
    }

    const ALICE: &str = "00000000-0000-4000-8000-00000000000a";
    const BOB: &str = "00000000-0000-4000-8000-00000000000b";
    const SPACE: &str = "00000000-0000-4000-8000-000000000051";
    const TECH: &str = "00000000-0000-4000-8000-000000000052";
    const THREAD: &str = "01HZX3K9Q4V7M2N8P5R6T1W0YB";

    type Calls = Arc<std::sync::Mutex<Vec<(String, serde_json::Value)>>>;

    async fn serve(app: Router) -> String {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        format!("http://{addr}")
    }

    /// GoTrue that answers with the token's own `sub` and `role`, as the
    /// wallet's tests do, so a service_role token can be told from a member's.
    async fn role_gotrue() -> JwtCache {
        let app = Router::new().route(
            "/auth/v1/user",
            get(|headers: HeaderMap| async move {
                let token = headers[header::AUTHORIZATION]
                    .to_str()
                    .unwrap()
                    .trim_start_matches("Bearer ")
                    .to_string();
                let claims = token.split('.').nth(1).unwrap();
                let claims: serde_json::Value = serde_json::from_slice(
                    &base64::engine::general_purpose::URL_SAFE_NO_PAD
                        .decode(claims)
                        .unwrap(),
                )
                .unwrap();
                Json(json!({"id": claims["sub"], "role": claims["role"]}))
            }),
        );
        JwtCache::new(serve(app).await, "anon".into())
    }

    const SECRET: &[u8] = b"forum-test-jwt-secret";

    fn mint(secret: &[u8], claims: serde_json::Value) -> String {
        jsonwebtoken::encode(
            &jsonwebtoken::Header::default(),
            &claims,
            &jsonwebtoken::EncodingKey::from_secret(secret).unwrap(),
        )
        .unwrap()
    }

    fn token_as(sub: &str, role: &str) -> String {
        mint(
            SECRET,
            json!({"sub": sub, "role": role, "exp": 4_102_444_800_i64}),
        )
    }

    /// Shaped like the real service_role key: no `sub`.
    fn service_token() -> String {
        mint(
            SECRET,
            json!({"iss": "supabase", "role": "service_role", "exp": 4_102_444_800_i64}),
        )
    }

    fn verifier() -> JwtVerifier {
        JwtVerifier::new("http://127.0.0.1:9/unused", Some(SECRET), None, None)
    }

    fn space_row() -> serde_json::Value {
        json!({"id": SPACE, "slug": "support", "name": "Support",
               "description": null, "status": "active"})
    }

    fn feed_row(i: usize) -> serde_json::Value {
        json!({"id": format!("T{i}"), "title": format!("Thread {i}"),
               "body": "Hello **all** #rust", "author_id": ALICE, "space_id": SPACE,
               "thread_type": "discussion", "status": "active", "comment_count": 1,
               "view_count": 5, "score": 3, "upvote_count": 3, "downvote_count": 0,
               "last_activity_at": null, "created_at": format!("2025-01-0{i}T00:00:00+00:00"),
               "nsfw": false, "pinned": false, "slug": null})
    }

    /// What the loopback PostgREST answers, by path. Table reads see their
    /// query string as `args`, RPCs their body.
    fn upstream_answer(path: &str, args: &serde_json::Value) -> Response {
        let tag = json!({"id": 1, "slug": "rust", "name": "Rust",
                         "description": null, "thread_count": 4});
        let comments = [
            json!({"id": "C1", "thread_id": THREAD, "parent_comment_id": null,
                   "author_id": BOB, "body": "*first*", "depth": 0, "score": 1,
                   "status": "active", "created_at": "2025-01-02T00:00:00+00:00"}),
            json!({"id": "C2", "thread_id": THREAD, "parent_comment_id": "C1",
                   "author_id": BOB, "body": "removed spam", "depth": 1, "score": 0,
                   "status": "removed", "created_at": "2025-01-03T00:00:00+00:00"}),
        ];
        let body = match path {
            "/rest/v1/spaces" => {
                let listing = args.get("slug").is_none() && args.get("id").is_none();
                let known = listing
                    || args["slug"] == "eq.support"
                    || args["id"].as_str().is_some_and(|f| f.contains(SPACE));
                if known {
                    json!([space_row(), {"id": TECH, "slug": "tech", "name": "Tech",
                                          "description": null, "status": "active"}])
                } else {
                    json!([])
                }
            }
            "/rest/v1/threads" => {
                // As a regressed query would answer: rows the forum must not
                // show, handed back anyway.
                if args["slug"] == "eq.twin" {
                    let mut public = feed_row(1);
                    public["locked"] = json!(false);
                    public["slug"] = json!("twin");
                    public["space"] = space_row();
                    let mut hidden = public.clone();
                    hidden["id"] = json!("T2");
                    hidden["status"] = json!("scheduled");
                    let mut closed = public.clone();
                    closed["id"] = json!("T3");
                    closed["space_id"] = json!(TECH);
                    closed["space"] = json!({"id": TECH, "slug": "tech", "name": "Tech",
                                             "description": null, "status": "archived"});
                    json!([hidden, public, closed])
                } else if args["slug"] == "eq.dup" {
                    let mut here = feed_row(1);
                    here["locked"] = json!(false);
                    here["slug"] = json!("dup");
                    here["space"] = space_row();
                    let mut there = here.clone();
                    there["id"] = json!("T2");
                    there["space_id"] = json!(TECH);
                    there["space"] = json!({"id": TECH, "slug": "tech", "name": "Tech",
                                            "description": null, "status": "active"});
                    json!([here, there])
                } else if args["slug"] == "eq.soon" {
                    let mut t = feed_row(1);
                    t["status"] = json!("scheduled");
                    t["locked"] = json!(false);
                    t["space"] = space_row();
                    json!([t])
                } else if args["slug"] == "eq.closed" {
                    let mut t = feed_row(1);
                    t["locked"] = json!(false);
                    t["space"] = json!({"id": SPACE, "slug": "old", "name": "Old",
                                        "description": null, "status": "archived"});
                    json!([t])
                } else if args["slug"] == "eq.welcome" || args["id"] == format!("eq.{THREAD}") {
                    json!([{"id": THREAD, "slug": "welcome", "title": "Welcome",
                            "body": "Hello **all** #rust", "author_id": ALICE,
                            "space_id": SPACE, "thread_type": "discussion",
                            "status": "active", "locked": false, "nsfw": false,
                            "pinned": true, "comment_count": 1, "score": 3,
                            "created_at": "2025-01-01T00:00:00+00:00",
                            "last_activity_at": null, "space": space_row()}])
                } else if let Some(ids) = args["id"].as_str().and_then(|f| f.strip_prefix("in.")) {
                    let mut rows = vec![];
                    if ids.contains(MADE) {
                        rows.push(json!({"id": MADE, "status": "active", "space": space_row(),
                                         "body": "[x](https://taken.example/a/b/)"}));
                    }
                    if ids.contains(EDITED) {
                        rows.push(json!({"id": EDITED, "status": "active", "space": space_row(),
                                         "body": "https://taken.example/a/b/ https://cityvote.com/stories/a/"}));
                    }
                    if ids.contains(BURIED) {
                        rows.push(json!({"id": BURIED, "status": "removed", "body": "", "space": space_row()}));
                    }
                    json!(rows)
                } else if args["order"] == "last_activity_at.desc.nullslast" {
                    json!([{"id": "R1", "slug": "busy", "title": "Busy <now>", "space_id": SPACE,
                            "created_at": "2025-01-01T00:00:00+00:00",
                            "last_activity_at": "2025-01-05T00:00:00+00:00"}])
                } else {
                    json!([])
                }
            }
            "/rest/v1/rpc/service_publish_thread" if args["p_title"] == "Not theirs" => {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(json!({"code": "P0001", "message": "that id is not this author's"})),
                )
                    .into_response();
            }
            "/rest/v1/rpc/service_publish_thread" => json!("posted"),
            "/rest/v1/username" if args["username"] == "eq.nobody" => json!([]),
            "/rest/v1/comments" => json!(
                comments
                    .iter()
                    .filter(|c| args["status"] != "eq.active" || c["status"] == "active")
                    .collect::<Vec<_>>()
            ),
            "/rest/v1/username" => json!([{"user_id": ALICE, "username": "alice"}]),
            "/rest/v1/rpc/get_user_all_providers" if args["p_user_id"] == ALICE => {
                json!([{"provider": "discord", "identity_data": {},
                        "avatar_url": "https://cdn/alice.png"}])
            }
            "/rest/v1/rpc/get_user_all_providers" => json!([]),
            "/rest/v1/rpc/service_list_tags" => json!([{"id": 1, "slug": "rust", "name": "Rust",
                         "description": null, "thread_count": 4}]),
            "/rest/v1/rpc/service_fetch_feed" if args["p_space_id"] == TECH => {
                let mut listed = feed_row(1);
                listed["listed"] = json!(true);
                let mut closed = feed_row(2);
                closed["listed"] = json!(true);
                closed["space_id"] = json!("00000000-0000-4000-8000-0000000000ff");
                json!([listed, closed])
            }
            "/rest/v1/rpc/service_fetch_feed" => {
                let n = args["p_limit"].as_u64().unwrap().min(2) as usize;
                let mut rows: Vec<_> = (1..=n).map(feed_row).collect();
                if args["p_thread_type"] == "poll" {
                    rows[0]["status"] = json!("draft");
                    rows[1]["nsfw"] = json!(true);
                }
                json!(rows)
            }
            "/rest/v1/rpc/service_get_tag_by_slug" if args["p_slug"] == "rust" => json!([tag]),
            "/rest/v1/rpc/service_get_tag_by_slug" => json!([]),
            "/rest/v1/rpc/service_get_thread_tags" => {
                json!([{"id": 1, "slug": "rust", "name": "Rust"}])
            }
            "/rest/v1/rpc/service_resolve_or_create_tag_slugs" => json!([7]),
            "/rest/v1/rpc/service_create_thread" | "/rest/v1/rpc/service_create_comment"
                if args["p_title"] == "banned" || args["p_body"] == "banned" =>
            {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(
                        json!({"code": "P0001", "message": "forum user is banned", "hint": "forum.bans row 7"}),
                    ),
                )
                    .into_response();
            }
            "/rest/v1/rpc/service_create_thread" => json!("T-NEW"),
            "/rest/v1/rpc/service_create_comment" => json!("C-NEW"),
            "/rest/v1/rpc/is_staff" => json!(false),
            "/rest/v1/settings" => json!([{"max_thread_listings": 2}]),
            "/rest/v1/thread_listings" => json!([{"space_id": SPACE}]),
            "/rest/v1/rpc/service_set_thread_listings"
            | "/rest/v1/rpc/service_unlist_thread"
            | "/rest/v1/rpc/service_relist_thread" => json!(null),
            _ => return StatusCode::NOT_FOUND.into_response(),
        };
        Json(body).into_response()
    }

    /// The forum and member lookups over one loopback PostgREST that records
    /// every call it is sent.
    async fn upstream() -> (AppState, Calls) {
        let calls = Calls::default();
        let log = calls.clone();
        let app = Router::new().fallback(
            move |uri: axum::http::Uri, Query(q): Query<HashMap<String, String>>, body: String| {
                let log = log.clone();
                async move {
                    let args = if body.is_empty() {
                        json!(q)
                    } else {
                        serde_json::from_str(&body).unwrap()
                    };
                    log.lock()
                        .unwrap()
                        .push((uri.path().to_string(), args.clone()));
                    upstream_answer(uri.path(), &args)
                }
            },
        );
        let config = jedi::supabase::SupabaseConfig {
            url: serve(app).await,
            service_role_key: Some("service".into()),
        };
        let state = AppState {
            forum: ForumService::from_config(&config),
            members: crate::members::MemberService::from_config(&config),
            jwt: Some(role_gotrue().await),
            verifier: Some(verifier()),
            ..AppState::default()
        };
        (state, calls)
    }

    async fn upstream_with_cache() -> (AppState, Calls) {
        let (mut state, calls) = upstream().await;
        state.kv = Some(jedi::state::kv::KvCache::new(
            jedi::state::kv::KvCacheConfig {
                l2_enabled: false,
                ..jedi::state::kv::KvCacheConfig::from_env()
            },
            None,
        ));
        (state, calls)
    }

    #[tokio::test]
    async fn a_second_look_at_a_feed_asks_the_database_nothing() {
        let (state, calls) = upstream_with_cache().await;
        let app = router(Arc::new(state));
        let mut pages = vec![];
        for _ in 0..2 {
            let response = app
                .clone()
                .oneshot(request("GET", "/forum/", "", None))
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::OK);
            assert_eq!(
                response.headers()[header::CACHE_CONTROL],
                "public, max-age=15"
            );
            let body = axum::body::to_bytes(response.into_body(), usize::MAX)
                .await
                .unwrap();
            pages.push((calls.lock().unwrap().len(), body));
        }
        assert!(pages[0].0 > 0);
        assert_eq!(pages[0].0, pages[1].0, "{:?}", calls.lock().unwrap());
        assert_eq!(pages[0].1, pages[1].1);

        // Another sort is another feed; the rest is held.
        let before = calls.lock().unwrap().len();
        app.clone()
            .oneshot(request("GET", "/forum/?sort=new", "", None))
            .await
            .unwrap();
        assert_eq!(calls.lock().unwrap().len(), before + 1);

        // A later page is not.
        for _ in 0..2 {
            let before = calls_to(&calls, "/rest/v1/rpc/service_fetch_feed").len();
            app.clone()
                .oneshot(request(
                    "GET",
                    "/forum/?sort=new&cursor=2025-01-01T00%3A00%3A00%2B00%3A00%7C00000000-0000-4000-8000-000000000001",
                    "",
                    None,
                ))
                .await
                .unwrap();
            let after = calls_to(&calls, "/rest/v1/rpc/service_fetch_feed").len();
            assert_eq!(after, before + 1);
        }
    }

    #[tokio::test]
    async fn a_write_that_took_drops_the_feeds_and_one_refused_does_not() {
        let (state, calls) = upstream_with_cache().await;
        let app = router(Arc::new(state));
        let feeds = || calls_to(&calls, "/rest/v1/rpc/service_fetch_feed").len();
        let look = || {
            let app = app.clone();
            async move {
                app.oneshot(request("GET", "/forum/", "", None))
                    .await
                    .unwrap();
            }
        };
        let comment = |token: Option<String>| {
            let app = app.clone();
            async move {
                app.oneshot(request(
                    "POST",
                    "/api/v1/forum/t/welcome/comments",
                    r#"{"body":"hello"}"#,
                    token.as_deref(),
                ))
                .await
                .unwrap()
                .status()
            }
        };
        look().await;
        assert_eq!(comment(None).await, StatusCode::UNAUTHORIZED);
        app.clone()
            .oneshot(request(
                "POST",
                "/api/v1/forum/preview",
                r#"{"body":"x"}"#,
                Some(&token()),
            ))
            .await
            .unwrap();
        look().await;
        assert_eq!(feeds(), 1, "nothing was written");

        assert_eq!(comment(Some(token())).await, StatusCode::CREATED);
        look().await;
        assert_eq!(feeds(), 2);
    }

    #[tokio::test]
    async fn a_feed_names_the_spaces_something_last_happened_in() {
        let (state, calls) = upstream().await;
        let (status, _, html) = fetch(state, "/forum/").await;
        assert_eq!(status, StatusCode::OK);
        assert!(html.contains(r#"href="/forum/t/R1/busy">Busy &lt;now&gt;</a>"#));
        assert!(html.contains(r#"datetime="2025-01-05T00:00:00+00:00""#));
        let asked = calls_to(&calls, "/rest/v1/threads");
        assert_eq!(asked[0]["order"], "last_activity_at.desc.nullslast");
        assert!(!asked[0]["select"].as_str().unwrap().contains("body"));
    }

    const NEW: &str = "01a20e661d8f523d62bd13234c2295e0";
    const MADE: &str = "01a20e661d8f523d62bd13234c2295e1";
    const EDITED: &str = "01a20e661d8f523d62bd13234c2295e5";
    const BURIED: &str = "01a20e661d8f523d62bd13234c2295e2";

    fn article(id: &str) -> serde_json::Value {
        json!({"id": id, "poster": "h0lybyte", "space": "tech", "also_in": [],
               "title": "A story", "thread_type": "discussion", "locale": "en",
               "body": "Words.\n\n[Read it](https://cityvote.com/stories/a/)",
               "tags": ["cityvote", "economy"]})
    }

    async fn listing(answer: Response, posters: &'static [&'static str]) -> (AppState, Calls) {
        let answer = Arc::new(std::sync::Mutex::new(Some(answer)));
        let (mut state, calls) = upstream().await;
        let log = calls.clone();
        let site = Router::new()
            .route(
                "/forum.json",
                get(move || {
                    log.lock().unwrap().push(("list".into(), json!(null)));
                    let answer = answer.lock().unwrap().take();
                    async move { answer.unwrap_or_else(|| StatusCode::GONE.into_response()) }
                }),
            )
            .route(
                "/elsewhere.json",
                get(|| async { Json(json!({"threads": []})) }),
            );
        let cityvote = crate::publish::Site {
            posters,
            ..crate::publish::SITES[0]
        };
        let list = format!("{}/forum.json", serve(site).await);
        state.feeds = crate::publish::Feeds::new([(cityvote, list)]);
        (state, calls)
    }

    async fn sync(state: AppState) -> (StatusCode, serde_json::Value) {
        let req = Request::post("/internal/articles/sync")
            .body(Body::empty())
            .unwrap();
        let (status, _, body) = send(state, req).await;
        let body = json_of(&body);
        let site = body["sites"]["cityvote"].clone();
        (status, if site.is_null() { body } else { site })
    }

    const PUBLISH: &str = "/rest/v1/rpc/service_publish_thread";

    #[tokio::test]
    async fn a_missing_article_thread_is_made_and_the_rest_are_left() {
        let mut theirs = article("01a20e661d8f523d62bd13234c2295e3");
        theirs["title"] = json!("Not theirs");
        let mut closed = article("01a20e661d8f523d62bd13234c2295e4");
        closed["space"] = json!("lounge");
        let list = json!({"threads": [
            article(NEW), article(NEW), article(MADE), article(BURIED), theirs, closed,
        ]});
        let (state, calls) = listing(Json(list).into_response(), &["h0lybyte"]).await;
        let (status, report) = sync(state).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            report,
            json!({"posted": [NEW], "there": 1, "hidden": [BURIED], "left": 0, "fresh": true,
                   "state": "ok", "refused": [
                {"id": NEW, "why": "listed twice"},
                {"id": "01a20e661d8f523d62bd13234c2295e3", "why": "that id is not this author's"},
                {"id": "01a20e661d8f523d62bd13234c2295e4", "why": "the space lounge is not open"},
            ]})
        );
        let made = calls_to(&calls, PUBLISH);
        assert_eq!(made.len(), 2);
        assert_eq!(made[0]["p_id"], NEW);
        assert_eq!(made[0]["p_author_id"], ALICE);
        assert_eq!(made[0]["p_space_id"], TECH);
        assert_eq!(made[0]["p_tag_ids"], json!([7]));
        let tags = calls_to(&calls, "/rest/v1/rpc/service_resolve_or_create_tag_slugs");
        assert_eq!(tags[0]["p_slugs"], json!(["tech", "cityvote", "economy"]));
    }

    #[tokio::test]
    async fn a_poster_without_an_account_posts_nothing() {
        let mut t = article(NEW);
        t["poster"] = json!("nobody");
        let list = json!({"threads": [t]});
        let (state, calls) = listing(Json(list).into_response(), &["h0lybyte", "nobody"]).await;
        let (_, report) = sync(state).await;
        assert_eq!(report["refused"][0]["id"], NEW);
        assert!(calls_to(&calls, PUBLISH).is_empty());
    }

    #[tokio::test]
    async fn a_list_that_cannot_be_trusted_makes_nothing() {
        let many: Vec<_> = (0..501).map(|i| article(&format!("{i:032x}"))).collect();
        for answer in [
            (StatusCode::INTERNAL_SERVER_ERROR, "no").into_response(),
            (StatusCode::FOUND, [(header::LOCATION, "/elsewhere.json")]).into_response(),
            "<html>".into_response(),
            Json(json!({"threads": many})).into_response(),
            format!("{}{}", " ".repeat(600 * 1024), json!({"threads": []})).into_response(),
        ] {
            let (state, calls) = listing(answer, &["h0lybyte"]).await;
            let (_, report) = sync(state).await;
            assert_eq!(report, json!({"state": "failed"}));
            assert_eq!(calls.lock().unwrap().len(), 1, "only the list is read");
        }
    }

    #[tokio::test]
    async fn only_five_are_made_in_a_run_and_asking_again_makes_none() {
        let many: Vec<_> = (0..8).map(|i| article(&format!("{i:032x}"))).collect();
        let (state, calls) = listing(
            Json(json!({"threads": many})).into_response(),
            &["h0lybyte"],
        )
        .await;
        let state = Arc::new(state);
        for fresh in [true, false] {
            let req = Request::post("/internal/articles/sync")
                .body(Body::empty())
                .unwrap();
            let res = router(state.clone()).oneshot(req).await.unwrap();
            let bytes = res.into_body().collect().await.unwrap().to_bytes();
            let report: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
            let report = &report["sites"]["cityvote"];
            assert_eq!(report["posted"].as_array().unwrap().len(), 5);
            assert_eq!(report["left"], 3);
            assert_eq!(report["fresh"], fresh);
        }
        assert_eq!(calls_to(&calls, PUBLISH).len(), 5);
    }

    #[tokio::test]
    async fn a_bad_entry_does_not_hold_back_the_rest() {
        let list = json!({"threads": [{"id": MADE}, 7, article(NEW)]});
        let (state, _) = listing(Json(list).into_response(), &["h0lybyte"]).await;
        let (_, report) = sync(state).await;
        assert_eq!(report["posted"], json!([NEW]));
        assert_eq!(report["refused"].as_array().unwrap().len(), 2);
    }

    #[tokio::test]
    async fn a_run_its_caller_leaves_is_still_waited_out() {
        let list = json!({"threads": [article(NEW)]});
        let (state, calls) = listing(Json(list).into_response(), &["h0lybyte"]).await;
        let (forum, members) = (
            state.forum.as_ref().unwrap(),
            state.members.as_ref().unwrap(),
        );
        let feeds = state.feeds.as_ref().unwrap();
        // Polled once and dropped. A timeout of zero can wait for a timer tick, in which the run may end.
        let left = futures_util::FutureExt::now_or_never(feeds.sync(forum, members));
        assert!(left.is_none());
        assert_eq!(
            feeds.sync(forum, members).await,
            [("cityvote", Err(crate::publish::SyncError::Failed))]
        );
        assert!(calls_to(&calls, PUBLISH).is_empty());
    }

    #[tokio::test]
    async fn a_day_has_a_limit() {
        let many: Vec<_> = (0..3).map(|i| article(&format!("{i:032x}"))).collect();
        let (state, calls) = listing(
            Json(json!({"threads": many})).into_response(),
            &["h0lybyte"],
        )
        .await;
        state.feeds.as_ref().unwrap().already_made(18).await;
        let (_, report) = sync(state).await;
        assert_eq!(report["posted"].as_array().unwrap().len(), 2);
        assert_eq!(report["left"], 1);
        assert_eq!(calls_to(&calls, PUBLISH).len(), 2);
    }

    #[tokio::test]
    async fn a_failed_run_is_remembered() {
        let (state, calls) = listing(
            (StatusCode::INTERNAL_SERVER_ERROR, "no").into_response(),
            &["h0lybyte"],
        )
        .await;
        let state = Arc::new(state);
        let (forum, members) = (
            state.forum.as_ref().unwrap(),
            state.members.as_ref().unwrap(),
        );
        let feeds = state.feeds.as_ref().unwrap();
        for _ in 0..2 {
            assert_eq!(
                feeds.sync(forum, members).await,
                [("cityvote", Err(crate::publish::SyncError::Failed))]
            );
        }
        assert_eq!(calls_to(&calls, "list").len(), 1);
    }

    #[tokio::test]
    async fn callers_at_once_make_one_run() {
        let list = json!({"threads": [article(NEW)]});
        let (state, calls) = listing(Json(list).into_response(), &["h0lybyte"]).await;
        let (forum, members) = (
            state.forum.as_ref().unwrap(),
            state.members.as_ref().unwrap(),
        );
        let feeds = state.feeds.as_ref().unwrap();
        let (a, b) = tokio::join!(feeds.sync(forum, members), feeds.sync(forum, members));
        assert_eq!(a[0].1.as_ref().unwrap().posted, [NEW]);
        assert_eq!(b, [("cityvote", Err(crate::publish::SyncError::Busy))]);
        assert_eq!(calls_to(&calls, PUBLISH).len(), 1);
    }

    #[tokio::test]
    async fn a_head_says_only_whether_the_thread_can_be_read() {
        for (uri, want) in [
            ("/api/v1/forum/t/welcome", StatusCode::OK),
            ("/api/v1/forum/t/nope", StatusCode::NOT_FOUND),
            ("/api/v1/forum/t/soon", StatusCode::NOT_FOUND),
            ("/api/v1/forum/t/closed", StatusCode::NOT_FOUND),
        ] {
            let (state, calls) = upstream().await;
            let (status, headers, body) =
                send(state, Request::head(uri).body(Body::empty()).unwrap()).await;
            assert_eq!(status, want, "{uri}");
            assert_eq!(headers[header::CACHE_CONTROL], "public, max-age=30");
            assert!(body.is_empty());
            assert!(calls_to(&calls, "/rest/v1/comments").is_empty());
        }
    }

    #[tokio::test]
    async fn a_site_that_hangs_holds_up_no_other() {
        let (mut state, _) = upstream().await;
        let good = Router::new().route(
            "/",
            get(|| async { Json(json!({"threads": [article(NEW)]})) }),
        );
        let hung = Router::new().route("/", get(std::future::pending::<()>));
        let site = |name| crate::publish::Site {
            name,
            tag: name,
            articles: "https://elsewhere.example/a/",
            ..crate::publish::SITES[0]
        };
        state.feeds = crate::publish::Feeds::new([
            (site("hung"), serve(hung).await),
            (crate::publish::SITES[0], serve(good).await),
            (site("gone"), "http://127.0.0.1:1".into()),
        ]);
        let req = Request::post("/internal/articles/sync")
            .body(Body::empty())
            .unwrap();
        let (status, _, body) = send(state, req).await;
        let body = json_of(&body);
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["sites"]["cityvote"]["posted"], json!([NEW]));
        assert_eq!(body["sites"]["hung"], json!({"state": "failed"}));
        assert_eq!(body["sites"]["gone"], json!({"state": "failed"}));
    }

    #[tokio::test]
    async fn another_sites_thread_is_not_taken_for_its_own() {
        let serves = |list: serde_json::Value| {
            serve(Router::new().route("/", get(move || async move { Json(list) })))
        };
        let (mut state, _) = upstream().await;
        let taken = crate::publish::Site {
            name: "taken",
            articles: "https://taken.example/a/",
            tag: "taken",
            ..crate::publish::SITES[0]
        };
        let mut mixed = article(NEW);
        mixed["tags"] = json!(["cityvote", "taken"]);
        let list = json!({"threads": [article(MADE), article(EDITED), mixed]});
        state.feeds = crate::publish::Feeds::new([
            (crate::publish::SITES[0], serves(list).await),
            (taken, serves(json!({"threads": []})).await),
        ]);
        let (_, body) = sync(state).await;
        assert_eq!(
            body["refused"],
            json!([{"id": NEW, "why": "it has another site's tag"},
                   {"id": MADE, "why": "its id is another site's thread"}])
        );
        assert_eq!(body["there"], 1);
    }

    #[tokio::test]
    async fn the_sync_takes_no_get_and_needs_its_services() {
        let (status, _, _) = fetch(AppState::default(), "/internal/articles/sync").await;
        assert_eq!(status, StatusCode::METHOD_NOT_ALLOWED);
        let (status, _) = sync(AppState::default()).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    }

    fn calls_to(calls: &Calls, path: &str) -> Vec<serde_json::Value> {
        calls
            .lock()
            .unwrap()
            .iter()
            .filter(|(p, _)| p == path)
            .map(|(_, args)| args.clone())
            .collect()
    }

    fn unreachable() -> AppState {
        AppState {
            forum: ForumService::from_config(&jedi::supabase::SupabaseConfig {
                url: "http://127.0.0.1:1".into(),
                service_role_key: Some("service".into()),
            }),
            jwt: None,
            ..AppState::default()
        }
    }

    #[tokio::test]
    async fn the_feed_api_maps_its_params_onto_the_feed_query() {
        let (state, calls) = upstream().await;
        let (status, _, _) = fetch(
            state,
            "/api/v1/forum/feed?space=support&tag=rust&sort=top&limit=500&cursor=7%7CT9",
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            calls_to(&calls, "/rest/v1/rpc/service_fetch_feed"),
            [
                json!({"p_space_id": SPACE, "p_tag_id": 1, "p_thread_type": null,
                    "p_sort": "top", "p_cursor": "7|T9", "p_limit": 25,
                    "p_include_nsfw": false})
            ]
        );

        let (state, calls) = upstream().await;
        fetch(
            state,
            "/api/v1/forum/feed?cursor=2026-05-04T22%3A48%3A19.736497+00%3A00%7CT9",
        )
        .await;
        assert_eq!(
            calls_to(&calls, "/rest/v1/rpc/service_fetch_feed")[0]["p_cursor"],
            "2026-05-04T22:48:19.736497+00:00|T9"
        );

        let (state, calls) = upstream().await;
        fetch(
            state,
            &format!("/api/v1/forum/feed?space_id={SPACE}&space=nope&sort=random&limit=0"),
        )
        .await;
        let sent = &calls_to(&calls, "/rest/v1/rpc/service_fetch_feed")[0];
        assert_eq!(sent["p_space_id"], SPACE);
        assert_eq!(sent["p_tag_id"], serde_json::Value::Null);
        assert_eq!(sent["p_sort"], "hot");
        assert_eq!(sent["p_limit"], 1);
        assert_eq!(sent["p_cursor"], serde_json::Value::Null);
        assert!(
            calls_to(&calls, "/rest/v1/spaces")
                .iter()
                .all(|q| q.get("slug").is_none())
        );

        let (state, calls) = upstream().await;
        fetch(state, "/api/v1/forum/feed?space=&tag=&cursor=").await;
        let sent = &calls_to(&calls, "/rest/v1/rpc/service_fetch_feed")[0];
        assert_eq!(sent["p_space_id"], serde_json::Value::Null);
        assert_eq!(sent["p_limit"], 25);
        assert_eq!(sent["p_cursor"], serde_json::Value::Null);
    }

    #[tokio::test]
    async fn the_feed_api_answers_threads_and_a_cursor() {
        let (state, _) = upstream().await;
        let (status, headers, body) = fetch(state, "/api/v1/forum/feed?sort=new&limit=2").await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(headers[header::CACHE_CONTROL], "public, max-age=30");
        let body = json_of(&body);
        assert_eq!(body["next"], "2025-01-02T00:00:00+00:00|T2");
        assert_eq!(
            body["threads"][0],
            json!({"id": "T1", "slug": null, "title": "Thread 1", "excerpt": "Hello all #rust",
                   "thread_type": "discussion",
                   "space": {"id": SPACE, "slug": "support", "name": "Support"},
                   "author": {"id": ALICE, "username": "alice",
                              "avatar": "https://cdn/alice.png"},
                   "created_at": "2025-01-01T00:00:00+00:00", "last_activity_at": null,
                   "comment_count": 1, "score": 3, "pinned": false, "listed": false,
                   "tags": [{"id": 1, "slug": "rust", "name": "Rust"}]})
        );

        let (state, _) = upstream().await;
        let (_, _, body) = fetch(state, "/api/v1/forum/feed?sort=new").await;
        let body = json_of(&body);
        assert_eq!(body["threads"].as_array().unwrap().len(), 2);
        assert_eq!(body["next"], serde_json::Value::Null);

        let (state, _) = upstream().await;
        let (_, _, body) = fetch(state, "/api/v1/forum/feed?limit=2").await;
        assert_eq!(json_of(&body)["next"], serde_json::Value::Null);
    }

    #[tokio::test]
    async fn the_feed_api_filters_by_thread_type() {
        let (state, calls) = upstream().await;
        fetch(state, "/api/v1/forum/feed?space=support&type=Announcement").await;
        let sent = &calls_to(&calls, "/rest/v1/rpc/service_fetch_feed")[0];
        assert_eq!(sent["p_thread_type"], "announcement");

        let (state, calls) = upstream().await;
        let (status, _, _) = fetch(state, "/api/v1/forum/feed?type=news").await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert!(calls_to(&calls, "/rest/v1/rpc/service_fetch_feed").is_empty());
    }

    /// Postgres filters these already; the forum filters them again, so a
    /// query that regresses does not publish a draft.
    #[tokio::test]
    async fn rows_the_database_should_not_have_sent_are_dropped() {
        let (state, _) = upstream().await;
        let (status, _, body) = fetch(state, "/api/v1/forum/feed?type=poll&sort=new&limit=2").await;
        assert_eq!(status, StatusCode::OK);
        let body = json_of(&body);
        assert_eq!(body["threads"], json!([]));
        assert!(
            body["next"].is_string(),
            "paging continues past dropped rows"
        );

        for slug in ["soon", "closed"] {
            let (state, _) = upstream().await;
            let (status, _, _) = fetch(state, &format!("/api/v1/forum/t/{slug}")).await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{slug}");
            let (state, _) = upstream().await;
            let (status, _, _) = fetch(state, &format!("/forum/t/{slug}")).await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{slug} page");
        }
    }

    #[tokio::test]
    async fn spaces_that_expire_together_are_fetched_once() {
        let (state, calls) = upstream().await;
        let svc = state.forum.as_ref().unwrap();
        let lists = futures_util::future::join_all((0..8).map(|_| svc.list_spaces())).await;
        assert!(lists.iter().all(Result::is_ok));
        assert_eq!(calls_to(&calls, "/rest/v1/spaces").len(), 1);
    }

    /// Names that cannot exist are refused before PostgREST is asked.
    #[tokio::test]
    async fn malformed_names_never_reach_postgrest() {
        for uri in [
            "/api/v1/forum/feed?space=Has%20Space",
            "/api/v1/forum/feed?tag=a,b",
            "/api/v1/forum/t/a.b",
            "/api/v1/forum/feed?cursor=now()%7Cx",
        ] {
            let (state, calls) = upstream().await;
            let (status, _, _) = fetch(state, uri).await;
            assert!(status.is_client_error(), "{uri}: {status}");
            assert!(calls.lock().unwrap().is_empty(), "{uri} reached upstream");
        }
    }

    #[tokio::test]
    async fn the_feed_api_refuses_what_it_cannot_find() {
        for (uri, status, error) in [
            (
                "/api/v1/forum/feed?space=nope",
                StatusCode::NOT_FOUND,
                "space not found",
            ),
            (
                "/api/v1/forum/feed?tag=nope",
                StatusCode::NOT_FOUND,
                "tag not found",
            ),
            (
                "/api/v1/forum/feed?space_id=s1",
                StatusCode::BAD_REQUEST,
                "space_id must be a UUID",
            ),
        ] {
            let (state, _) = upstream().await;
            let (got, _, body) = fetch(state, uri).await;
            assert_eq!(got, status, "{uri}");
            assert_eq!(json_of(&body), json!({"error": error}), "{uri}");
        }
    }

    #[tokio::test]
    async fn the_read_api_without_the_service_is_503_and_without_upstream_502() {
        for uri in ["/api/v1/forum/feed", "/api/v1/forum/t/welcome"] {
            let (status, _, body) = fetch(AppState::default(), uri).await;
            assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{uri}");
            assert_eq!(
                json_of(&body),
                json!({"error": "forum service unavailable"})
            );

            let (status, _, body) = fetch(unreachable(), uri).await;
            assert_eq!(status, StatusCode::BAD_GATEWAY, "{uri}");
            assert_eq!(json_of(&body), json!({"error": "upstream error"}));
        }
    }

    #[tokio::test]
    async fn the_thread_api_answers_the_thread_and_its_comments() {
        let (state, _) = upstream().await;
        let (status, headers, body) = fetch(state, "/api/v1/forum/t/welcome").await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(headers[header::CACHE_CONTROL], "public, max-age=30");
        let body = json_of(&body);
        assert_eq!(body["id"], THREAD);
        assert_eq!(body["slug"], "welcome");
        assert_eq!(body["body"], "Hello **all** #rust");
        assert!(
            body["body_html"]
                .as_str()
                .unwrap()
                .contains("<strong>all</strong>")
        );
        assert_eq!(body["excerpt"], "Hello all #rust");
        assert_eq!(body["locked"], false);
        assert_eq!(body["space"]["slug"], "support");
        assert_eq!(body["author"]["username"], "alice");
        assert_eq!(
            body["tags"],
            json!([{"id": 1, "slug": "rust", "name": "Rust"}])
        );
        assert_eq!(
            body["comments"],
            json!([{"id": "C1", "author": {"id": BOB, "username": "deleted-user", "avatar": null},
                    "body": "*first*", "body_html": "<p><em>first</em></p>\n",
                    "created_at": "2025-01-02T00:00:00+00:00", "parent_id": null,
                    "depth": 0, "score": 1}])
        );

        let (state, _) = upstream().await;
        let (status, _, body) = fetch(state, &format!("/api/v1/forum/t/{THREAD}")).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(json_of(&body)["id"], THREAD);

        let (state, _) = upstream().await;
        let (status, _, body) = fetch(state, "/api/v1/forum/t/nope").await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(json_of(&body), json!({"error": "thread not found"}));
    }

    #[tokio::test]
    async fn the_read_api_answers_304_to_its_own_etag() {
        let revalidate = |uri: &str, etag: &str| {
            Request::get(uri)
                .header(header::IF_NONE_MATCH, etag)
                .body(Body::empty())
                .unwrap()
        };
        for uri in ["/api/v1/forum/feed?sort=new", "/api/v1/forum/t/welcome"] {
            let (state, _) = upstream().await;
            let (status, headers, body) = fetch(state, uri).await;
            assert_eq!(status, StatusCode::OK, "{uri}");
            assert_eq!(headers[header::CONTENT_TYPE], "application/json");
            assert!(json_of(&body).is_object());
            let etag = headers[header::ETAG].to_str().unwrap().to_string();

            let (state, _) = upstream().await;
            let (status, headers, body) = send(state, revalidate(uri, &etag)).await;
            assert_eq!(status, StatusCode::NOT_MODIFIED, "{uri}");
            assert_eq!(headers[header::ETAG], etag.as_str());
            assert_eq!(headers[header::CACHE_CONTROL], "public, max-age=30");
            assert!(body.is_empty());

            let (state, _) = upstream().await;
            let weak = format!("\"x\", W/{etag}");
            let (status, _, _) = send(state, revalidate(uri, &weak)).await;
            assert_eq!(status, StatusCode::NOT_MODIFIED, "{uri} weak");
        }

        let (state, _) = upstream().await;
        let (_, headers, _) = fetch(state, "/api/v1/forum/feed?sort=new").await;
        let etag = headers[header::ETAG].to_str().unwrap().to_string();
        let (state, _) = upstream().await;
        let (status, headers, body) = send(
            state,
            revalidate("/api/v1/forum/feed?sort=new&limit=1", &etag),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_ne!(headers[header::ETAG], etag.as_str());
        assert_eq!(json_of(&body)["threads"].as_array().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn a_page_answers_304_to_its_own_etag() {
        let thread = format!("/forum/t/{THREAD}/welcome");
        for (uri, cache) in [
            ("/forum/", Some(FEED_CACHE_CONTROL)),
            (thread.as_str(), None),
        ] {
            let (state, _) = upstream().await;
            let (status, headers, html) = fetch(state, uri).await;
            assert_eq!(status, StatusCode::OK, "{uri}");
            assert!(html.contains("data-key="), "{uri}");
            let etag = headers[header::ETAG].to_str().unwrap().to_string();

            let (state, _) = upstream().await;
            let req = Request::get(uri)
                .header(header::IF_NONE_MATCH, &etag)
                .body(Body::empty())
                .unwrap();
            let (status, headers, body) = send(state, req).await;
            assert_eq!(status, StatusCode::NOT_MODIFIED, "{uri}");
            assert_eq!(headers[header::ETAG], etag.as_str());
            assert_eq!(
                headers
                    .get(header::CACHE_CONTROL)
                    .map(|v| v.to_str().unwrap()),
                cache,
                "{uri}"
            );
            assert!(body.is_empty());
        }
    }

    #[tokio::test]
    async fn the_thread_api_withholds_exactly_what_the_page_does() {
        let (state, calls) = upstream().await;
        let (_, _, html) = fetch(state, &format!("/forum/t/{THREAD}/welcome")).await;
        let page_query = calls_to(&calls, "/rest/v1/comments");

        let (state, calls) = upstream().await;
        let (_, _, body) = fetch(state, "/api/v1/forum/t/welcome").await;
        assert_eq!(calls_to(&calls, "/rest/v1/comments"), page_query);

        assert!(html.contains(r#"data-comment-id="C1""#));
        assert!(!html.contains("C2") && !html.contains("removed spam"));
        assert!(!body.contains("C2") && !body.contains("removed spam"));
        assert_eq!(json_of(&body)["comments"].as_array().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn a_thread_lives_at_its_id_and_slug() {
        let path = format!("/forum/t/{THREAD}/welcome");
        for from in [
            "/forum/t/welcome".to_string(),
            format!("/forum/t/{THREAD}"),
            format!("/forum/t/{THREAD}/renamed"),
        ] {
            let (state, _) = upstream().await;
            let (status, headers, _) = fetch(state, &from).await;
            assert_eq!(status, StatusCode::PERMANENT_REDIRECT, "{from}");
            assert_eq!(headers[header::LOCATION], path.as_str(), "{from}");
        }

        let (state, _) = upstream().await;
        let (status, _, html) = fetch(state, &path).await;
        assert_eq!(status, StatusCode::OK);
        assert!(html.contains(&format!(r#"href="https://kbve.com{path}""#)));
        assert!(html.contains(r#"data-hashtag="rust""#), "{html}");

        let (state, _) = upstream().await;
        let (status, _, _) = fetch(state, "/forum/t/welcome/welcome").await;
        assert_eq!(status, StatusCode::NOT_FOUND);
    }

    const SERVICE_WRITES: &[(&str, &str)] = &[
        (
            "/api/v1/forum/service/threads",
            r#"{"user_id":"00000000-0000-4000-8000-00000000000a","space_id":"00000000-0000-4000-8000-000000000051","title":"Hello","body":"hello #rust"}"#,
        ),
        (
            "/api/v1/forum/service/t/welcome/comments",
            r#"{"user_id":"00000000-0000-4000-8000-00000000000a","body":"hi"}"#,
        ),
    ];

    #[tokio::test]
    async fn service_writes_need_a_service_role_bearer() {
        for (uri, body) in SERVICE_WRITES {
            let (state, calls) = upstream().await;
            let (status, _, resp) = send(state, request("POST", uri, body, None)).await;
            assert_eq!(status, StatusCode::UNAUTHORIZED, "{uri}");
            assert_eq!(
                json_of(&resp),
                json!({"error": "Missing Authorization header"})
            );

            let mut cookie_only = request("POST", uri, body, None);
            cookie_only.headers_mut().insert(
                header::COOKIE,
                HeaderValue::from_str(&format!("sb-access-token={}", service_token())).unwrap(),
            );
            let (state, _) = upstream().await;
            let (status, _, resp) = send(state, cookie_only).await;
            assert_eq!(status, StatusCode::UNAUTHORIZED, "{uri}");
            assert_eq!(
                json_of(&resp),
                json!({"error": "Missing Authorization header"})
            );

            let mut basic = request("POST", uri, body, None);
            basic
                .headers_mut()
                .insert(header::AUTHORIZATION, HeaderValue::from_static("Basic x"));
            let (state, _) = upstream().await;
            let (status, _, resp) = send(state, basic).await;
            assert_eq!(status, StatusCode::UNAUTHORIZED, "{uri}");
            assert_eq!(json_of(&resp), json!({"error": "Invalid bearer token"}));

            let (state, _) = upstream().await;
            let member = token_as(ALICE, "authenticated");
            let (status, _, resp) = send(state, request("POST", uri, body, Some(&member))).await;
            assert_eq!(status, StatusCode::FORBIDDEN, "{uri}");
            assert_eq!(json_of(&resp), json!({"error": "service_role required"}));

            let (status, _, resp) = send(
                AppState::default(),
                request("POST", uri, body, Some(&service_token())),
            )
            .await;
            assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{uri}");
            assert_eq!(json_of(&resp), json!({"error": "Auth service unavailable"}));

            let state = AppState {
                verifier: Some(verifier()),
                ..AppState::default()
            };
            let (status, _, resp) =
                send(state, request("POST", uri, body, Some(&service_token()))).await;
            assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{uri}");
            assert_eq!(
                json_of(&resp),
                json!({"error": "Forum service unavailable"})
            );

            assert!(
                calls
                    .lock()
                    .unwrap()
                    .iter()
                    .all(|(p, _)| !p.contains("create")),
                "{uri}"
            );
        }
    }

    #[tokio::test]
    async fn the_service_role_key_passes_though_gotrue_refuses_it() {
        let app = Router::new().route(
            "/auth/v1/user",
            get(|| async {
                (
                    StatusCode::FORBIDDEN,
                    Json(json!({"code": 403, "error_code": "bad_jwt",
                                "msg": "invalid claim: missing sub claim"})),
                )
            }),
        );
        let gotrue = JwtCache::new(serve(app).await, "anon".into());
        assert!(gotrue.verify_and_cache(&service_token()).await.is_err());
        for (uri, body) in SERVICE_WRITES {
            let state = AppState {
                jwt: Some(gotrue.clone()),
                verifier: Some(verifier()),
                ..AppState::default()
            };
            let (status, _, resp) =
                send(state, request("POST", uri, body, Some(&service_token()))).await;
            assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{uri}");
            assert_eq!(
                json_of(&resp),
                json!({"error": "Forum service unavailable"})
            );

            let state = AppState {
                verifier: Some(verifier()),
                ..AppState::default()
            };
            let member = token_as(ALICE, "authenticated");
            let (status, _, resp) = send(state, request("POST", uri, body, Some(&member))).await;
            assert_eq!(status, StatusCode::FORBIDDEN, "{uri}");
            assert_eq!(json_of(&resp), json!({"error": "service_role required"}));
        }
    }

    #[tokio::test]
    async fn a_forged_or_expired_service_key_is_401() {
        let forged = mint(
            b"not-the-secret",
            json!({"role": "service_role", "exp": 4_102_444_800_i64}),
        );
        let expired = mint(
            SECRET,
            json!({"role": "service_role", "exp": 1_000_000_000_i64}),
        );
        for (uri, body) in SERVICE_WRITES {
            for token in [&forged, &expired] {
                let (state, calls) = upstream().await;
                let (status, _, resp) = send(state, request("POST", uri, body, Some(token))).await;
                assert_eq!(status, StatusCode::UNAUTHORIZED, "{uri}");
                assert_eq!(json_of(&resp), json!({"error": "Invalid or expired token"}));
                assert!(calls.lock().unwrap().is_empty(), "{uri}");
            }
        }
    }

    #[tokio::test]
    async fn service_writes_validate_before_auth() {
        for (uri, body) in [
            (
                SERVICE_WRITES[0].0,
                json!({"user_id": "u1", "space_id": "support", "title": "t", "body": "b"}),
            ),
            (
                SERVICE_WRITES[1].0,
                json!({"user_id": " nope ", "body": "b"}),
            ),
        ] {
            let (status, _, resp) = send(
                AppState::default(),
                request("POST", uri, &body.to_string(), None),
            )
            .await;
            assert_eq!(status, StatusCode::BAD_REQUEST, "{uri}");
            let resp = json_of(&resp);
            assert_eq!(resp["error"], "invalid payload");
            assert!(
                resp["fields"]
                    .as_array()
                    .unwrap()
                    .contains(&json!("user_id: not a valid UUID")),
                "{uri}"
            );
        }

        for (uri, _) in SERVICE_WRITES {
            let (status, _, _) = send(
                AppState::default(),
                request("POST", uri, r#"{"nope":1}"#, None),
            )
            .await;
            assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{uri}");
            let (status, _, _) = send(AppState::default(), request("POST", uri, "{", None)).await;
            assert_eq!(status, StatusCode::BAD_REQUEST, "{uri}");
        }
    }

    #[tokio::test]
    async fn a_service_thread_is_tagged_and_created_as_the_web_one_is() {
        let (state, calls) = upstream().await;
        let (uri, body) = SERVICE_WRITES[0];
        let (status, _, resp) =
            send(state, request("POST", uri, body, Some(&service_token()))).await;
        assert_eq!(status, StatusCode::CREATED);
        assert_eq!(
            json_of(&resp),
            json!({"thread_id": "T-NEW", "url": "/forum/t/T-NEW"})
        );
        assert!(calls_to(&calls, "/rest/v1/rpc/service_resolve_or_create_tag_slugs").is_empty());
        let service_sent = calls_to(&calls, "/rest/v1/rpc/service_create_thread");
        assert_eq!(service_sent[0]["p_author_id"], ALICE);
        assert_eq!(service_sent[0]["p_space_id"], SPACE);
        assert_eq!(service_sent[0]["p_tag_ids"], json!([]));
        assert_eq!(service_sent[0]["p_tag_slugs"], json!(["support", "rust"]));
        assert_eq!(service_sent[0]["p_thread_type"], "discussion");

        let (state, calls) = upstream().await;
        let (status, _, resp) = send(
            state,
            request(
                "POST",
                "/api/v1/forum/threads",
                r#"{"space_slug":"support","title":"Hello","body":"hello #rust"}"#,
                Some(&token()),
            ),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED);
        assert_eq!(
            json_of(&resp),
            json!({"thread_id": "T-NEW", "url": "/forum/t/T-NEW"})
        );
        let web_sent = calls_to(&calls, "/rest/v1/rpc/service_create_thread");
        let mut expected = service_sent[0].clone();
        expected["p_author_id"] = json!("u1");
        assert_eq!(web_sent, [expected]);
    }

    #[tokio::test]
    async fn a_thread_is_listed_in_other_spaces_when_it_is_made() {
        const OTHER: &str = "00000000-0000-4000-8000-000000000052";
        let (state, calls) = upstream().await;
        let body = json!({"user_id": ALICE, "space_id": SPACE, "title": "Hello",
                          "body": "hi", "also_in": [OTHER]});
        let (status, _, _) = send(
            state,
            request(
                "POST",
                SERVICE_WRITES[0].0,
                &body.to_string(),
                Some(&service_token()),
            ),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED);
        let sent = calls_to(&calls, "/rest/v1/rpc/service_create_thread");
        assert_eq!(sent[0]["p_also_space_ids"], json!([OTHER]));

        let (state, calls) = upstream().await;
        let (status, _, resp) = send(
            state,
            request(
                "POST",
                "/api/v1/forum/threads",
                r#"{"space_slug":"support","title":"Hello","body":"hi","also_in":["Support"]}"#,
                Some(&token()),
            ),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert!(
            json_of(&resp)["fields"][0]
                .as_str()
                .unwrap()
                .starts_with("also_in")
        );
        assert!(calls_to(&calls, "/rest/v1/rpc/service_create_thread").is_empty());
    }

    #[tokio::test]
    async fn an_author_sets_where_a_thread_is_listed_after_posting() {
        const OTHER: &str = "00000000-0000-4000-8000-000000000052";
        let uri = format!("/api/v1/forum/t/{THREAD}/listings");
        let (state, calls) = upstream().await;
        let (status, _, resp) = send(
            state,
            request(
                "PUT",
                &uri,
                &json!({"spaces": [OTHER]}).to_string(),
                Some(&token()),
            ),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            calls_to(&calls, "/rest/v1/rpc/service_set_thread_listings"),
            [json!({"p_actor_id": "u1", "p_thread_id": THREAD, "p_space_ids": [OTHER]})]
        );
        assert_eq!(json_of(&resp)["listed_in"][0]["slug"], "support");

        let (state, calls) = upstream().await;
        let (status, _, _) = send(
            state,
            request("PUT", &uri, r#"{"spaces":["support"]}"#, Some(&token())),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "its own home");
        assert!(calls_to(&calls, "/rest/v1/rpc/service_set_thread_listings").is_empty());

        let (status, _, _) = send(
            AppState::default(),
            request("PUT", &uri, r#"{"spaces":[]}"#, None),
        )
        .await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn a_listing_is_taken_out_and_put_back_by_space() {
        for (action, rpc) in [
            ("unlist", "/rest/v1/rpc/service_unlist_thread"),
            ("relist", "/rest/v1/rpc/service_relist_thread"),
        ] {
            let (state, calls) = upstream().await;
            let (status, _, _) = send(
                state,
                request(
                    "POST",
                    &format!("/api/v1/forum/t/{THREAD}/listings/support/{action}"),
                    r#"{"reason":"  off topic  "}"#,
                    Some(&token()),
                ),
            )
            .await;
            assert_eq!(status, StatusCode::OK, "{action}");
            assert_eq!(
                calls_to(&calls, rpc),
                [json!({"p_moderator_id": "u1", "p_thread_id": THREAD,
                        "p_space_id": SPACE, "p_reason": "off topic"})]
            );
        }
    }

    #[tokio::test]
    async fn the_spaces_list_carries_the_listing_cap() {
        let (state, _) = upstream().await;
        let (status, _, body) = fetch(state, "/api/v1/forum/spaces").await;
        assert_eq!(status, StatusCode::OK);
        let body = json_of(&body);
        assert_eq!(body["max_thread_listings"], 2);
        assert_eq!(body["spaces"][0]["post_policy"], "open");
    }

    #[tokio::test]
    async fn a_service_thread_carries_its_type_tags_and_locale_through() {
        let (state, calls) = upstream().await;
        let body = json!({
            "user_id": ALICE,
            "space": "Support",
            "title": "Patch 0.4",
            "body": "notes #rust",
            "thread_type": "announcement",
            "type_data": {"build": "0.4.0"},
            "tags": ["patch-notes", "rust"],
            "slug": "patch-0-4",
            "locale": "en-US",
        });
        let (status, _, _) = send(
            state,
            request(
                "POST",
                SERVICE_WRITES[0].0,
                &body.to_string(),
                Some(&service_token()),
            ),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED);
        let sent = &calls_to(&calls, "/rest/v1/rpc/service_create_thread")[0];
        assert_eq!(
            sent["p_tag_slugs"],
            json!(["support", "patch-notes", "rust"])
        );
        assert_eq!(sent["p_space_id"], SPACE);
        assert_eq!(sent["p_thread_type"], "announcement");
        assert_eq!(sent["p_type_data"], json!({"build": "0.4.0"}));
        assert_eq!(sent["p_slug"], "patch-0-4");
        assert_eq!(sent["p_locale"], "en-US");
        assert_eq!(sent["p_scheduled_at"], serde_json::Value::Null);
    }

    #[tokio::test]
    async fn a_refused_thread_makes_no_tags() {
        let (state, calls) = upstream().await;
        let (status, _, resp) = send(
            state,
            request(
                "POST",
                "/api/v1/forum/threads",
                r##"{"space_slug":"support","title":"banned","body":"#slur #more","tags":["junk"]}"##,
                Some(&token()),
            ),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{resp}");
        assert!(calls_to(&calls, "/rest/v1/rpc/service_resolve_or_create_tag_slugs").is_empty());
        let sent = calls_to(&calls, "/rest/v1/rpc/service_create_thread");
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0]["p_tag_ids"], json!([]));
        assert!(
            sent[0]["p_tag_slugs"]
                .as_array()
                .unwrap()
                .contains(&json!("junk"))
        );
    }

    #[tokio::test]
    async fn a_bad_thread_never_reaches_the_rpc() {
        let (state, calls) = upstream().await;
        let body = json!({
            "user_id": ALICE,
            "space": "support",
            "title": "Patch 0.4",
            "body": "notes",
            "thread_type": "news",
            "type_data": [1],
        });
        let (status, _, resp) = send(
            state,
            request(
                "POST",
                SERVICE_WRITES[0].0,
                &body.to_string(),
                Some(&service_token()),
            ),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        let fields = json_of(&resp)["fields"].clone();
        assert_eq!(fields.as_array().unwrap().len(), 2, "{fields}");
        assert!(calls_to(&calls, "/rest/v1/rpc/service_create_thread").is_empty());
    }

    /// One pod's memory cannot stop another pod's duplicate, so a key the
    /// service cannot honour is refused rather than ignored.
    #[tokio::test]
    async fn an_idempotency_key_without_valkey_is_refused() {
        let (state, calls) = upstream().await;
        let body = json!({
            "user_id": ALICE,
            "space": "support",
            "title": "Patch 0.4",
            "body": "notes",
            "idempotency_key": "rareicon-news-0.4.0",
        });
        let (status, _, _) = send(
            state,
            request(
                "POST",
                SERVICE_WRITES[0].0,
                &body.to_string(),
                Some(&service_token()),
            ),
        )
        .await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert!(calls_to(&calls, "/rest/v1/rpc/service_create_thread").is_empty());
    }

    #[tokio::test]
    async fn a_service_comment_lands_on_the_resolved_thread() {
        let (state, calls) = upstream().await;
        let body = json!({"user_id": ALICE, "body": "hi", "parent_id": "C1"}).to_string();
        let (status, _, resp) = send(
            state,
            request(
                "POST",
                "/api/v1/forum/service/t/welcome/comments",
                &body,
                Some(&service_token()),
            ),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED);
        assert_eq!(
            json_of(&resp),
            json!({"comment_id": "C-NEW", "thread_id": THREAD})
        );
        assert_eq!(
            calls_to(&calls, "/rest/v1/rpc/service_create_comment"),
            [
                json!({"p_author_id": ALICE, "p_thread_id": THREAD, "p_body": "hi",
                    "p_parent_comment_id": "C1", "p_quoted_comment_id": null})
            ]
        );

        let (state, _) = upstream().await;
        let (status, _, resp) = send(
            state,
            request(
                "POST",
                "/api/v1/forum/service/t/nope/comments",
                SERVICE_WRITES[1].1,
                Some(&service_token()),
            ),
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(json_of(&resp), json!({"error": "thread 'nope' not found"}));

        let (state, _) = upstream().await;
        let (status, _, resp) = send(
            state,
            request(
                "POST",
                "/api/v1/forum/t/welcome/comments",
                r#"{"body":"hi"}"#,
                Some(&token()),
            ),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED);
        assert_eq!(
            json_of(&resp),
            json!({"comment_id": "C-NEW", "thread_id": THREAD})
        );
    }

    /// A thread with one more comment than a page, each by someone else, over
    /// a PostgREST that answers what it is asked and names everyone it is asked about.
    async fn megathread() -> (AppState, Arc<std::sync::Mutex<usize>>) {
        let widest = Arc::new(std::sync::Mutex::new(0));
        let seen = widest.clone();
        let stamp = |i: usize| format!("2025-01-01T00:00:00.{i:06}+00:00");
        let comments: Vec<_> = (0..=crate::forum::COMMENTS_PAGE)
            .map(|i| {
                json!({"id": format!("C{i:03}"), "thread_id": THREAD, "parent_comment_id": null,
                       "author_id": format!("00000000-0000-4000-8000-{i:012}"), "body": "hi",
                       "depth": 0, "score": 0, "status": "active", "created_at": stamp(i)})
            })
            .collect();
        let app = Router::new().fallback(
            move |uri: axum::http::Uri, Query(q): Query<HashMap<String, String>>| {
                let comments = comments.clone();
                let seen = seen.clone();
                async move {
                    let body = match uri.path() {
                        "/rest/v1/threads" => json!([{"id": THREAD, "slug": "welcome",
                            "title": "Welcome", "body": "hi", "author_id": ALICE,
                            "space_id": SPACE, "thread_type": "discussion", "status": "active",
                            "locked": false, "nsfw": false, "pinned": false,
                            "comment_count": comments.len(), "score": 0,
                            "created_at": "2025-01-01T00:00:00+00:00",
                            "last_activity_at": null, "space": space_row()}]),
                        "/rest/v1/comments" => {
                            let limit: usize = q["limit"].parse().unwrap();
                            let last = crate::forum::COMMENTS_PAGE - 1;
                            let from = match q.get("or") {
                                None => 0,
                                Some(or) => {
                                    assert_eq!(
                                        or,
                                        &format!(
                                            r#"(created_at.gt."{at}",and(created_at.eq."{at}",id.gt."C{last:03}"))"#,
                                            at = stamp(last)
                                        )
                                    );
                                    last + 1
                                }
                            };
                            json!(comments[from..].iter().take(limit).collect::<Vec<_>>())
                        }
                        "/rest/v1/username" => {
                            let ids: Vec<&str> = q["user_id"]
                                .trim_start_matches("in.(")
                                .trim_end_matches(')')
                                .split(',')
                                .collect();
                            let mut widest = seen.lock().unwrap();
                            *widest = (*widest).max(ids.len());
                            json!(ids
                                .iter()
                                .map(|id| json!({"user_id": id, "username": format!("m{}", &id[24..])}))
                                .collect::<Vec<_>>())
                        }
                        "/rest/v1/thread_listings" => json!([]),
                        "/rest/v1/rpc/service_get_thread_tags" => json!([]),
                        _ => return StatusCode::NOT_FOUND.into_response(),
                    };
                    Json(body).into_response()
                }
            },
        );
        let config = jedi::supabase::SupabaseConfig {
            url: serve(app).await,
            service_role_key: Some("service".into()),
        };
        let state = AppState {
            forum: ForumService::from_config(&config),
            members: crate::members::MemberService::from_config(&config),
            ..AppState::default()
        };
        (state, widest)
    }

    #[tokio::test]
    async fn a_slug_two_spaces_hold_is_refused_rather_than_guessed() {
        let (state, calls) = upstream().await;
        let app = router(Arc::new(state));
        for (req, status) in [
            (
                request(
                    "POST",
                    "/api/v1/forum/t/dup/comments",
                    r#"{"body":"hi"}"#,
                    Some(&token()),
                ),
                StatusCode::CONFLICT,
            ),
            (
                request(
                    "POST",
                    "/api/v1/forum/service/t/dup/comments",
                    &json!({"user_id": ALICE, "body": "hi"}).to_string(),
                    Some(&service_token()),
                ),
                StatusCode::CONFLICT,
            ),
            (
                Request::get("/api/v1/forum/t/dup")
                    .body(Body::empty())
                    .unwrap(),
                StatusCode::CONFLICT,
            ),
            (
                Request::head("/api/v1/forum/t/dup")
                    .body(Body::empty())
                    .unwrap(),
                StatusCode::CONFLICT,
            ),
            (
                Request::get("/forum/t/dup").body(Body::empty()).unwrap(),
                StatusCode::NOT_FOUND,
            ),
        ] {
            let uri = req.uri().to_string();
            let res = app.clone().oneshot(req).await.unwrap();
            assert_eq!(res.status(), status, "{uri}");
        }
        assert!(calls_to(&calls, "/rest/v1/rpc/service_create_comment").is_empty());
        assert!(
            calls_to(&calls, "/rest/v1/threads")
                .iter()
                .all(|q| q["limit"] == "20")
        );
    }

    #[tokio::test]
    async fn a_hidden_twin_neither_blocks_nor_shows_through_a_slug() {
        let (state, calls) = upstream().await;
        let app = router(Arc::new(state));
        for (req, status) in [
            (
                Request::get("/api/v1/forum/t/twin")
                    .body(Body::empty())
                    .unwrap(),
                StatusCode::OK,
            ),
            (
                Request::head("/api/v1/forum/t/twin")
                    .body(Body::empty())
                    .unwrap(),
                StatusCode::OK,
            ),
            (
                request(
                    "POST",
                    "/api/v1/forum/t/twin/comments",
                    r#"{"body":"hi"}"#,
                    Some(&token()),
                ),
                StatusCode::CREATED,
            ),
        ] {
            let uri = req.uri().to_string();
            let res = app.clone().oneshot(req).await.unwrap();
            assert_eq!(res.status(), status, "{uri}");
        }
        let sent = calls_to(&calls, "/rest/v1/rpc/service_create_comment");
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0]["p_thread_id"], "T1");
    }

    #[tokio::test]
    async fn every_reply_and_its_author_can_be_reached_past_one_page() {
        let (state, widest) = megathread().await;
        let app = router(Arc::new(state));
        let get = |uri: String| {
            let app = app.clone();
            async move {
                let res = app
                    .oneshot(Request::get(uri).body(Body::empty()).unwrap())
                    .await
                    .unwrap();
                assert_eq!(res.status(), StatusCode::OK);
                let bytes = res.into_body().collect().await.unwrap().to_bytes();
                json_of(&String::from_utf8_lossy(&bytes))
            }
        };

        let first = get("/api/v1/forum/t/welcome".into()).await;
        let rows = first["comments"].as_array().unwrap();
        assert_eq!(rows.len(), crate::forum::COMMENTS_PAGE);
        assert!(
            rows.iter()
                .all(|c| c["author"]["username"] != "deleted-user"),
            "every commenter on the page has a name"
        );
        assert!(*widest.lock().unwrap() <= 100);

        let next = first["next_comments"].as_str().unwrap();
        let second = get(format!(
            "/api/v1/forum/t/welcome?after={}",
            crate::page::url_encode_component(next)
        ))
        .await;
        let rows = second["comments"].as_array().unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(
            rows[0]["id"],
            format!("C{:03}", crate::forum::COMMENTS_PAGE)
        );
        assert_eq!(second["next_comments"], serde_json::Value::Null);

        for bad in ["1%7Cx", "----%7Cx", "2025-01-01%7CC001"] {
            let res = app
                .clone()
                .oneshot(
                    Request::get(format!("/api/v1/forum/t/welcome?after={bad}"))
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(res.status(), StatusCode::BAD_REQUEST, "{bad}");
            let res = app
                .clone()
                .oneshot(
                    Request::get(format!("/forum/t/{THREAD}/welcome?after={bad}"))
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(res.status(), StatusCode::OK, "{bad}");
            let bytes = res.into_body().collect().await.unwrap().to_bytes();
            assert!(
                String::from_utf8_lossy(&bytes).contains("Newer replies"),
                "{bad} starts from the first page"
            );
        }

        let res = app
            .clone()
            .oneshot(
                Request::get(format!("/forum/t/{THREAD}/welcome"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let bytes = res.into_body().collect().await.unwrap().to_bytes();
        let html = String::from_utf8_lossy(&bytes);
        assert!(html.contains(&format!(
            r#"href="/forum/t/{THREAD}/welcome?after={}">Newer replies</a>"#,
            crate::page::url_encode_component(next)
        )));

        for from in ["/forum/t/welcome", &format!("/forum/t/{THREAD}")] {
            let res = app
                .clone()
                .oneshot(
                    Request::get(format!(
                        "{from}?after={}",
                        crate::page::url_encode_component(next)
                    ))
                    .body(Body::empty())
                    .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(res.status(), StatusCode::PERMANENT_REDIRECT, "{from}");
            assert_eq!(
                res.headers()[header::LOCATION],
                format!(
                    "/forum/t/{THREAD}/welcome?after={}",
                    crate::page::url_encode_component(next)
                ),
                "{from}"
            );
        }
    }

    #[tokio::test]
    async fn a_member_posting_too_fast_is_held_off() {
        let (mut state, calls) = upstream().await;
        state.limits = crate::limits::WriteLimits::new(1, 2, 1).with_moderations(1);
        let app = router(Arc::new(state));
        let mut last = None;
        for _ in 0..3 {
            let req = request(
                "POST",
                "/api/v1/forum/t/welcome/comments",
                r#"{"body":"hi"}"#,
                Some(&token()),
            );
            last = Some(app.clone().oneshot(req).await.unwrap());
        }
        let last = last.unwrap();
        assert_eq!(last.status(), StatusCode::TOO_MANY_REQUESTS);
        let wait: u64 = last.headers()[header::RETRY_AFTER]
            .to_str()
            .unwrap()
            .parse()
            .unwrap();
        assert!((1..=60).contains(&wait));
        assert_eq!(
            calls_to(&calls, "/rest/v1/rpc/service_create_comment").len(),
            2
        );

        let unlist = format!("/api/v1/forum/t/{THREAD}/listings/support/unlist");
        for (method, uri, body, rpc) in [
            (
                "POST",
                "/api/v1/forum/threads",
                r#"{"space_slug":"support","title":"Hello","body":"hi"}"#,
                "/rest/v1/rpc/service_create_thread",
            ),
            (
                "PATCH",
                "/api/v1/forum/c/c1",
                r#"{"body":"hi"}"#,
                "/rest/v1/rpc/service_edit_comment",
            ),
            (
                "POST",
                &unlist,
                r#"{"reason":"spam"}"#,
                "/rest/v1/rpc/service_unlist_thread",
            ),
        ] {
            let mut statuses = vec![];
            for _ in 0..2 {
                let req = request(method, uri, body, Some(&token()));
                statuses.push(app.clone().oneshot(req).await.unwrap().status());
            }
            assert_ne!(statuses[0], StatusCode::TOO_MANY_REQUESTS, "{uri}");
            assert_eq!(statuses[1], StatusCode::TOO_MANY_REQUESTS, "{uri}");
            assert!(calls_to(&calls, rpc).len() <= 1, "{uri}");
        }
    }

    #[tokio::test]
    /// The author hears the RPC's raised reason, and nothing else PostgREST
    /// sent with it: no label, no status, no hint.
    async fn a_refused_write_hands_back_only_the_raised_reason() {
        for (uri, body, label) in [
            (
                "/api/v1/forum/service/threads",
                json!({"user_id": ALICE, "space_id": SPACE, "title": "banned", "body": "b"}),
                "forum.service_create_thread",
            ),
            (
                "/api/v1/forum/service/t/welcome/comments",
                json!({"user_id": ALICE, "body": "banned"}),
                "forum.service_create_comment",
            ),
        ] {
            let (state, _) = upstream().await;
            let (status, _, resp) = send(
                state,
                request("POST", uri, &body.to_string(), Some(&service_token())),
            )
            .await;
            assert_eq!(status, StatusCode::BAD_REQUEST, "{uri}");
            assert_eq!(
                json_of(&resp),
                json!({"error": "forum user is banned", "refused": true}),
                "{uri} ({label})"
            );
        }
    }
}
