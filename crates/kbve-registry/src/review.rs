//! Which item rows are owed a going over by hand, by their `reviewed` day.

use std::path::Path;

use kbve_proto::kbve::item::v1::{Item, ItemRegistry};

/// The day a row carries until someone has gone over it.
pub const NEVER: &str = "2024-01-01";
/// What `img` paths are under.
const PUBLIC: &str = "apps/kbve/web/public";

/// Whether this is a day written as `2026-12-24`, so that days sort as text.
pub fn is_day(day: &str) -> bool {
    let shaped = day.len() == 10
        && day.bytes().enumerate().all(|(i, b)| match i {
            4 | 7 => b == b'-',
            _ => b.is_ascii_digit(),
        });
    shaped && ("01"..="12").contains(&&day[5..7]) && ("01"..="31").contains(&&day[8..])
}

/// The rows last gone over on `before` or earlier, the longest ago first; only those tagged `tag`, if one is given.
pub fn due<'a>(items: &'a ItemRegistry, tag: Option<&str>, before: &str) -> Vec<&'a Item> {
    let mut due: Vec<&Item> = items
        .items
        .iter()
        .filter(|item| day(item) <= before)
        .filter(|item| tag.is_none_or(|tag| item.tags.iter().any(|t| t == tag)))
        .collect();
    due.sort_by_key(|item| (day(item), item.r#ref.as_str()));
    due
}

/// The rows that are due, one to a line, and whether each has its picture.
pub fn list(items: &ItemRegistry, root: &Path, tag: Option<&str>, before: &str) -> String {
    let due = due(items, tag, before);
    let mut lines: Vec<String> = due
        .iter()
        .map(|item| {
            let art = match item.img.as_deref() {
                None => "no picture",
                Some(img)
                    if img.starts_with('/') && !root.join(PUBLIC).join(&img[1..]).is_file() =>
                {
                    "picture file missing"
                }
                Some(_) => "has a picture",
            };
            format!("{}  {:<32} {art}", day(item), item.r#ref)
        })
        .collect();
    lines.push(format!("{} to review", due.len()));
    lines.join("\n")
}

fn day(item: &Item) -> &str {
    item.reviewed.as_deref().unwrap_or(NEVER)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(slug: &str, reviewed: Option<&str>, tag: &str) -> Item {
        Item {
            r#ref: slug.into(),
            reviewed: reviewed.map(str::to_string),
            tags: vec![tag.into()],
            ..Default::default()
        }
    }

    #[test]
    fn a_day_is_written_one_way() {
        assert!(is_day("2026-12-24"));
        for not in [
            "2026-13-01",
            "2026-12-32",
            "2026-00-10",
            "24-12-2026",
            "2026-12-4",
            "soon",
            "",
        ] {
            assert!(!is_day(not), "{not}");
        }
    }

    #[test]
    fn what_was_never_gone_over_is_due_and_the_oldest_comes_first() {
        let items = ItemRegistry {
            items: vec![
                item("bread", Some("2026-12-24"), "food"),
                item("coal", Some(NEVER), "ore"),
                item("apple", None, "food"),
                item("ruby", Some("2026-02-01"), "ore"),
            ],
            ..Default::default()
        };
        let refs = |tag, before| -> Vec<&str> {
            due(&items, tag, before)
                .iter()
                .map(|i| i.r#ref.as_str())
                .collect()
        };
        assert_eq!(refs(None, NEVER), ["apple", "coal"]);
        assert_eq!(refs(Some("ore"), "2026-06-01"), ["coal", "ruby"]);
    }
}
