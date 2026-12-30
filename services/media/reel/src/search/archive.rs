//! The Internet Archive: collections somebody curates, and in them only what is
//! marked open. A mark alone is worth nothing: in the collections open to every
//! uploader, and in feature_films and classic_tv, it is on commercial releases.

use super::{Answer, Asking, Found, Kind, Query, Source};
use crate::vpn::http_client;
use serde_json::Value;
use std::time::Duration;

const ROWS: u32 = 50;

const FILMS: &[&str] = &["prelinger", "nasa", "silent_films", "computerchronicles"];
const TV: &[&str] = &["computerchronicles"];
const AUDIO: &[&str] = &["librivoxaudio", "netlabels", "etree"];

pub struct Archive {
    base: String,
}

impl Default for Archive {
    fn default() -> Self {
        Self {
            base: "https://archive.org".into(),
        }
    }
}

/// Each word where a thing is named, by its beginning: what is typed is not query
/// syntax, and lowercase keeps a typed OR from being an operator.
fn words(text: &str) -> Vec<String> {
    text.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .take(12)
        .map(|w| {
            let t = match w.chars().count() {
                1 | 2 => format!("\"{w}\""),
                _ => format!("{w}*"),
            };
            let year = match w.len() == 4 && w.bytes().all(|b| b.is_ascii_digit()) {
                true => format!(" OR year:{w}"),
                false => String::new(),
            };
            format!("(title:{t} OR creator:{t} OR subject:{t}{year})")
        })
        .collect()
}

fn lucene(q: &Query) -> String {
    let (media, kept) = match q.kind {
        Some(Kind::Movies) => ("movies", FILMS.to_vec()),
        Some(Kind::Tv) => ("movies", TV.to_vec()),
        Some(Kind::Audio) => ("(audio OR etree)", AUDIO.to_vec()),
        None => ("(movies OR audio OR etree)", [FILMS, AUDIO].concat()),
    };
    let mut parts = vec![
        format!("mediatype:{media}"),
        format!("collection:({})", kept.join(" OR ")),
        "licenseurl:(*publicdomain* OR *creativecommons*)".into(),
        "format:\"Archive BitTorrent\"".into(),
        "NOT access-restricted-item:true".into(),
    ];
    parts.extend(words(&q.text));
    parts.join(" AND ")
}

/// A field is a value, or a list of them when there are several.
fn text(v: &Value) -> Option<&str> {
    v.as_str().or_else(|| v.as_array()?.first()?.as_str())
}

fn licence(url: &str) -> String {
    let path = url.split("creativecommons.org/").nth(1).unwrap_or_default();
    let parts: Vec<&str> = path.split('/').filter(|p| !p.is_empty()).collect();
    match parts.as_slice() {
        ["publicdomain", "zero", ..] => "CC0".into(),
        ["publicdomain", ..] | ["licenses", "publicdomain", ..] => "Public domain".into(),
        ["licenses", kind, version, ..] => format!("CC {} {version}", kind.to_uppercase()),
        ["licenses", kind] => format!("CC {}", kind.to_uppercase()),
        _ => "Marked open".into(),
    }
}

/// Days from the epoch, by Howard Hinnant's civil calendar.
fn unix(date: &str) -> Option<i64> {
    let mut p = date.get(..10)?.split('-').map(str::parse::<i64>);
    let (y, m, d) = (p.next()?.ok()?, p.next()?.ok()?, p.next()?.ok()?);
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let day = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let year = y - era * 400;
    let days = era * 146_097 + year * 365 + year / 4 - year / 100 + day - 719_468;
    Some(days * 86_400)
}

fn parse(json: &Value, kind: Option<Kind>) -> Answer {
    let docs = json["response"]["docs"]
        .as_array()
        .ok_or("an answer that is not a list")?;
    Ok(docs.iter().filter_map(|d| one(d, kind)).collect())
}

fn one(d: &Value, asked: Option<Kind>) -> Option<Found> {
    let id = text(&d["identifier"])?;
    let plain = |c: char| c.is_ascii_alphanumeric() || "._-".contains(c);
    if !id.chars().all(plain) {
        return None;
    }
    let kind = match (asked, text(&d["mediatype"])) {
        (Some(k), _) => k,
        (None, Some("audio" | "etree")) => Kind::Audio,
        _ => Kind::Movies,
    };
    Some(Found {
        info_hash: text(&d["btih"])?.to_ascii_lowercase(),
        name: text(&d["title"]).unwrap_or(id).trim().to_string(),
        source: "archive",
        kind,
        size: d["item_size"].as_u64().unwrap_or(0),
        seeders: None,
        leechers: None,
        web: true,
        added: text(&d["publicdate"]).and_then(unix),
        licence: licence(text(&d["licenseurl"])?),
        page: format!("https://archive.org/details/{id}"),
        add: format!("https://archive.org/download/{id}/{id}_archive.torrent"),
    })
}

impl Source for Archive {
    fn id(&self) -> &'static str {
        "archive"
    }
    fn label(&self) -> &'static str {
        "Internet Archive"
    }
    fn kinds(&self) -> &'static [Kind] {
        &[Kind::Movies, Kind::Tv, Kind::Audio]
    }
    fn search<'a>(&'a self, q: &'a Query) -> Asking<'a> {
        Box::pin(async move {
            let mut url: url::Url = format!("{}/advancedsearch.php", self.base)
                .parse()
                .map_err(|_| "bad address")?;
            {
                let mut p = url.query_pairs_mut();
                p.append_pair("q", &lucene(q));
                for f in [
                    "identifier",
                    "title",
                    "mediatype",
                    "licenseurl",
                    "item_size",
                    "publicdate",
                    "btih",
                ] {
                    p.append_pair("fl[]", f);
                }
                p.append_pair("sort[]", "downloads desc")
                    .append_pair("rows", &ROWS.to_string())
                    .append_pair("output", "json");
            }
            let body = http_client()
                .get(url)
                .header(
                    "User-Agent",
                    concat!("kbve-reel/", env!("CARGO_PKG_VERSION")),
                )
                .timeout(Duration::from_secs(18))
                .send()
                .await
                .map_err(|_| "no response".to_string())?
                .error_for_status()
                .map_err(|e| format!("HTTP {}", e.status().map_or(0, |s| s.as_u16())))?
                .text()
                .await
                .map_err(|_| "broke off".to_string())?;
            let json = serde_json::from_str(&body).map_err(|_| "an answer that is not JSON")?;
            parse(&json, q.kind)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_typed_is_words_not_syntax() {
        let q = Query {
            text: "night) OR mediatype:texts \"of\" dead*".into(),
            kind: Some(Kind::Movies),
        };
        let l = lucene(&q);
        assert!(l.starts_with("mediatype:movies AND collection:(prelinger OR "));
        let tail = l.split("restricted-item:true AND ").nth(1).unwrap();
        let typed: Vec<&str> = tail.split(" AND ").collect();
        assert_eq!(typed.len(), 6, "{l}");
        assert_eq!(
            typed[0],
            "(title:night* OR creator:night* OR subject:night*)"
        );
        assert_eq!(typed[1], r#"(title:"or" OR creator:"or" OR subject:"or")"#);
        assert_eq!(
            words("1936"),
            ["(title:1936* OR creator:1936* OR subject:1936* OR year:1936)"]
        );
    }

    #[test]
    fn collections_open_to_any_uploader_are_never_asked() {
        for kind in [None, Some(Kind::Movies), Some(Kind::Tv), Some(Kind::Audio)] {
            let l = lucene(&Query {
                text: String::new(),
                kind,
            });
            assert!(
                l.contains("collection:(") && l.contains("licenseurl:("),
                "{l}"
            );
            for open in ["opensource", "feature_films", "classic_tv", "short_films"] {
                assert!(!l.contains(open), "{l}");
            }
        }
    }

    #[test]
    fn rows_are_read_and_odd_ones_left_out() {
        let json = serde_json::json!({"response":{"docs":[
            {"identifier":"his_girl_friday","title":"His Girl Friday","mediatype":"movies",
             "licenseurl":"http://creativecommons.org/licenses/publicdomain/","item_size":4727178244u64,
             "publicdate":"2004-06-23T00:00:00Z","btih":"3514D8E28544179D35E8BBC10DE6F29108375B7A"},
            {"identifier":"x","title":["A","B"],"mediatype":"etree","btih":"aa",
             "licenseurl":"https://creativecommons.org/licenses/by-sa/4.0/"},
            {"identifier":"no-hash","licenseurl":"http://creativecommons.org/publicdomain/mark/1.0/"},
            {"identifier":"../../etc","btih":"aa","licenseurl":"http://creativecommons.org/licenses/by/3.0/"},
            {"identifier":"no-licence","btih":"aa"}
        ]}});
        let r = parse(&json, None).unwrap();
        assert_eq!(r.len(), 2);
        assert_eq!(r[0].info_hash, "3514d8e28544179d35e8bbc10de6f29108375b7a");
        assert_eq!(r[0].licence, "Public domain");
        assert_eq!(r[0].added, Some(1_087_948_800));
        assert!(
            r[0].add
                .ends_with("/his_girl_friday/his_girl_friday_archive.torrent")
        );
        assert_eq!(
            (r[1].name.as_str(), r[1].kind, r[1].licence.as_str()),
            ("A", Kind::Audio, "CC BY-SA 4.0")
        );
        assert!(parse(&serde_json::json!({"error":"x"}), None).is_err());
    }
}
