//! Gig and talent routes against a real database. They run when
//! `JOBBOARD_TEST_DATABASE_URL` names one with the dbmate migrations applied
//! (the kilobase stack in schemas/sql/dbmate) and are skipped otherwise.

use crate::state::{AppState, AuthMode};
use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use jedi::state::pg::{PgCluster, PgClusterConfig, PgPoolConfig, PgRole};
use jsonwebtoken::{EncodingKey, Header, encode};
use lru::LruCache;
use serde_json::{Value, json};
use std::num::NonZeroUsize;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;
use tower::ServiceExt;
use uuid::Uuid;

pub(super) const SECRET: &[u8] = b"jobboard-route-tests";

pub(super) struct Env {
    router: Router,
    pub(super) app: Arc<AppState>,
    tag: String,
    verticals: AtomicUsize,
}

pub(super) async fn env() -> Option<Env> {
    env_with(String::new()).await
}

pub(super) async fn env_with(wallet_url: String) -> Option<Env> {
    let Ok(url) = std::env::var("JOBBOARD_TEST_DATABASE_URL") else {
        eprintln!("JOBBOARD_TEST_DATABASE_URL unset: skipping database route test");
        return None;
    };
    let pool = |role| {
        let mut p = PgPoolConfig::defaults_for(role, "jobboard-tests".into());
        p.max_size = 4;
        p
    };
    let cluster = PgCluster::build(PgClusterConfig {
        rw_url: url.clone(),
        ro_url: url.clone(),
        any_url: url,
        rw: pool(PgRole::Rw),
        ro: pool(PgRole::Ro),
        any: pool(PgRole::Any),
        use_pooler: false,
    })
    .await
    .expect("test database");
    let app = Arc::new(AppState {
        db: cluster,
        started_at: Instant::now(),
        http: reqwest::Client::new(),
        supabase_url: String::new(),
        kbve_api_url: String::new(),
        wallet_url,
        anon_key: String::new(),
        auth_mode: AuthMode::Local,
        jwt_secret: SECRET.to_vec(),
        verifier: None,
        auth_cache: Mutex::new(LruCache::new(NonZeroUsize::new(64).unwrap())),
    });
    let tag = Uuid::new_v4().simple().to_string()[..10].to_string();
    Some(Env {
        router: super::router(app.clone()),
        app,
        tag,
        verticals: AtomicUsize::new(0),
    })
}

fn token(user: Uuid) -> String {
    encode(
        &Header::default(),
        &json!({ "sub": user.to_string(), "exp": 4102444800i64, "role": "authenticated" }),
        &EncodingKey::from_secret(SECRET).unwrap(),
    )
    .unwrap()
}

impl Env {
    pub(super) async fn call(
        &self,
        method: &str,
        path: &str,
        user: Option<Uuid>,
        body: Option<Value>,
    ) -> (StatusCode, Value) {
        let mut req = Request::builder().method(method).uri(format!("/api{path}"));
        if let Some(u) = user {
            req = req.header("authorization", format!("Bearer {}", token(u)));
        }
        let req = match body {
            Some(b) => req
                .header("content-type", "application/json")
                .body(Body::from(b.to_string())),
            None => req.body(Body::empty()),
        }
        .unwrap();
        let res = self.router.clone().oneshot(req).await.unwrap();
        let status = res.status();
        let bytes = axum::body::to_bytes(res.into_body(), 1 << 20)
            .await
            .unwrap();
        (
            status,
            serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        )
    }

    pub(super) async fn sql(
        &self,
        sql: &str,
        params: &[&(dyn tokio_postgres::types::ToSql + Sync)],
    ) {
        let conn = self.app.db.write().await.unwrap();
        conn.execute(sql, params).await.unwrap();
    }

    pub(super) async fn user(&self, name: &str) -> Uuid {
        let id = Uuid::new_v4();
        self.sql("INSERT INTO auth.users (id) VALUES ($1)", &[&id])
            .await;
        let handle = format!("{name}{}", self.tag);
        self.sql(
            "INSERT INTO profile.username (user_id, username) VALUES ($1, $2)",
            &[&id, &handle],
        )
        .await;
        id
    }

    pub(super) async fn poster(&self, name: &str) -> Uuid {
        let id = self.user(name).await;
        self.sql(
            "INSERT INTO jobboard.client_profiles (user_id, org_name) VALUES ($1, 'Studio')",
            &[&id],
        )
        .await;
        id
    }

    pub(super) fn handle(&self, name: &str) -> String {
        format!("{name}{}", self.tag)
    }

    /// A vertical of this test's own with one discipline, tool and skill, so
    /// filters see only what the test made.
    pub(super) async fn vertical(&self) -> (i64, [i64; 3]) {
        let slug = match self.verticals.fetch_add(1, Ordering::Relaxed) {
            0 => format!("v-{}", self.tag),
            n => format!("v-{}-{n}", self.tag),
        };
        let conn = self.app.db.write().await.unwrap();
        let v: i64 = conn
            .query_one(
                "INSERT INTO jobboard.verticals (slug, label, status) VALUES ($1, 'Test', 1) RETURNING id",
                &[&slug],
            )
            .await
            .unwrap()
            .get(0);
        let mut ids = [0i64; 3];
        for (i, kind) in [1, 2, 3].into_iter().enumerate() {
            ids[i] = conn
                .query_one(
                    "INSERT INTO jobboard.taxonomy (vertical_id, kind, name, label)
                     VALUES ($1, $2, $3, 'Tag') RETURNING id",
                    &[&v, &kind, &format!("k{kind}-{}", self.tag)],
                )
                .await
                .unwrap()
                .get(0);
        }
        (v, ids)
    }

    fn slug(&self, kind: i32) -> String {
        format!("k{kind}-{}", self.tag)
    }
}

pub(super) fn gig(title: &str, tags: &[i64]) -> Value {
    json!({
        "title": title,
        "summary": "short",
        "description": "long",
        "budget_type": 2,
        "budget_min": 10000,
        "budget_max": 50000,
        "currency": "USD",
        "location_pref": 0,
        "deadline": null,
        "tag_ids": tags,
    })
}

pub(super) fn ids(list: &Value, key: &str) -> Vec<String> {
    list[key]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| {
            g["id"]
                .as_str()
                .or(g["handle"].as_str())
                .unwrap()
                .to_string()
        })
        .collect()
}

#[tokio::test]
async fn posting_needs_a_bearer_and_the_poster_capability() {
    let Some(e) = env().await else { return };
    let (_, [d, ..]) = e.vertical().await;

    let (s, _) = e
        .call("POST", "/gigs", None, Some(gig("No one", &[d])))
        .await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);

    let taker = e.user("taker").await;
    let (s, body) = e
        .call("POST", "/gigs", Some(taker), Some(gig("Taker", &[d])))
        .await;
    assert_eq!(s, StatusCode::FORBIDDEN, "{body}");

    let poster = e.poster("poster").await;
    let (s, body) = e
        .call("POST", "/gigs", Some(poster), Some(gig("Poster", &[d])))
        .await;
    assert_eq!(s, StatusCode::OK, "{body}");
    assert_eq!(body["status"], 2);
    assert_eq!(body["poster"]["handle"], e.handle("poster"));
    assert_eq!(body["poster"]["org_name"], "Studio");
    assert_eq!(body["disciplines"][0]["name"], e.slug(1));
    assert_eq!(body["applicant_count"], 0);
    assert!(body["published_at"].as_str().unwrap().ends_with('Z'));
}

#[tokio::test]
async fn a_post_is_checked_against_its_tags_and_fields() {
    let Some(e) = env().await else { return };
    let (_, [d, ..]) = e.vertical().await;
    let poster = e.poster("checks").await;

    let (s, _) = e
        .call(
            "POST",
            "/gigs",
            Some(poster),
            Some(gig("Ghost tag", &[i64::MAX])),
        )
        .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);

    let (v, _) = e.vertical().await;
    e.sql(
        "INSERT INTO jobboard.client_verticals (user_id, vertical_id) VALUES ($1, $2)",
        &[&poster, &v],
    )
    .await;
    let (s, body) = e
        .call("POST", "/gigs", Some(poster), Some(gig("Untagged", &[])))
        .await;
    assert_eq!(s, StatusCode::OK, "{body}");
    assert_eq!(body["vertical_id"], v);

    let mut bad_date = gig("Bad date", &[d]);
    bad_date["deadline"] = json!("not a date");
    let (s, _) = e.call("POST", "/gigs", Some(poster), Some(bad_date)).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);

    let mut dated = gig("Dated", &[d]);
    dated["deadline"] = json!("2027-03-01T12:00:00Z");
    let (s, body) = e.call("POST", "/gigs", Some(poster), Some(dated)).await;
    assert_eq!(s, StatusCode::OK, "{body}");
    assert_eq!(body["deadline"], "2027-03-01T12:00:00.000Z");
}

#[tokio::test]
async fn a_gig_is_edited_published_and_closed_only_by_its_poster() {
    let Some(e) = env().await else { return };
    let (_, [d, t, _]) = e.vertical().await;
    let owner = e.poster("owner").await;
    let other = e.poster("other").await;

    let mut draft = gig("Draft", &[d]);
    draft["draft"] = json!(true);
    let (_, body) = e.call("POST", "/gigs", Some(owner), Some(draft)).await;
    let id = body["id"].as_str().unwrap().to_string();
    assert_eq!(body["status"], 0);
    assert_eq!(body["published_at"], Value::Null);

    let path = format!("/gigs/{id}");
    assert_eq!(
        e.call("GET", &path, None, None).await.0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        e.call("GET", &path, Some(other), None).await.0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        e.call("GET", &path, Some(owner), None).await.0,
        StatusCode::OK
    );

    let (s, _) = e
        .call("PUT", &path, Some(other), Some(gig("Hijack", &[d])))
        .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (s, _) = e
        .call("POST", &format!("{path}/publish"), Some(other), None)
        .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (s, _) = e
        .call("POST", &format!("{path}/close"), Some(other), None)
        .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (s, _) = e
        .call("POST", &format!("{path}/close"), Some(owner), None)
        .await;
    assert_eq!(s, StatusCode::CONFLICT);
    assert_eq!(
        e.call("GET", &path, None, None).await.0,
        StatusCode::NOT_FOUND
    );

    let (s, body) = e
        .call("PUT", &path, Some(owner), Some(gig("Edited", &[d, t])))
        .await;
    assert_eq!(s, StatusCode::OK, "{body}");
    assert_eq!(body["title"], "Edited");
    assert_eq!(body["tools"][0]["name"], e.slug(2));

    let (s, _) = e
        .call("POST", &format!("{path}/publish"), Some(owner), None)
        .await;
    assert_eq!(s, StatusCode::OK);
    let (s, body) = e.call("GET", &path, None, None).await;
    assert_eq!((s, body["status"].clone()), (StatusCode::OK, json!(2)));
    let (s, _) = e
        .call("POST", &format!("{path}/publish"), Some(owner), None)
        .await;
    assert_eq!(s, StatusCode::CONFLICT);

    let (s, body) = e
        .call("POST", &format!("{path}/close"), Some(owner), None)
        .await;
    assert_eq!((s, body["status"].clone()), (StatusCode::OK, json!(8)));
    let (s, _) = e
        .call("PUT", &path, Some(owner), Some(gig("Reopen", &[d])))
        .await;
    assert_eq!(s, StatusCode::CONFLICT);

    let missing = format!("/gigs/{}", Uuid::new_v4());
    assert_eq!(
        e.call("GET", &missing, None, None).await.0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        e.call("PUT", &missing, Some(owner), Some(gig("Nope", &[d])))
            .await
            .0,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn a_draft_in_a_closed_vertical_is_not_published() {
    let Some(e) = env().await else { return };
    let (v, [d, ..]) = e.vertical().await;
    let owner = e.poster("closed").await;
    let mut draft = gig("Closed vertical", &[d]);
    draft["draft"] = json!(true);
    let (_, body) = e.call("POST", "/gigs", Some(owner), Some(draft)).await;
    let path = format!("/gigs/{}", body["id"].as_str().unwrap());

    e.sql(
        "UPDATE jobboard.verticals SET status = 0 WHERE id = $1",
        &[&v],
    )
    .await;
    let (s, _) = e
        .call("POST", &format!("{path}/publish"), Some(owner), None)
        .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    let (_, body) = e.call("GET", &path, Some(owner), None).await;
    assert_eq!(body["status"], 0);
}

#[tokio::test]
async fn a_draft_with_a_retired_tag_is_not_published() {
    let Some(e) = env().await else { return };
    let (_, [d, t, _]) = e.vertical().await;
    let owner = e.poster("retired").await;
    let mut draft = gig("Retired tag", &[d, t]);
    draft["draft"] = json!(true);
    let (_, body) = e.call("POST", "/gigs", Some(owner), Some(draft)).await;
    let path = format!("/gigs/{}", body["id"].as_str().unwrap());

    e.sql(
        "UPDATE jobboard.taxonomy SET status = 0 WHERE id = $1",
        &[&t],
    )
    .await;
    let (s, _) = e
        .call("POST", &format!("{path}/publish"), Some(owner), None)
        .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    let (_, body) = e.call("GET", &path, Some(owner), None).await;
    assert_eq!(body["status"], 0);
}

#[tokio::test]
async fn portfolio_media_must_be_media() {
    let Some(e) = env().await else { return };
    let (v, _) = e.vertical().await;
    let u = e.user("media").await;
    e.sql(
        "INSERT INTO jobboard.talent_profiles (user_id, headline) VALUES ($1, 'Media')",
        &[&u],
    )
    .await;
    let item = |media: Value| json!({"vertical_id": v, "title": "Reel", "media": media});

    let bad = json!([{"kind": "image", "url": "https://x/y.png", "caption": {"text": "a"}}]);
    let (s, _) = e
        .call("POST", "/me/portfolio", Some(u), Some(item(bad.clone())))
        .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);

    let lookalike =
        json!([{"kind": "youtube", "url": "https://youtube.com.evil.com/watch?v=aqz-KE-bpKQ"}]);
    let (s, _) = e
        .call(
            "POST",
            "/me/portfolio",
            Some(u),
            Some(item(lookalike.clone())),
        )
        .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);

    let good = json!([{"kind": "youtube", "url": "aqz-KE-bpKQ", "caption": "trailer"}]);
    let (s, body) = e
        .call("POST", "/me/portfolio", Some(u), Some(item(good.clone())))
        .await;
    assert_eq!(s, StatusCode::OK, "{body}");
    let path = format!("/me/portfolio/{}", body["id"].as_str().unwrap());
    for refused in [bad, lookalike] {
        let (s, _) = e.call("PUT", &path, Some(u), Some(item(refused))).await;
        assert_eq!(s, StatusCode::BAD_REQUEST);
    }

    let (_, mine) = e.call("GET", "/me/portfolio", Some(u), None).await;
    assert_eq!(mine["portfolio"][0]["media"], good);
}

#[tokio::test]
async fn browse_applies_every_filter_the_site_sends() {
    let Some(e) = env().await else { return };
    let (_, [d, t, s]) = e.vertical().await;
    let p = e.poster("browse").await;
    let word = format!("zephyr{}", e.tag);

    let er = &e;
    let post = move |body: Value| async move {
        er.call("POST", "/gigs", Some(p), Some(body)).await.1["id"]
            .as_str()
            .unwrap()
            .to_string()
    };
    let plain = post(gig("Plain", &[d])).await;
    let tooled = post(gig("Tooled", &[d, t])).await;
    let skilled = post(gig("Skilled", &[d, s])).await;
    let mut onsite = gig("Onsite", &[d]);
    onsite["location_pref"] = json!(1);
    let onsite = post(onsite).await;
    let mut cheap = gig("Cheap", &[d]);
    cheap["budget_max"] = json!(20000);
    let cheap = post(cheap).await;
    let titled = post(gig(&format!("Needs a {word}"), &[d])).await;
    let mut draft = gig("Unpublished", &[d]);
    draft["draft"] = json!(true);
    let draft = post(draft).await;

    let list =
        move |qs: String| async move { er.call("GET", &format!("/gigs?{qs}"), None, None).await };
    let disc = format!("discipline={}", e.slug(1));

    let (st, all) = list(disc.clone()).await;
    assert_eq!(st, StatusCode::OK);
    let all = ids(&all, "gigs");
    assert_eq!(all.len(), 6);
    assert!(!all.contains(&draft));
    assert_eq!(all[0], titled, "newest first");

    assert_eq!(
        ids(&list(format!("tool={}", e.slug(2))).await.1, "gigs"),
        vec![tooled]
    );
    assert_eq!(
        ids(&list(format!("skill={}", e.slug(3))).await.1, "gigs"),
        vec![skilled]
    );
    assert_eq!(
        ids(&list(format!("{disc}&location_pref=1")).await.1, "gigs"),
        vec![onsite]
    );
    let rich = ids(&list(format!("{disc}&budget_min=30000")).await.1, "gigs");
    assert!(!rich.contains(&cheap) && rich.contains(&plain));
    assert_eq!(
        ids(&list(format!("q={word}")).await.1, "gigs"),
        vec![titled]
    );

    assert_eq!(
        list("cursor=garbage".into()).await.0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        list("location_pref=9".into()).await.0,
        StatusCode::BAD_REQUEST
    );
}

#[tokio::test]
async fn browse_pages_by_cursor_without_repeats() {
    let Some(e) = env().await else { return };
    let (_, [d, ..]) = e.vertical().await;
    let p = e.poster("pager").await;
    for i in 0..5 {
        e.call(
            "POST",
            "/gigs",
            Some(p),
            Some(gig(&format!("Page {i}"), &[d])),
        )
        .await;
    }

    let mut seen = Vec::new();
    let mut cursor = String::new();
    for expect in [2, 2, 1] {
        let (s, body) = e
            .call(
                "GET",
                &format!("/gigs?discipline={}&limit=2{cursor}", e.slug(1)),
                None,
                None,
            )
            .await;
        assert_eq!(s, StatusCode::OK);
        let page = ids(&body, "gigs");
        assert_eq!(page.len(), expect);
        seen.extend(page);
        cursor = match body["next_cursor"].as_str() {
            Some(c) => format!("&cursor={c}"),
            None => String::new(),
        };
    }
    assert!(cursor.is_empty(), "the last page has no next cursor");
    let mut unique = seen.clone();
    unique.sort();
    unique.dedup();
    assert_eq!(unique.len(), 5);
}

#[tokio::test]
async fn staff_take_a_gig_down_and_its_poster_cannot_put_it_back() {
    let Some(e) = env().await else { return };
    let (_, [d, ..]) = e.vertical().await;
    let p = e.poster("held").await;
    let staff = e.user("staff").await;
    e.sql(
        "INSERT INTO staff.members (user_id, permissions) VALUES ($1, 4)",
        &[&staff],
    )
    .await;

    let (_, body) = e
        .call("POST", "/gigs", Some(p), Some(gig("Spam", &[d])))
        .await;
    let id = body["id"].as_str().unwrap().to_string();
    let takedown = format!("/admin/gigs/{id}/takedown");

    let (s, _) = e
        .call(
            "POST",
            &takedown,
            Some(p),
            Some(json!({ "reason": "mine" })),
        )
        .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (s, body) = e
        .call(
            "POST",
            &takedown,
            Some(staff),
            Some(json!({ "reason": "spam" })),
        )
        .await;
    assert_eq!((s, body["status"].clone()), (StatusCode::OK, json!(1)));

    let path = format!("/gigs/{id}");
    assert_eq!(
        e.call("GET", &path, None, None).await.0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        e.call("GET", &path, Some(staff), None).await.0,
        StatusCode::OK
    );
    let (_, list) = e
        .call(
            "GET",
            &format!("/gigs?discipline={}", e.slug(1)),
            None,
            None,
        )
        .await;
    assert!(ids(&list, "gigs").is_empty());
    let (s, _) = e
        .call("POST", &format!("{path}/publish"), Some(p), None)
        .await;
    assert_eq!(s, StatusCode::CONFLICT);

    let conn = e.app.db.read().await.unwrap();
    let audited: i64 = conn
        .query_one(
            "SELECT count(*) FROM jobboard.audit_log WHERE action = 'gig.takedown' AND target_id = $1",
            &[&id],
        )
        .await
        .unwrap()
        .get(0);
    assert_eq!(audited, 1);
}

#[tokio::test]
async fn talent_lists_by_filter_and_cursor_and_reads_by_handle() {
    let Some(e) = env().await else { return };
    let (v, [d, t, _]) = e.vertical().await;
    let mut users = Vec::new();
    for (i, avail) in [0, 1, 2].into_iter().enumerate() {
        let u = e.user(&format!("artist{i}")).await;
        e.sql(
            "INSERT INTO jobboard.talent_profiles (user_id, headline, availability) VALUES ($1, $2, $3)",
            &[&u, &format!("Pixel {i} {}", e.tag), &avail],
        )
        .await;
        e.sql(
            "INSERT INTO jobboard.talent_verticals (user_id, vertical_id) VALUES ($1, $2)",
            &[&u, &v],
        )
        .await;
        e.sql(
            "INSERT INTO jobboard.talent_taxonomy (user_id, vertical_id, taxonomy_id) VALUES ($1, $2, $3)",
            &[&u, &v, &d],
        )
        .await;
        users.push(u);
    }
    e.sql(
        "INSERT INTO jobboard.talent_taxonomy (user_id, vertical_id, taxonomy_id) VALUES ($1, $2, $3)",
        &[&users[1], &v, &t],
    )
    .await;
    e.sql(
        "INSERT INTO jobboard.portfolio_items (user_id, vertical_id, title, media)
         VALUES ($1, $2, 'Jam game', '[{\"kind\":\"image\",\"url\":\"https://x/y.png\",\"caption\":\"\"},
                                       {\"kind\":\"image\",\"url\":\"https://x/z.png\",\"caption\":{\"text\":\"a\"}}]')",
        &[&users[0], &v],
    )
    .await;

    let er = &e;
    let list =
        move |qs: String| async move { er.call("GET", &format!("/talent?{qs}"), None, None).await };
    let disc = format!("discipline={}", e.slug(1));

    let (s, body) = list(disc.clone()).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(ids(&body, "talent").len(), 3);
    let first = &body["talent"][0];
    assert_eq!(first["rank"], "recruit");
    assert_eq!(first["vertical_slugs"][0], format!("v-{}", e.tag));
    assert_eq!(first["portfolio"], json!([]));

    assert_eq!(
        ids(&list(format!("tool={}", e.slug(2))).await.1, "talent"),
        vec![e.handle("artist1")]
    );
    assert_eq!(
        ids(&list(format!("{disc}&availability=2")).await.1, "talent"),
        vec![e.handle("artist2")]
    );
    assert_eq!(
        ids(&list(format!("q=pixel%200%20{}", e.tag)).await.1, "talent"),
        vec![e.handle("artist0")]
    );
    assert_eq!(
        list("availability=5".into()).await.0,
        StatusCode::BAD_REQUEST
    );

    let (_, page1) = list(format!("{disc}&limit=2")).await;
    let cursor = page1["next_cursor"]
        .as_str()
        .expect("a second page")
        .to_string();
    let (_, page2) = list(format!("{disc}&limit=2&cursor={cursor}")).await;
    assert_eq!(page2["next_cursor"], Value::Null);
    let mut all = ids(&page1, "talent");
    all.extend(ids(&page2, "talent"));
    all.sort();
    all.dedup();
    assert_eq!(all.len(), 3);

    let (s, one) = e
        .call(
            "GET",
            &format!("/talent/{}", e.handle("artist0").to_uppercase()),
            None,
            None,
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{one}");
    assert_eq!(one["handle"], e.handle("artist0"));
    assert_eq!(one["portfolio"][0]["title"], "Jam game");
    assert_eq!(
        one["portfolio"][0]["media"],
        json!([{"kind": "image", "url": "https://x/y.png", "caption": ""}])
    );
    assert_eq!(one["badges"], json!([]));

    let (s, _) = e
        .call("GET", &format!("/talent/nobody{}", e.tag), None, None)
        .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn the_sitemap_links_the_disciplines_browse_filters_by() {
    let Some(e) = env().await else { return };
    e.vertical().await;
    let req = Request::builder()
        .uri("/sitemap.xml")
        .body(Body::empty())
        .unwrap();
    let res = e.router.clone().oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let bytes = axum::body::to_bytes(res.into_body(), 1 << 22)
        .await
        .unwrap();
    let xml = String::from_utf8(bytes.to_vec()).unwrap();
    assert!(xml.contains(&format!("/gigs?discipline={}<", e.slug(1))));
    assert!(!xml.contains(&format!("discipline=v-{}", e.tag)));
    assert!(!xml.contains(&format!("discipline={}<", e.slug(2))));
}
