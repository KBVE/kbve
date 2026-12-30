//! A new thread, whoever is writing it: the compose page, the BBS, a game
//! server posting news. Every path builds a `NewThread`, so a rule added here
//! holds for all of them, and the RPC's own checks are a backstop rather than
//! the first thing a caller hears from.

use serde_json::Value;

/// `forum.thread_type`. Checked here so a typo is a field error naming the
/// field, not a Postgres enum cast echoed back.
pub const THREAD_TYPES: &[&str] = &[
    "discussion",
    "question",
    "announcement",
    "marketplace",
    "auction",
    "poll",
    "guide",
    "lfg",
    "showcase",
    "bug_report",
    "asset",
    "status",
    "megathread",
];

/// The RPC's ceiling; explicit tags and body hashtags share it.
pub const MAX_TAGS: usize = 20;
/// `type_data` is structured state (poll options, an auction's terms), not a
/// second body.
pub const MAX_TYPE_DATA_BYTES: usize = 8 * 1024;
/// `forum.settings`' own ceiling. The live cap is a row there, and only the
/// RPC reads it, so the two cannot disagree.
pub const MAX_LISTINGS_CEILING: usize = 10;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SpaceRef {
    Id(String),
    Slug(String),
}

#[derive(Debug, Clone)]
pub struct NewThread {
    pub space: SpaceRef,
    pub title: String,
    pub body: String,
    pub thread_type: String,
    pub type_data: Value,
    /// Explicit tags, added to whatever hashtags the body carries.
    pub tags: Vec<String>,
    pub slug: Option<String>,
    pub locale: Option<String>,
    pub nsfw: bool,
    /// Spaces it is listed in beyond `space`, its home.
    pub also_in: Vec<SpaceRef>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldError {
    pub field: &'static str,
    pub message: String,
}

impl std::fmt::Display for FieldError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.field, self.message)
    }
}

/// The hashtag grammar of `kbve::markdown`, so `#news` and `tags: ["news"]`
/// name the same tag.
pub fn is_tag_slug(s: &str) -> bool {
    let b = s.as_bytes();
    (1..=50).contains(&b.len())
        && b[0].is_ascii_alphanumeric()
        && b.iter().all(|c| c.is_ascii_alphanumeric() || *c == b'-')
}

/// What `/forum/t/{slug}` can address without being mistaken for an id.
fn is_thread_slug(s: &str) -> bool {
    let b = s.as_bytes();
    (3..=160).contains(&b.len())
        && b.iter()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'-')
        && b[0] != b'-'
        && b[b.len() - 1] != b'-'
        && !crate::forum::looks_like_thread_id(s)
}

/// `en`, `en-US`, `pt-BR`: a language and an optional region, within the
/// column's ten characters.
fn is_locale(s: &str) -> bool {
    let mut parts = s.split('-');
    let lang = parts.next().unwrap_or("");
    let region = parts.next();
    parts.next().is_none()
        && (2..=3).contains(&lang.len())
        && lang.bytes().all(|c| c.is_ascii_lowercase())
        && region.is_none_or(|r| {
            (2..=4).contains(&r.len()) && r.bytes().all(|c| c.is_ascii_alphanumeric())
        })
}

impl NewThread {
    /// Every problem at once, so a caller fixes its payload in one round.
    pub fn validate(&self) -> Result<(), Vec<FieldError>> {
        let mut errors = Vec::new();
        let mut fail =
            |field: &'static str, message: String| errors.push(FieldError { field, message });

        match &self.space {
            SpaceRef::Id(id) if !crate::forum::is_uuid(id) => {
                fail("space_id", "not a valid UUID".into())
            }
            SpaceRef::Slug(s) if s.is_empty() => fail("space", "required".into()),
            _ => {}
        }
        if let Some(message) = listing_problem(&self.space, &self.also_in) {
            fail("also_in", message);
        }
        let title_len = self.title.trim().chars().count();
        if !(3..=180).contains(&title_len) {
            fail("title", "must be 3 to 180 characters".into());
        }
        if self.body.trim().is_empty() {
            fail("body", "required".into());
        }
        if !THREAD_TYPES.contains(&self.thread_type.as_str()) {
            fail(
                "thread_type",
                format!("must be one of {}", THREAD_TYPES.join(", ")),
            );
        }
        if !self.type_data.is_object() {
            fail("type_data", "must be an object".into());
        } else if self.type_data.to_string().len() > MAX_TYPE_DATA_BYTES {
            fail(
                "type_data",
                format!("must be at most {MAX_TYPE_DATA_BYTES} bytes"),
            );
        }
        if let Some(bad) = self.tags.iter().find(|t| !is_tag_slug(t)) {
            fail(
                "tags",
                format!("'{bad}' is not a tag: letters, digits and dashes, 1 to 50"),
            );
        }
        if self.tags.len() > MAX_TAGS {
            fail("tags", format!("at most {MAX_TAGS}"));
        }
        if let Some(slug) = &self.slug
            && !is_thread_slug(slug)
        {
            fail(
                "slug",
                "lowercase letters, digits and inner dashes, 3 to 160".into(),
            );
        }
        if let Some(locale) = &self.locale
            && !is_locale(locale)
        {
            fail(
                "locale",
                "a language with an optional region, like en-US".into(),
            );
        }
        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors)
        }
    }

    /// The space's own tag, then explicit tags, then the body's hashtags,
    /// deduplicated and capped, so a long post's hashtags cannot crowd out the
    /// tags a caller chose.
    pub fn tag_slugs(&self, space: Option<&str>, hashtags: &[String]) -> Vec<String> {
        tag_slugs(space, &self.tags, hashtags)
    }
}

/// What can be told without the database: the forum's ceiling, no space
/// twice, and not the thread's own home.
pub fn listing_problem(home: &SpaceRef, also_in: &[SpaceRef]) -> Option<String> {
    if also_in.len() > MAX_LISTINGS_CEILING {
        return Some(format!("at most {MAX_LISTINGS_CEILING}"));
    }
    for (i, space) in also_in.iter().enumerate() {
        match space {
            SpaceRef::Id(id) if !crate::forum::is_uuid(id) => {
                return Some(format!("'{id}' is not a valid UUID"));
            }
            SpaceRef::Slug(s) if !crate::visibility::is_name_slug(s) => {
                return Some(format!("'{s}' is not a space"));
            }
            _ => {}
        }
        if space == home {
            return Some("a thread is not listed in its own space".into());
        }
        if also_in[..i].contains(space) {
            return Some("a space is listed once".into());
        }
    }
    None
}

/// Also what a preview shows the author, so its chips are the tags they get.
pub fn tag_slugs(space: Option<&str>, explicit: &[String], hashtags: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let named = explicit.iter().chain(hashtags).map(String::as_str);
    for t in space.into_iter().chain(named) {
        let t = t.to_ascii_lowercase();
        if !out.contains(&t) {
            out.push(t);
        }
    }
    out.truncate(MAX_TAGS);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn thread() -> NewThread {
        NewThread {
            space: SpaceRef::Slug("news".into()),
            title: "Patch 0.4".into(),
            body: "Notes".into(),
            thread_type: "announcement".into(),
            type_data: json!({}),
            tags: vec!["patch-notes".into()],
            slug: None,
            locale: None,
            nsfw: false,
            also_in: Vec::new(),
        }
    }

    fn fields(t: &NewThread) -> Vec<&'static str> {
        t.validate()
            .err()
            .unwrap_or_default()
            .iter()
            .map(|e| e.field)
            .collect()
    }

    #[test]
    fn a_well_formed_thread_passes() {
        assert!(thread().validate().is_ok());
        let mut t = thread();
        t.space = SpaceRef::Id("0b9e5b0a-0f3c-4d77-8e1f-2c4b6a8d0e13".into());
        t.slug = Some("patch-0-4".into());
        t.locale = Some("en-US".into());
        t.type_data = json!({"build": "0.4.0"});
        assert!(t.validate().is_ok());
    }

    #[test]
    fn every_bad_field_is_named_at_once() {
        let t = NewThread {
            space: SpaceRef::Id("nope".into()),
            title: "hi".into(),
            body: "  ".into(),
            thread_type: "news".into(),
            type_data: json!([1]),
            tags: vec!["#bad".into()],
            slug: Some("Has Spaces".into()),
            locale: Some("english".into()),
            nsfw: false,
            also_in: vec![SpaceRef::Slug("Not A Space".into())],
        };
        assert_eq!(
            fields(&t),
            [
                "space_id",
                "also_in",
                "title",
                "body",
                "thread_type",
                "type_data",
                "tags",
                "slug",
                "locale"
            ]
        );
    }

    #[test]
    fn a_listing_is_checked_for_what_needs_no_database() {
        let with = |also_in: Vec<SpaceRef>| {
            let mut t = thread();
            t.also_in = also_in;
            fields(&t)
        };
        let gaming = || SpaceRef::Slug("gaming".into());
        assert!(with(vec![gaming(), SpaceRef::Slug("support".into())]).is_empty());
        assert_eq!(with(vec![SpaceRef::Slug("news".into())]), ["also_in"]);
        assert_eq!(with(vec![gaming(), gaming()]), ["also_in"]);
        assert_eq!(with(vec![SpaceRef::Id("nope".into())]), ["also_in"]);
        assert_eq!(
            with(
                (0..=MAX_LISTINGS_CEILING)
                    .map(|i| SpaceRef::Slug(format!("s{i}")))
                    .collect()
            ),
            ["also_in"]
        );
    }

    #[test]
    fn a_slug_that_reads_as_an_id_is_refused() {
        let mut t = thread();
        t.slug = Some("a".repeat(26));
        assert_eq!(fields(&t), ["slug"]);
        t.slug = Some("-edge".into());
        assert_eq!(fields(&t), ["slug"]);
    }

    #[test]
    fn type_data_is_bounded() {
        let mut t = thread();
        t.type_data = json!({"blob": "x".repeat(MAX_TYPE_DATA_BYTES)});
        assert_eq!(fields(&t), ["type_data"]);
    }

    #[test]
    fn explicit_tags_come_first_and_the_total_is_capped() {
        let mut t = thread();
        t.tags = vec!["news".into(), "patch".into()];
        let hashtags: Vec<String> = (0..30).map(|i| format!("h{i}")).collect();
        let hashtags = [vec!["patch".to_string()], hashtags].concat();
        let slugs = t.tag_slugs(None, &hashtags);
        assert_eq!(&slugs[..3], ["news", "patch", "h0"]);
        assert_eq!(slugs.len(), MAX_TAGS);
        let slugs = t.tag_slugs(Some("gaming"), &hashtags);
        assert_eq!(&slugs[..4], ["gaming", "news", "patch", "h0"]);
        assert_eq!(slugs.len(), MAX_TAGS);
    }

    #[test]
    fn a_space_named_among_the_tags_is_not_repeated() {
        let mut t = thread();
        t.tags = vec!["rust".into(), "Tech".into()];
        assert_eq!(
            t.tag_slugs(Some("tech"), &["tech".into()]),
            ["tech", "rust"]
        );
    }

    #[test]
    fn tag_grammar_matches_the_hashtag_scanner() {
        for ok in ["a", "rust", "patch-notes", "v2", "A1"] {
            assert!(is_tag_slug(ok), "{ok}");
        }
        for bad in ["", "-x", "has space", "#x", "under_score", &"x".repeat(51)] {
            assert!(!is_tag_slug(bad), "{bad}");
        }
    }

    #[test]
    fn locales_are_language_and_region() {
        for ok in ["en", "en-US", "pt-BR", "zh-Hant", "fil"] {
            assert!(is_locale(ok), "{ok}");
        }
        for bad in ["", "EN", "english", "en-US-x", "e"] {
            assert!(!is_locale(bad), "{bad}");
        }
    }
}
