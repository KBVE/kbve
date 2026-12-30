//! Which portfolio media addresses may be saved: the rule of web/src/components/portfolioUrl.ts.
//! Both sides run media-addresses.json, so a change to one fails the other's tests.

use reqwest::Url;

const YOUTUBE_HOSTS: [&str; 5] = [
    "youtube.com",
    "www.youtube.com",
    "m.youtube.com",
    "youtube-nocookie.com",
    "www.youtube-nocookie.com",
];

/// `String.prototype.trim`, which differs from `str::trim` on these two characters.
fn js_trim(raw: &str) -> &str {
    raw.trim_matches(|c: char| c == '\u{feff}' || (c.is_whitespace() && c != '\u{85}'))
}

fn parse_https(raw: &str) -> Option<Url> {
    let url = Url::parse(js_trim(raw)).ok()?;
    let plain = url.scheme() == "https"
        && url.username().is_empty()
        && url.password().is_none()
        && url.port().is_none();
    plain.then_some(url)
}

pub fn is_https(raw: &str) -> bool {
    parse_https(raw).is_some()
}

fn is_youtube_id(id: &str) -> bool {
    id.len() == 11
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// A bare video id, or a link to one on a YouTube host.
pub fn is_youtube(raw: &str) -> bool {
    if is_youtube_id(js_trim(raw)) {
        return true;
    }
    let Some(url) = parse_https(raw) else {
        return false;
    };
    let host = url.host_str().unwrap_or_default();
    let host = host.strip_suffix('.').unwrap_or(host);
    if host == "youtu.be" {
        return is_youtube_id(&url.path()[1..]);
    }
    if !YOUTUBE_HOSTS.contains(&host) {
        return false;
    }
    let parts: Vec<&str> = url.path().split('/').filter(|p| !p.is_empty()).collect();
    match parts[..] {
        ["watch"] => url
            .query_pairs()
            .find(|(k, _)| k == "v")
            .is_some_and(|(_, id)| is_youtube_id(&id)),
        ["embed" | "shorts", id] => is_youtube_id(id),
        _ => false,
    }
}
