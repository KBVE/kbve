//! A listing and a category as schema.org data, and a category's top servers
//! as a plain list. The listing's own page is `page.rs`.

use serde_json::{Value, json};

use crate::listing::escape;

const SITE: &str = "https://discord.sh";

/// In the database's order: a listing's categories are 1-based indexes here.
const CATEGORIES: [(&str, &str); 12] = [
    ("gaming", "Gaming"),
    ("anime", "Anime & Manga"),
    ("music", "Music"),
    ("tech", "Technology"),
    ("art", "Art & Creative"),
    ("education", "Education"),
    ("social", "Social"),
    ("programming", "Programming"),
    ("memes", "Memes & Humor"),
    ("crypto", "Crypto & Finance"),
    ("roleplay", "Roleplay"),
    ("nsfw", "NSFW"),
];

/// The 1-based number the database gives a category, from its id.
pub fn category_number(id: &str) -> Option<usize> {
    CATEGORIES.iter().position(|(c, _)| *c == id).map(|i| i + 1)
}

pub fn category_label(id: &str) -> Option<&'static str> {
    CATEGORIES.iter().find(|(c, _)| *c == id).map(|(_, l)| *l)
}

/// Servers in a category have a page of their own; bots, and NSFW, filter
/// their directory instead.
pub fn category_href(id: &str, is_bot: bool) -> String {
    match (is_bot, id) {
        (true, _) => format!("/bots/?category={id}#directory"),
        (false, "nsfw") => format!("/?category={id}#directory"),
        _ => format!("/c/{id}/"),
    }
}

fn text<'a>(row: &'a Value, key: &str) -> Option<&'a str> {
    row.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

fn number(row: &Value, key: &str) -> Option<f64> {
    row.get(key).and_then(Value::as_f64)
}

pub fn categories(row: &Value) -> Vec<(&'static str, &'static str)> {
    row.get("categories")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_u64)
        .filter_map(|n| CATEGORIES.get((n as usize).checked_sub(1)?).copied())
        .collect()
}

/// An invite code is a Discord code, and nothing else gets into an href.
fn invite_url(code: &str) -> Option<String> {
    code.bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        .then(|| format!("https://discord.gg/{code}"))
}

fn https(url: Option<&str>) -> Option<&str> {
    url.filter(|u| u.starts_with("https://"))
}

pub fn thousands(n: f64) -> String {
    let digits = (n.max(0.0) as u64).to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

pub fn page_url(path_key: &str) -> String {
    format!("{SITE}/s/{path_key}")
}

/// schema.org for the listing and its place in the directory. Ratings are
/// reviews by discord.sh members, not the listing's own, so they may be shown.
pub fn structured(row: &Value, path_key: &str) -> String {
    let url = page_url(path_key);
    let name = text(row, "name").unwrap_or("Listing");
    let is_bot = text(row, "kind") == Some("bot");
    let mut entity = json!({
        "@context": "https://schema.org",
        "@type": if is_bot { "SoftwareApplication" } else { "Organization" },
        "name": name,
        "url": url,
    });
    let set = |entity: &mut Value, k: &str, v: Value| {
        entity
            .as_object_mut()
            .expect("an object")
            .insert(k.into(), v);
    };
    if let Some(d) = text(row, "summary") {
        set(&mut entity, "description", json!(d));
    }
    if let Some(icon) = https(text(row, "icon_url")) {
        set(
            &mut entity,
            if is_bot { "image" } else { "logo" },
            json!(icon),
        );
    }
    let same_as: Vec<String> = text(row, "invite_code")
        .and_then(invite_url)
        .into_iter()
        .chain(https(text(row, "website_url")).map(str::to_owned))
        .collect();
    if !same_as.is_empty() {
        set(&mut entity, "sameAs", json!(same_as));
    }
    if let (Some(avg), Some(count)) = (
        number(row, "rating_avg"),
        number(row, "rating_count").filter(|n| *n > 0.0),
    ) {
        set(
            &mut entity,
            "aggregateRating",
            json!({
                "@type": "AggregateRating",
                "ratingValue": (avg * 10.0).round() / 10.0,
                "ratingCount": count as u64,
                "bestRating": 5,
                "worstRating": 1,
            }),
        );
    }
    if is_bot {
        set(
            &mut entity,
            "applicationCategory",
            json!("CommunicationApplication"),
        );
        set(&mut entity, "operatingSystem", json!("Discord"));
        set(
            &mut entity,
            "offers",
            json!({ "@type": "Offer", "price": "0", "priceCurrency": "USD" }),
        );
    }

    let (home, home_label) = if is_bot {
        (format!("{SITE}/bots/"), "Bots")
    } else {
        (format!("{SITE}/"), "Servers")
    };
    let mut crumbs = vec![json!({ "name": home_label, "item": home })];
    if let Some((id, label)) = categories(row).first() {
        crumbs.push(json!({ "name": label, "item": format!("{SITE}{}", category_href(id, is_bot).trim_end_matches("#directory")) }));
    }
    crumbs.push(json!({ "name": name, "item": url }));
    let crumbs: Vec<Value> = crumbs
        .into_iter()
        .enumerate()
        .map(|(i, mut c)| {
            c["@type"] = json!("ListItem");
            c["position"] = json!(i + 1);
            c
        })
        .collect();
    let trail = json!({
        "@context": "https://schema.org",
        "@type": "BreadcrumbList",
        "itemListElement": crumbs,
    });

    // `<` would let a name close the script it sits in.
    let data = json!([entity, trail]).to_string().replace('<', "\\u003c");
    format!("<script type=\"application/ld+json\">{data}</script>")
}

/// The key a listing's page lives at: its slug once it has one.
pub fn path_key(row: &Value) -> Option<String> {
    text(row, "slug")
        .filter(|s| crate::listing::valid_key(s))
        .or_else(|| text(row, "listing_id").filter(|s| crate::listing::valid_key(s)))
        .map(str::to_owned)
}

/// A category's top servers as a plain ranked list.
pub fn category_list(label: &str, rows: &[Value]) -> String {
    let mut out = format!(
        "<section class=\"dsc-ssr-list\"><h2>Top {} servers this month</h2>",
        escape(label)
    );
    let listed: Vec<(String, &Value)> = rows
        .iter()
        .filter_map(|r| Some((path_key(r)?, r)))
        .collect();
    if listed.is_empty() {
        out.push_str(&format!(
            "<p>Nothing is listed in {} yet. <a href=\"/servers/submit/\">List yours</a> and it is first.</p>",
            escape(label)
        ));
    } else {
        out.push_str("<ol>");
        for (key, r) in listed {
            let name = text(r, "name").unwrap_or("Unnamed server");
            out.push_str(&format!("<li><a href=\"/s/{key}\">{}</a>", escape(name)));
            if let Some(summary) = text(r, "summary") {
                out.push_str(&format!(" <span>{}</span>", escape(summary)));
            }
            if let Some(n) = number(r, "member_count") {
                out.push_str(&format!(" <small>{} members</small>", thousands(n)));
            }
            out.push_str("</li>");
        }
        out.push_str("</ol>");
    }
    out.push_str("</section>");
    out
}

/// A category page as a collection of its servers, under the directory.
pub fn category_structured(id: &str, label: &str, rows: &[Value]) -> String {
    let url = format!("{SITE}/c/{id}/");
    let items: Vec<Value> = rows
        .iter()
        .filter_map(path_key)
        .enumerate()
        .map(|(i, key)| json!({ "@type": "ListItem", "position": i + 1, "url": page_url(&key) }))
        .collect();
    let data = json!([
        {
            "@context": "https://schema.org",
            "@type": "CollectionPage",
            "name": format!("{label} Discord servers"),
            "url": url,
            "mainEntity": { "@type": "ItemList", "itemListElement": items },
        },
        {
            "@context": "https://schema.org",
            "@type": "BreadcrumbList",
            "itemListElement": [
                { "@type": "ListItem", "position": 1, "name": "Servers", "item": format!("{SITE}/") },
                { "@type": "ListItem", "position": 2, "name": label, "item": url },
            ],
        },
    ])
    .to_string()
    .replace('<', "\\u003c");
    format!("<script type=\"application/ld+json\">{data}</script>")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn server() -> Value {
        json!({
            "listing_id": "900000000000000001",
            "kind": "server",
            "slug": "anime-lounge",
            "name": "Anime <Lounge>",
            "summary": "Watch along \"every\" Friday.",
            "icon_url": "https://cdn.discordapp.com/icons/1/a.png",
            "categories": [2, 7],
            "invite_code": "anime",
            "rating_avg": 4.5,
            "rating_count": 2,
            "website_url": "javascript:alert(1)",
        })
    }

    #[test]
    fn an_odd_invite_code_is_not_offered_as_the_server() {
        let mut row = server();
        row["invite_code"] = json!("x\" onclick=\"y");
        assert!(data(&structured(&row, "x"))[0].get("sameAs").is_none());
    }

    fn data(html: &str) -> Value {
        let json = html
            .strip_prefix("<script type=\"application/ld+json\">")
            .and_then(|s| s.strip_suffix("</script>"))
            .unwrap();
        serde_json::from_str(json).unwrap()
    }

    #[test]
    fn a_server_is_an_organization_with_its_rating() {
        let html = structured(&server(), "anime-lounge");
        assert!(!html.contains("<Lounge"));
        let d = data(&html);
        let org = &d[0];
        assert_eq!(org["@type"], "Organization");
        assert_eq!(org["name"], "Anime <Lounge>");
        assert_eq!(org["url"], "https://discord.sh/s/anime-lounge");
        assert_eq!(org["logo"], "https://cdn.discordapp.com/icons/1/a.png");
        assert_eq!(org["sameAs"], json!(["https://discord.gg/anime"]));
        assert_eq!(org["aggregateRating"]["ratingValue"], 4.5);
        assert_eq!(org["aggregateRating"]["ratingCount"], 2);
        let trail = &d[1]["itemListElement"];
        assert_eq!(trail[0]["item"], "https://discord.sh/");
        assert_eq!(trail[1]["name"], "Anime & Manga");
        assert_eq!(trail[2]["position"], 3);
    }

    #[test]
    fn a_bot_is_a_free_application_and_unrated_has_no_rating() {
        let row = json!({
            "kind": "bot",
            "name": "Helper",
            "rating_avg": null,
            "rating_count": 0,
            "categories": [],
        });
        let d = data(&structured(&row, "helper"));
        assert_eq!(d[0]["@type"], "SoftwareApplication");
        assert_eq!(d[0]["operatingSystem"], "Discord");
        assert_eq!(d[0]["offers"]["price"], "0");
        assert!(d[0].get("aggregateRating").is_none());
        assert_eq!(
            d[1]["itemListElement"][0]["item"],
            "https://discord.sh/bots/"
        );
    }

    #[test]
    fn a_name_cannot_close_the_script() {
        let row = json!({ "name": "</script><script>alert(1)</script>" });
        let html = structured(&row, "x");
        assert_eq!(html.matches("</script>").count(), 1);
        assert_eq!(data(&html)[0]["name"], "</script><script>alert(1)</script>");
    }

    #[test]
    fn a_category_lists_its_servers_by_their_pages() {
        let rows = [
            json!({ "listing_id": "1", "slug": "kbve", "name": "KBVE <3", "summary": "Hi", "member_count": 1622 }),
            json!({ "listing_id": "2", "slug": null, "name": "Two" }),
            json!({ "listing_id": "bad id", "name": "Skipped" }),
        ];
        let html = category_list("Technology", &rows);
        assert!(html.contains("<h2>Top Technology servers this month</h2>"));
        assert!(html.contains("<li><a href=\"/s/kbve\">KBVE &lt;3</a> <span>Hi</span> <small>1,622 members</small></li>"));
        assert!(html.contains("<a href=\"/s/2\">Two</a>"));
        assert!(!html.contains("Skipped"));

        let d = data(&category_structured("tech", "Technology", &rows));
        assert_eq!(d[0]["@type"], "CollectionPage");
        assert_eq!(d[0]["url"], "https://discord.sh/c/tech/");
        let items = &d[0]["mainEntity"]["itemListElement"];
        assert_eq!(items[0]["url"], "https://discord.sh/s/kbve");
        assert_eq!(items[1]["position"], 2);
        assert_eq!(items.as_array().unwrap().len(), 2);
    }

    #[test]
    fn an_empty_category_asks_for_a_listing() {
        let html = category_list("Roleplay", &[]);
        assert!(html.contains("Nothing is listed in Roleplay yet."));
        assert!(html.contains("href=\"/servers/submit/\""));
    }
}
