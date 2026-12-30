//! A listing's page as HTML, written into the shell before any script runs.
//!
//! This is the page: the same markup and classes as the site's
//! `ListingView.tsx`, so the stylesheet lays it out before React loads and
//! nothing moves when it does. The islands only fill the `[data-slot]`s, and
//! read the listing from the JSON beside the markup instead of asking again.
//! What sits in a slot here is a stand-in of the size the island's copy will
//! be, drawn as an anonymous visitor would see it.
//!
//! Every value is text a listing's owner or a reviewer typed, so every one is
//! escaped.

use serde_json::{Value, json};

use crate::listing::escape;
use crate::markdown::{self, https_url};
use crate::seo::{categories, category_href, thousands};

const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// In the site's order (`LANGUAGES` in its types.ts).
const LANGUAGES: [(&str, &str); 19] = [
    ("en", "English"),
    ("es", "Español"),
    ("pt", "Português"),
    ("fr", "Français"),
    ("de", "Deutsch"),
    ("it", "Italiano"),
    ("nl", "Nederlands"),
    ("pl", "Polski"),
    ("ru", "Русский"),
    ("uk", "Українська"),
    ("tr", "Türkçe"),
    ("ar", "العربية"),
    ("hi", "हिन्दी"),
    ("id", "Bahasa Indonesia"),
    ("vi", "Tiếng Việt"),
    ("th", "ไทย"),
    ("ja", "日本語"),
    ("ko", "한국어"),
    ("zh", "中文"),
];

/// The lucide icons the page draws before the bundle that has them arrives.
mod icon {
    pub const EXTERNAL: (&str, &str) = (
        "external-link",
        r#"<path d="M15 3h6v6"></path><path d="M10 14 21 3"></path><path d="M18 13v6a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h6"></path>"#,
    );
    pub const STAR: (&str, &str) = (
        "star",
        r#"<path d="M11.525 2.295a.53.53 0 0 1 .95 0l2.31 4.679a2.123 2.123 0 0 0 1.595 1.16l5.166.756a.53.53 0 0 1 .294.904l-3.736 3.638a2.123 2.123 0 0 0-.611 1.878l.882 5.14a.53.53 0 0 1-.771.56l-4.618-2.428a2.122 2.122 0 0 0-1.973 0L6.396 21.01a.53.53 0 0 1-.77-.56l.881-5.139a2.122 2.122 0 0 0-.611-1.879L2.16 9.795a.53.53 0 0 1 .294-.906l5.165-.755a2.122 2.122 0 0 0 1.597-1.16z"></path>"#,
    );
    pub const BADGE_CHECK: (&str, &str) = (
        "badge-check",
        r#"<path d="M3.85 8.62a4 4 0 0 1 4.78-4.77 4 4 0 0 1 6.74 0 4 4 0 0 1 4.78 4.78 4 4 0 0 1 0 6.74 4 4 0 0 1-4.77 4.78 4 4 0 0 1-6.75 0 4 4 0 0 1-4.78-4.77 4 4 0 0 1 0-6.76Z"></path><path d="m9 12 2 2 4-4"></path>"#,
    );
    pub const ARROW_BIG_UP: (&str, &str) = (
        "arrow-big-up",
        r#"<path d="M9 18v-6H5l7-7 7 7h-4v6H9z"></path>"#,
    );
    pub const ROCKET: (&str, &str) = (
        "rocket",
        r#"<path d="M4.5 16.5c-1.5 1.26-2 5-2 5s3.74-.5 5-2c.71-.84.7-2.13-.09-2.91a2.18 2.18 0 0 0-2.91-.09z"></path><path d="m12 15-3-3a22 22 0 0 1 2-3.95A12.88 12.88 0 0 1 22 2c0 2.72-.78 7.5-6 11a22.35 22.35 0 0 1-4 2z"></path><path d="M9 12H4s.55-3.03 2-4c1.62-1.08 5 0 5 0"></path><path d="M12 15v5s3.03-.55 4-2c1.08-1.62 0-5 0-5"></path>"#,
    );
    pub const HEART: (&str, &str) = (
        "heart",
        r#"<path d="M19 14c1.49-1.46 3-3.21 3-5.5A5.5 5.5 0 0 0 16.5 3c-1.76 0-3 .5-4.5 2-1.5-1.5-2.74-2-4.5-2A5.5 5.5 0 0 0 2 8.5c0 2.3 1.5 4.05 3 5.5l7 7Z"></path>"#,
    );
    pub const BELL: (&str, &str) = (
        "bell",
        r#"<path d="M10.268 21a2 2 0 0 0 3.464 0"></path><path d="M3.262 15.326A1 1 0 0 0 4 17h16a1 1 0 0 0 .74-1.673C19.41 13.956 18 12.499 18 8A6 6 0 0 0 6 8c0 4.499-1.411 5.956-2.738 7.326"></path>"#,
    );
    pub const LINK: (&str, &str) = (
        "link-2",
        r#"<path d="M9 17H7A5 5 0 0 1 7 7h2"></path><path d="M15 7h2a5 5 0 1 1 0 10h-2"></path><line x1="8" x2="16" y1="12" y2="12"></line>"#,
    );
    pub const FLAG: (&str, &str) = (
        "flag",
        r#"<path d="M4 15s1-1 4-1 5 2 8 2 4-1 4-1V3s-1 1-4 1-5-2-8-2-4 1-4 1z"></path><line x1="4" x2="4" y1="22" y2="15"></line>"#,
    );
}

fn svg((name, body): (&str, &str), size: u32, fill: &str) -> String {
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{size}" height="{size}" viewBox="0 0 24 24" fill="{fill}" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" class="lucide lucide-{name}" aria-hidden="true">{body}</svg>"#
    )
}

fn raw<'a>(row: &'a Value, key: &str) -> &'a str {
    row.get(key).and_then(Value::as_str).unwrap_or("")
}

fn num(row: &Value, key: &str) -> f64 {
    row.get(key).and_then(Value::as_f64).unwrap_or(0.0)
}

fn flag(row: &Value, key: &str) -> bool {
    row.get(key).and_then(Value::as_bool).unwrap_or(false)
}

/// `encodeURIComponent`.
fn encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// `safeImageUrl`: an absolute http(s) URL, or nothing.
fn image(url: &str) -> Option<&str> {
    let url = url.trim();
    let lower = url.get(..8).unwrap_or(url).to_ascii_lowercase();
    (lower.starts_with("https://") || lower.starts_with("http://")).then_some(url)
}

/// `bannerHue` in ReactServerCard, over the same UTF-16 units.
fn banner_hue(name: &str) -> i64 {
    let h = name
        .encode_utf16()
        .fold(0i32, |h, c| h.wrapping_mul(31).wrapping_add(i32::from(c)));
    180 + i64::from(h).abs() % 150
}

/// `toFixed(1)`. Both it and Rust's formatting round the double's exact
/// decimal value, so they agree except on an exact tie, which only a multiple
/// of 0.25 can be: there Rust goes to even and `toFixed` goes up. Rounding
/// `x * 10` first would not do: 4.35 is just under 4.35, `toFixed` says 4.3,
/// and `43.5.round()` says 4.4.
fn fixed1(x: f64) -> String {
    let quarters = x * 4.0;
    if quarters.fract() == 0.0 && quarters.rem_euclid(2.0) == 1.0 {
        // Exact in binary: a quarter times ten is a whole half.
        format!("{:.1}", (x * 10.0 + 0.5).floor() / 10.0)
    } else {
        format!("{x:.1}")
    }
}

fn stars(value: f64, small: bool) -> String {
    let full = value.round() as i64;
    let label = fixed1(value);
    let label = label.strip_suffix(".0").unwrap_or(&label);
    let mut out = format!(
        r#"<span class="dsl-stars {}" role="img" aria-label="{label} out of 5">"#,
        if small { "dsl-stars-sm" } else { "" }
    );
    for n in 1..=5 {
        let class = if n <= full {
            "dsl-star-on"
        } else {
            "dsl-star-off"
        };
        out.push_str(&format!(r#"<span class="{class}">★</span>"#));
    }
    out.push_str("</span>");
    out
}

fn date_parts(iso: &str) -> Option<(i64, usize, i64)> {
    Some((
        iso.get(..4)?.parse().ok()?,
        iso.get(5..7)?.parse().ok()?,
        iso.get(8..10)?.parse().ok()?,
    ))
}

fn month(m: usize) -> Option<&'static str> {
    MONTHS.get(m.checked_sub(1)?).copied()
}

/// "Oct 2026", as `toLocaleDateString('en', { month: 'short', year: 'numeric' })`.
fn listed(iso: &str) -> Option<String> {
    let (y, m, _) = date_parts(iso)?;
    Some(format!("{} {y}", month(m)?))
}

/// "Oct 20, 2026", as the reviews date themselves.
fn day(iso: &str) -> Option<String> {
    let (y, m, d) = date_parts(iso)?;
    Some(format!("{} {d}, {y}", month(m)?))
}

/// Days since 1970-01-01 of a civil date.
fn days(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * ((m + 9) % 12) + 2) / 5 + d - 1;
    era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468
}

/// Seconds since the epoch of an ISO 8601 timestamp as Postgres writes one.
fn unix(iso: &str) -> Option<i64> {
    let (y, m, d) = date_parts(iso)?;
    let part = |r: std::ops::Range<usize>| iso.get(r)?.parse::<i64>().ok();
    let secs = part(11..13)? * 3600 + part(14..16)? * 60 + part(17..19)?;
    let zone = iso
        .get(19..)?
        .trim_start_matches(|c: char| c == '.' || c.is_ascii_digit());
    let offset = match zone.as_bytes().first() {
        Some(sign @ (b'+' | b'-')) => {
            let h: i64 = zone.get(1..3)?.parse().ok()?;
            let m: i64 = zone.get(4..6).and_then(|m| m.parse().ok()).unwrap_or(0);
            (h * 3600 + m * 60) * if *sign == b'-' { -1 } else { 1 }
        }
        _ => 0,
    };
    Some(days(y, m as i64, d) * 86_400 + secs - offset)
}

/// `Intl.RelativeTimeFormat('en', { numeric: 'auto' })`, in the island's steps.
fn ago(iso: &str, now: i64) -> Option<String> {
    let s = unix(iso)? - now;
    for (unit, size) in [("day", 86_400), ("hour", 3_600), ("minute", 60)] {
        if s.abs() < size {
            continue;
        }
        // Math.round, which takes a half up rather than away from zero.
        let n = (s as f64 / size as f64 + 0.5).floor() as i64;
        return Some(match (unit, n) {
            ("day", -1) => "yesterday".into(),
            ("day", 1) => "tomorrow".into(),
            (_, n) => {
                let plural = if n.abs() == 1 { "" } else { "s" };
                if n < 0 {
                    format!("{} {unit}{plural} ago", -n)
                } else {
                    format!("in {n} {unit}{plural}")
                }
            }
        });
    }
    Some("just now".into())
}

fn fact(out: &mut String, id: &str, label: &str, value: &str, hidden: bool) {
    let hidden = if hidden { " hidden" } else { "" };
    out.push_str(&format!(
        r#"<div class="dsl-fact" data-stat="{id}"{hidden}><dt>{label}</dt><dd>{value}</dd></div>"#
    ));
}

/// The islands' data. `<` is escaped so a name cannot close the script.
fn seed(load: Value, reviews: Option<&Reviews>) -> String {
    let reviews = reviews.map(|r| json!({ "reviews": r.list, "total": r.total }));
    let data = json!({ "load": load, "reviews": reviews })
        .to_string()
        .replace('<', "\\u003c");
    format!(r#"<script type="application/json" data-listing-json>{data}</script>"#)
}

/// The first page of a listing's reviews, as ballot answered it.
pub struct Reviews {
    pub list: Vec<Value>,
    pub total: u64,
}

fn reviews_section(row: &Value, reviews: &Reviews) -> String {
    let mut out = String::from(
        r#"<section class="dsl-reviews" aria-labelledby="dsl-reviews-title"><h2 id="dsl-reviews-title">Reviews"#,
    );
    if reviews.total > 0 {
        out.push_str(&format!(
            r#"<span class="dsl-quiet"> ({})</span>"#,
            reviews.total
        ));
    }
    out.push_str("</h2>");
    let count = num(row, "rating_count");
    if let Some(avg) = row
        .get("rating_avg")
        .and_then(Value::as_f64)
        .filter(|_| count > 0.0)
    {
        let s = if count == 1.0 { "" } else { "s" };
        out.push_str(&format!(
            r#"<div class="dsl-score"><span class="dsl-score-value">{}</span><div class="dsl-score-meta">{}<span class="dsl-quiet">{count} rating{s}</span></div></div>"#,
            fixed1(avg),
            stars(avg, false),
        ));
    }
    out.push_str(r#"<p class="dsl-quiet"><button type="button" class="dsl-link-btn">Sign in</button> and vote to leave a review.</p>"#);
    if reviews.list.is_empty() {
        out.push_str(r#"<p class="dsl-quiet">No reviews yet.</p>"#);
    }
    out.push_str(r#"<ul class="dsl-review-list">"#);
    for r in &reviews.list {
        let by = r
            .get("username")
            .and_then(Value::as_str)
            .unwrap_or("Someone");
        out.push_str(&format!(
            r#"<li class="dsl-review" data-review="{}"><div class="dsl-review-head"><strong>{}</strong>{}<span class="dsl-quiet">{}</span></div>"#,
            escape(raw(r, "review_id")),
            escape(by),
            stars(num(r, "rating"), true),
            day(raw(r, "created_at")).unwrap_or_default(),
        ));
        let body = raw(r, "body");
        if !body.is_empty() {
            out.push_str(&format!(
                r#"<div class="dsl-text dsl-prose">{}</div>"#,
                markdown::to_html(body)
            ));
        }
        let reply = raw(r, "reply");
        if !reply.is_empty() {
            out.push_str(&format!(
                r#"<div class="dsl-owner-reply"><span class="dsl-quiet">Owner reply</span><div class="dsl-text dsl-prose">{}</div></div>"#,
                markdown::to_html(reply)
            ));
        }
        out.push_str("</li>");
    }
    out.push_str("</ul>");
    if (reviews.list.len() as u64) < reviews.total {
        out.push_str(r#"<button type="button" class="dsl-btn">More reviews</button>"#);
    }
    out.push_str("</section>");
    out
}

/// A live listing's page, and its data for the islands. `now` is the epoch
/// second the page is written at, for "Last bumped".
pub fn listing(row: &Value, reviews: Option<&Reviews>, now: i64) -> String {
    let id = raw(row, "listing_id");
    let name = raw(row, "name");
    let is_bot = raw(row, "kind") == "bot";
    let directory = if is_bot { "/bots/" } else { "/" };
    let category_link = |id: &str| {
        if is_bot {
            format!("/bots/?category={id}#directory")
        } else {
            category_href(id, false)
        }
    };
    let cats = categories(row);
    let language = LANGUAGES
        .iter()
        .find(|(code, _)| *code == raw(row, "language"))
        .map(|(_, label)| *label);
    let verified = flag(row, "verified");
    let featured = flag(row, "featured");

    let mut out = seed(json!({ "state": "ok", "listing": row }), reviews);
    out.push_str(&format!(
        r#"<article class="dsl-page" data-listing="{}">"#,
        escape(id)
    ));

    out.push_str(r#"<nav class="dsl-crumbs" aria-label="Breadcrumb">"#);
    out.push_str(&format!(
        r#"<a href="{directory}">{}</a>"#,
        if is_bot { "Bots" } else { "Servers" }
    ));
    if let Some((cid, label)) = cats.first() {
        out.push_str(&format!(
            r#"<span aria-hidden="true">/</span><a href="{}">{}</a>"#,
            category_link(cid),
            escape(label)
        ));
    }
    out.push_str("</nav>");

    out.push_str(r#"<header class="dsl-hero">"#);
    match image(raw(row, "banner_url")) {
        Some(banner) => out.push_str(&format!(
            r#"<div class="dsl-banner"><img src="{}" alt=""></div>"#,
            escape(banner)
        )),
        None => {
            let hue = banner_hue(name);
            out.push_str(&format!(
                r#"<div class="dsl-banner" style="background:linear-gradient(120deg, hsl({hue} 50% 30%), hsl({} 55% 20%))"></div>"#,
                hue + 40
            ));
        }
    }
    out.push_str(r#"<div class="dsl-hero-body"><span class="dsl-icon">"#);
    match image(raw(row, "icon_url")) {
        Some(icon) => out.push_str(&format!(
            r#"<img src="{}" alt="" width="96" height="96">"#,
            escape(icon)
        )),
        None => {
            let initial: String = name
                .trim()
                .chars()
                .take(1)
                .flat_map(char::to_uppercase)
                .collect();
            out.push_str(&escape(&initial));
        }
    }
    out.push_str("</span>");
    out.push_str(&format!(
        r#"<div class="dsl-title"><h1>{}</h1>"#,
        escape(name)
    ));
    // Kept, hidden, when empty: verifying adds the first pill.
    let pills = verified || featured || language.is_some();
    out.push_str(&format!(
        r#"<div class="dsl-pills"{}><span data-slot="verified">"#,
        if pills { "" } else { " hidden" }
    ));
    if verified {
        out.push_str(&format!(
            r#"<span class="dsl-pill dsl-pill-ok" title="Its owner proved it is theirs">{} Verified</span>"#,
            svg(icon::BADGE_CHECK, 13, "none")
        ));
    }
    out.push_str("</span>");
    if featured {
        out.push_str(&format!(
            r#"<span class="dsl-pill dsl-pill-star">{} Featured</span>"#,
            svg(icon::STAR, 12, "currentColor")
        ));
    }
    if let Some(label) = language {
        out.push_str(&format!(r#"<span class="dsl-pill">{label}</span>"#));
    }
    out.push_str("</div>");
    out.push_str(&format!(
        r#"<p class="dsl-summary">{}</p></div>"#,
        escape(raw(row, "summary"))
    ));

    out.push_str(r#"<div class="dsl-primary">"#);
    let invite = raw(row, "invite_code");
    let join = if is_bot {
        let permissions = row
            .get("invite_permissions")
            .filter(|p| p.is_number())
            .map_or_else(|| "0".to_owned(), Value::to_string);
        Some((
            format!(
                "https://discord.com/oauth2/authorize?client_id={}&scope=bot%20applications.commands&permissions={}",
                encode(id),
                encode(&permissions)
            ),
            "Invite",
        ))
    } else if !invite.is_empty() && !flag(row, "invite_dead") {
        Some((format!("https://discord.gg/{}", encode(invite)), "Join"))
    } else {
        None
    };
    match join {
        Some((href, label)) => out.push_str(&format!(
            r#"<a class="dsl-btn dsl-btn-primary dsl-btn-lg" href="{}" target="_blank" rel="noopener noreferrer" data-join="">{} {label}</a>"#,
            escape(&href),
            svg(icon::EXTERNAL, 17, "none")
        )),
        None => out.push_str(
            r#"<span class="dsl-quiet dsl-dead">The invite has stopped working.</span>"#,
        ),
    }
    out.push_str(&format!(
        r#"<div data-slot="vote"><button type="button" class="dsl-btn dsl-btn-lg dsl-vote">{}Vote<span class="dsl-vote-count">{}</span></button></div>"#,
        svg(icon::ARROW_BIG_UP, 18, "none"),
        thousands(num(row, "vote_count"))
    ));
    out.push_str("</div></div></header>");

    out.push_str(&format!(
        concat!(
            r#"<div data-slot="tools"><div class="dsl-tools">"#,
            r#"<button type="button" class="dsl-tool">{} <span>Bump</span></button>"#,
            r#"<button type="button" class="dsl-tool" aria-pressed="false">{} <span>Favorite</span></button>"#,
            r#"<button type="button" class="dsl-tool" aria-pressed="false">{} <span>Remind me</span></button>"#,
            r#"<button type="button" class="dsl-tool">{} <span>Share</span></button>"#,
            "</div></div>",
        ),
        svg(icon::ROCKET, 16, "none"),
        svg(icon::HEART, 16, "none"),
        svg(icon::BELL, 16, "none"),
        svg(icon::LINK, 16, "none"),
    ));
    out.push_str(r#"<div data-slot="status"></div>"#);

    let description = raw(row, "description");
    out.push_str(&format!(
        r#"<div class="dsl-body"><div class="dsl-col"><section class="dsl-about"><h2>About</h2><div class="dsl-text dsl-prose">{}</div><div data-slot="about-hint"></div></section>"#,
        markdown::to_html(if description.is_empty() { raw(row, "summary") } else { description })
    ));
    out.push_str(r#"<div data-slot="reviews">"#);
    if let Some(reviews) = reviews {
        out.push_str(&reviews_section(row, reviews));
    }
    out.push_str("</div></div>");

    out.push_str(r#"<aside class="dsl-side"><section class="dsl-card" aria-labelledby="dsl-glance-title"><h2 id="dsl-glance-title">At a glance</h2><dl class="dsl-facts">"#);
    if is_bot {
        fact(
            &mut out,
            "servers",
            "Servers",
            &thousands(num(row, "server_count")),
            false,
        );
    } else {
        let members = num(row, "member_count");
        if members > 0.0 {
            fact(&mut out, "members", "Members", &thousands(members), false);
        }
        let online = num(row, "presence_count");
        if online > 0.0 {
            let value = format!(
                r#"<span class="dsl-dot" aria-hidden="true"></span>{}"#,
                thousands(online)
            );
            fact(&mut out, "online", "Online", &value, false);
        }
    }
    fact(
        &mut out,
        "month",
        "Votes this month",
        &thousands(num(row, "month_votes")),
        false,
    );
    fact(
        &mut out,
        "votes",
        "All-time votes",
        &thousands(num(row, "vote_count")),
        false,
    );
    let count = num(row, "rating_count");
    let rating = match row
        .get("rating_avg")
        .and_then(Value::as_f64)
        .filter(|_| count > 0.0)
    {
        Some(avg) => format!(
            r#"<span class="dsl-fact-rating">{}<span>{} from {count} review{}</span></span>"#,
            stars(avg, true),
            fixed1(avg),
            if count == 1.0 { "" } else { "s" }
        ),
        None => r#"<span class="dsl-quiet">No ratings yet</span>"#.to_owned(),
    };
    fact(&mut out, "rating", "Rating", &rating, false);
    fact(
        &mut out,
        "listed",
        "Listed",
        &listed(raw(row, "created_at")).unwrap_or_default(),
        false,
    );
    // Kept, hidden, until there is one: a bump on this page shows it.
    let bumped = ago(raw(row, "bumped_at"), now);
    fact(
        &mut out,
        "bumped",
        "Last bumped",
        bumped.as_deref().unwrap_or(""),
        bumped.is_none(),
    );
    if let Some(label) = language {
        fact(&mut out, "language", "Language", label, false);
    }
    out.push_str("</dl></section>");

    if !cats.is_empty() {
        out.push_str(r#"<section><h2>Categories</h2><div class="dsl-chips">"#);
        for (cid, label) in &cats {
            out.push_str(&format!(
                r#"<a class="dsl-chip" href="{}">{}</a>"#,
                category_link(cid),
                escape(label)
            ));
        }
        out.push_str("</div></section>");
    }
    let tags: Vec<&str> = row
        .get("tags")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    if !tags.is_empty() {
        out.push_str(r#"<section><h2>Tags</h2><div class="dsl-chips">"#);
        for tag in tags {
            out.push_str(&format!(
                r#"<a class="dsl-chip" href="{directory}?tag={}#directory">#{}</a>"#,
                escape(&encode(tag)),
                escape(tag)
            ));
        }
        out.push_str("</div></section>");
    }
    if is_bot {
        let prefix = raw(row, "prefix");
        let website = https_url(raw(row, "website_url"));
        let source = https_url(raw(row, "source_url"));
        let support = raw(row, "support_invite");
        if website.is_some() || source.is_some() || !support.is_empty() || !prefix.is_empty() {
            out.push_str(r#"<section><h2>Links</h2><ul class="dsl-links">"#);
            if !prefix.is_empty() {
                out.push_str(&format!("<li>Prefix <code>{}</code></li>", escape(prefix)));
            }
            let links = [
                (website, "Website"),
                (source, "Source code"),
                (
                    (!support.is_empty())
                        .then(|| format!("https://discord.gg/{}", encode(support))),
                    "Support server",
                ),
            ];
            for (href, label) in links {
                if let Some(href) = href {
                    out.push_str(&format!(
                        r#"<li><a href="{}" target="_blank" rel="noopener nofollow ugc">{label}</a></li>"#,
                        escape(&href)
                    ));
                }
            }
            out.push_str("</ul></section>");
        }
    }
    out.push_str(r#"<div data-slot="badge"></div>"#);
    out.push_str(&format!(
        r#"<div data-slot="report"><button type="button" class="dsl-report-link">{} Report this listing</button></div>"#,
        svg(icon::FLAG, 13, "none")
    ));
    out.push_str("</aside></div>");
    out.push_str(r#"<div data-slot="related"></div></article>"#);
    out
}

/// Why there is no listing to show.
#[derive(Clone, Copy)]
pub enum Gone {
    Missing,
    Unavailable,
}

/// The page for a key ballot has nothing under, or a moment it did not answer.
pub fn gone(why: Gone) -> String {
    let (state, title, body, retry) = match why {
        Gone::Missing => (
            "missing",
            "Nothing listed here",
            "This listing does not exist, or it is not live.",
            "",
        ),
        Gone::Unavailable => (
            "unavailable",
            "This listing cannot be shown right now",
            "The directory did not answer. It may be back in a moment.",
            r#"<button type="button" class="dsl-btn" data-retry="">Try again</button>"#,
        ),
    };
    format!(
        r#"{}<div class="dsl-panel dsl-gone"><h1>{title}</h1><p>{body}</p><div class="dsl-row"><a class="dsl-btn dsl-btn-primary" href="/#directory">Back to the directory</a>{retry}</div></div>"#,
        seed(json!({ "state": state }), None)
    )
}

/// discord.sh/v/<key>: the markup of `VoteCard` in `ReactVotePage.tsx`. The
/// island fills only the vote and share slots, and writes the card itself
/// only when this could not.
pub fn vote(row: &Value, path_key: &str) -> String {
    let name = raw(row, "name");
    let data = json!({ "load": { "state": "ok", "listing": row } })
        .to_string()
        .replace('<', "\\u003c");
    let mut out = format!(r#"<script type="application/json" data-vote-json>{data}</script>"#);
    out.push_str(&format!(
        r#"<article class="dsv-card dsl-panel" data-vote-page="{}">"#,
        escape(raw(row, "listing_id"))
    ));
    let face = match image(raw(row, "icon_url")) {
        Some(url) => format!(r#"<img src="{}" alt="">"#, escape(url)),
        None => escape(&name.chars().next().map(String::from).unwrap_or_default()),
    };
    out.push_str(&format!(
        r#"<span class="dsv-icon" style="background:hsl({} 55% 35%)">{face}</span>"#,
        banner_hue(name)
    ));
    out.push_str(&format!(
        r#"<p class="dsv-kicker">Vote for this {}</p><h1 class="dsv-name">{}</h1>"#,
        escape(raw(row, "kind")),
        escape(name)
    ));
    let summary = raw(row, "summary");
    if !summary.is_empty() {
        out.push_str(&format!(
            r#"<p class="dsv-summary">{}</p>"#,
            escape(summary)
        ));
    }
    out.push_str(&format!(
        concat!(
            r#"<dl class="dsv-stats">"#,
            r#"<div data-stat="month"><dt>This month</dt><dd>{}</dd></div>"#,
            r#"<div data-stat="total"><dt>All time</dt><dd>{}</dd></div></dl>"#,
        ),
        thousands(num(row, "month_votes")),
        thousands(num(row, "vote_count"))
    ));
    if row.get("status").and_then(Value::as_i64) == Some(1) {
        out.push_str(&format!(
            concat!(
                r#"<div data-slot="vote"><button type="button" class="dsl-btn dsl-btn-lg dsl-vote dsv-vote">{}Vote</button>"#,
                r#"<p class="dsl-cooldown">One vote every 12 hours.</p></div>"#,
            ),
            svg(icon::ARROW_BIG_UP, 22, "none")
        ));
    } else {
        out.push_str(r#"<p class="dsl-quiet">This listing is not taking votes.</p>"#);
    }
    out.push_str(&format!(
        concat!(
            r#"<div class="dsv-links"><a class="dsl-btn" href="/s/{}/">View listing</a>"#,
            r#"<div data-slot="share"><button type="button" class="dsl-btn">Copy vote link</button></div></div></article>"#,
        ),
        escape(path_key)
    ));
    out
}

/// A vote link to a key ballot has nothing under.
pub fn vote_missing() -> String {
    concat!(
        r#"<script type="application/json" data-vote-json>{"load":{"state":"missing"}}</script>"#,
        r#"<div class="dsl-panel dsl-gone"><h1>Nothing to vote for here</h1>"#,
        r#"<p>This listing does not exist, or it is not live.</p>"#,
        r#"<div class="dsl-row"><a class="dsl-btn dsl-btn-primary" href="/#directory">Back to the directory</a></div></div>"#,
    )
    .to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 2026-10-31T12:00:00Z.
    const NOW: i64 = 1_793_448_000;

    #[test]
    fn a_vote_card_is_written_whole_with_its_slots() {
        let html = vote(&server(), "anime-lounge");
        assert!(
            html.starts_with(
                r#"<script type="application/json" data-vote-json>{"load":{"listing":"#
            )
        );
        assert!(!html[..html.find("</script>").unwrap()].contains("<Lounge>"));
        assert!(html.contains(r#"<h1 class="dsv-name">Anime &lt;Lounge&gt;</h1>"#));
        assert!(html.contains(r#"<div data-stat="total"><dt>All time</dt><dd>1,200</dd></div>"#));
        assert!(html.contains(r#"<div data-slot="vote"><button"#));
        assert!(html.contains(r#"<a class="dsl-btn" href="/s/anime-lounge/">View listing</a>"#));
        assert!(html.contains(r#"<img src="https://cdn.discordapp.com/icons/1/a.png" alt="">"#));

        let mut hidden = server();
        hidden["status"] = json!(3);
        let html = vote(&hidden, "anime-lounge");
        assert!(!html.contains(r#"data-slot="vote""#));
        assert!(html.contains("not taking votes"));
    }

    fn server() -> Value {
        json!({
            "listing_id": "900000000000000001",
            "kind": "server",
            "slug": "anime-lounge",
            "name": "Anime <Lounge>",
            "summary": "Watch along \"every\" Friday.",
            "description": "# Welcome\n\nCome for **movies**\n- Fridays",
            "icon_url": "https://cdn.discordapp.com/icons/1/a.png",
            "banner_url": null,
            "categories": [2, 7],
            "tags": ["anime", "watch party"],
            "language": "ja",
            "status": 1,
            "invite_code": "anime",
            "invite_dead": false,
            "member_count": 5400,
            "presence_count": 321,
            "month_votes": 12,
            "vote_count": 1200,
            "rating_avg": 4.5,
            "rating_count": 2,
            "featured": true,
            "verified": false,
            "created_at": "2026-03-23T11:12:46+00:00",
            "bumped_at": "2026-10-31T09:00:00+00:00",
            "website_url": "javascript:alert(1)",
        })
    }

    fn reviews() -> Reviews {
        Reviews {
            list: vec![json!({
                "review_id": "r1",
                "username": "kim",
                "rating": 5,
                "body": "Great <b>fun</b>",
                "reply": "*Thanks*",
                "created_at": "2026-10-20T10:00:00+00:00",
            })],
            total: 3,
        }
    }

    #[test]
    fn the_page_is_the_island_markup_with_everything_escaped() {
        let html = listing(&server(), Some(&reviews()), NOW);
        assert!(html.contains(r#"<article class="dsl-page" data-listing="900000000000000001">"#));
        assert!(html.contains("<h1>Anime &lt;Lounge&gt;</h1>"));
        assert!(
            html.contains(r#"<p class="dsl-summary">Watch along &quot;every&quot; Friday.</p>"#)
        );
        assert!(html.contains(
            r#"<img src="https://cdn.discordapp.com/icons/1/a.png" alt="" width="96" height="96">"#
        ));
        assert!(html.contains(r#"href="https://discord.gg/anime" target="_blank" rel="noopener noreferrer" data-join="">"#));
        assert!(html.contains(r#"<a href="/c/anime/">Anime &amp; Manga</a>"#));
        assert!(html.contains(r#"<span class="dsl-pill">日本語</span>"#));
        assert!(html.contains("lucide-star"));
        assert!(!html.contains("dsl-pill-ok"));
        assert!(html.contains(r#"data-stat="members"><dt>Members</dt><dd>5,400</dd>"#));
        assert!(html.contains(r#"<span class="dsl-dot" aria-hidden="true"></span>321"#));
        assert!(html.contains(r#"<dd>1,200</dd>"#));
        assert!(html.contains("<span>4.5 from 2 reviews</span>"));
        assert!(html.contains("<dd>Mar 2026</dd>"));
        assert!(html.contains(r#"data-stat="bumped"><dt>Last bumped</dt><dd>3 hours ago</dd>"#));
        assert!(html.contains(r#"<div class="dsl-text dsl-prose"><h3>Welcome</h3><p>Come for <strong>movies</strong></p><ul><li>Fridays</li></ul></div>"#));
        assert!(html.contains(
            r##"<a class="dsl-chip" href="/?tag=watch%20party#directory">#watch party</a>"##
        ));
        assert!(!html.contains("href=\"javascript:"));
        assert!(!html.contains("<b>"));
    }

    #[test]
    fn every_interactive_part_is_a_slot_with_a_stand_in() {
        let html = listing(&server(), Some(&reviews()), NOW);
        for slot in [
            "verified",
            "vote",
            "tools",
            "status",
            "about-hint",
            "reviews",
            "badge",
            "report",
            "related",
        ] {
            assert!(html.contains(&format!(r#"data-slot="{slot}""#)), "{slot}");
        }
        assert!(html.contains(r#"<span class="dsl-vote-count">1,200</span>"#));
        assert!(html.contains("<span>Remind me</span>"));
        assert!(html.contains("Report this listing"));
        assert!(html.contains(r#"<li class="dsl-review" data-review="r1">"#));
        assert!(html.contains("<strong>kim</strong>"));
        assert!(html.contains("Oct 20, 2026"));
        assert!(html.contains("Great &lt;b&gt;fun&lt;/b&gt;"));
        assert!(html.contains(r#"<div class="dsl-text dsl-prose"><p><em>Thanks</em></p></div>"#));
        assert!(html.contains(r#"<span class="dsl-quiet"> (3)</span>"#));
        assert!(html.contains("More reviews"));
    }

    #[test]
    fn the_islands_read_the_listing_from_a_script_that_cannot_be_closed() {
        let mut row = server();
        row["name"] = json!("</script><script>alert(1)</script>");
        let html = listing(&row, Some(&reviews()), NOW);
        assert_eq!(html.matches("</script>").count(), 1);
        let json = html
            .strip_prefix(r#"<script type="application/json" data-listing-json>"#)
            .and_then(|s| s.split("</script>").next())
            .unwrap();
        let seed: Value = serde_json::from_str(json).unwrap();
        assert_eq!(seed["load"]["state"], "ok");
        assert_eq!(
            seed["load"]["listing"]["name"],
            "</script><script>alert(1)</script>"
        );
        assert_eq!(seed["reviews"]["total"], 3);
        assert_eq!(seed["reviews"]["reviews"][0]["review_id"], "r1");
    }

    #[test]
    fn without_reviews_the_slot_is_left_to_the_island() {
        let html = listing(&server(), None, NOW);
        assert!(html.contains(r#"<div data-slot="reviews"></div>"#));
        assert!(html.contains(r#""reviews":null"#));
    }

    #[test]
    fn a_bot_offers_its_invite_and_only_its_https_links() {
        let row = json!({
            "listing_id": "900000000000000002",
            "kind": "bot",
            "name": "helper",
            "summary": "",
            "categories": [4],
            "server_count": 1234,
            "invite_permissions": 274877975552u64,
            "website_url": "https://helper.example",
            "source_url": "http://insecure.example/",
            "support_invite": "helpdesk",
            "prefix": "!",
            "verified": true,
            "status": 1,
        });
        let html = listing(&row, None, NOW);
        assert!(html.contains(
            "https://discord.com/oauth2/authorize?client_id=900000000000000002&amp;scope=bot%20applications.commands&amp;permissions=274877975552"
        ));
        assert!(html.contains("lucide-external-link"));
        assert!(html.contains(" Invite</a>"));
        assert!(html.contains(r#"<a href="/bots/">Bots</a>"#));
        assert!(html.contains(r#"href="/bots/?category=tech#directory""#));
        assert!(html.contains("<dd>1,234</dd>"));
        assert!(html.contains(r#"<a href="https://helper.example/" target="_blank" rel="noopener nofollow ugc">Website</a>"#));
        assert!(!html.contains("Source code"));
        assert!(html.contains(r#"href="https://discord.gg/helpdesk""#));
        assert!(html.contains("Prefix <code>!</code>"));
        assert!(html.contains("dsl-pill-ok"));
        assert!(html.contains(r#"<span class="dsl-icon">H</span>"#));
        assert!(html.contains(r#"style="background:linear-gradient(120deg, hsl("#));
        assert!(html.contains(r#"data-stat="bumped" hidden>"#));
    }

    #[test]
    fn an_odd_invite_code_is_encoded_into_its_link() {
        let mut row = server();
        row["invite_code"] = json!("x\" onclick=\"y");
        let html = listing(&row, None, NOW);
        assert!(html.contains("https://discord.gg/x%22%20onclick%3D%22y"));
        assert!(!html.contains("onclick=\""));
    }

    #[test]
    fn a_dead_invite_says_so() {
        let mut row = server();
        row["invite_dead"] = json!(true);
        assert!(listing(&row, None, NOW).contains("The invite has stopped working."));
    }

    #[test]
    fn nothing_listed_and_no_answer_are_pages_too() {
        let html = gone(Gone::Missing);
        assert!(html.contains("<h1>Nothing listed here</h1>"));
        assert!(html.contains(r#"href="/#directory""#));
        assert!(!html.contains("data-retry"));
        assert!(html.contains(r#"{"load":{"state":"missing"},"reviews":null}"#));
        let html = gone(Gone::Unavailable);
        assert!(html.contains("<h1>This listing cannot be shown right now</h1>"));
        assert!(html.contains("Try again"));
    }

    #[test]
    fn times_read_as_the_island_reads_them() {
        assert_eq!(unix("1970-01-01T00:00:00+00:00"), Some(0));
        assert_eq!(unix("2026-10-31T12:00:00Z"), Some(NOW));
        assert_eq!(unix("2026-10-31T14:00:00.123456+02:00"), Some(NOW));
        assert_eq!(
            ago("2026-10-31T11:59:30+00:00", NOW).as_deref(),
            Some("just now")
        );
        assert_eq!(
            ago("2026-10-31T11:59:00+00:00", NOW).as_deref(),
            Some("1 minute ago")
        );
        assert_eq!(
            ago("2026-10-30T10:00:00+00:00", NOW).as_deref(),
            Some("yesterday")
        );
        assert_eq!(
            ago("2026-10-20T10:00:00+00:00", NOW).as_deref(),
            Some("11 days ago")
        );
        assert_eq!(ago("", NOW), None);
        // What `(x).toFixed(1)` says for each.
        assert_eq!(fixed1(4.25), "4.3");
        assert_eq!(fixed1(4.75), "4.8");
        assert_eq!(fixed1(4.35), "4.3");
        assert_eq!(fixed1(1.15), "1.1");
        assert_eq!(fixed1(4.5), "4.5");
        assert_eq!(fixed1(5.0), "5.0");
        assert_eq!(fixed1(87.0 / 20.0), "4.3");
        assert_eq!(banner_hue("Anime Lounge"), banner_hue("Anime Lounge"));
        assert!((180..330).contains(&banner_hue("x".repeat(40).as_str())));
    }
}
