//! The threads our other sites' articles ask for. A caller only says when to look;
//! what to make is read from each site itself, so the call needs no key.

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use tokio::sync::Mutex;

use crate::compose::is_tag_slug;
use crate::forum::ForumService;
use crate::members::MemberService;
use crate::visibility::refusal_reason;

/// A site the forum posts for, and all it may ask for.
#[derive(Debug, Clone, Copy)]
pub struct Site {
    pub name: &'static str,
    /// Where its list is read; `FORUM_LIST_<NAME>` overrides it.
    pub list: &'static str,
    /// Every link in a thread starts with this.
    pub origin: &'static str,
    /// Where its articles are; a thread links to one.
    pub articles: &'static str,
    pub spaces: &'static [&'static str],
    pub posters: &'static [&'static str],
    /// On every thread of its own, and no other site's.
    pub tag: &'static str,
    /// What a list gone wrong can post before someone is needed.
    pub per_day: usize,
}

pub const SITES: &[Site] = &[Site {
    name: "cityvote",
    list: "http://cityvote-service.cityvote.svc.cluster.local:4321/forum.json",
    origin: "https://cityvote.com/",
    articles: "https://cityvote.com/stories/",
    spaces: &["civics", "markets", "tech", "lounge"],
    posters: &["h0lybyte"],
    tag: "cityvote",
    per_day: 20,
}];

const FETCH_TIMEOUT: Duration = Duration::from_secs(3);
const MAX_LIST_BYTES: usize = 512 * 1024;
const MAX_LISTED: usize = 500;
const MAX_NEW: usize = 5;
/// A run past this leaves the rest for the next, inside the request's timeout.
const RUN_FOR: Duration = Duration::from_secs(4);
/// Under the router's ten seconds, so a run that hangs is remembered as one.
const RUN_LIMIT: Duration = Duration::from_secs(8);
const DAY: Duration = Duration::from_secs(24 * 60 * 60);
const MIN_INTERVAL: Duration = Duration::from_secs(30);
const MAX_BODY: usize = 5000;
const MAX_TAGS: usize = 15;

#[derive(Debug, Clone, Deserialize)]
pub struct Listed {
    pub id: String,
    pub poster: String,
    pub space: String,
    #[serde(default)]
    pub also_in: Vec<String>,
    pub title: String,
    pub body: String,
    #[serde(default)]
    pub tags: Vec<String>,
}

#[derive(Deserialize)]
struct List {
    threads: Vec<serde_json::Value>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Refused {
    pub id: String,
    pub why: String,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
pub struct Report {
    pub posted: Vec<String>,
    pub there: usize,
    /// Removed, buried or in a closed space; left that way.
    pub hidden: Vec<String>,
    pub refused: Vec<Refused>,
    /// Still to make on the next run.
    pub left: usize,
    /// False when this is the last run's answer, asked again too soon.
    pub fresh: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SyncError {
    Busy,
    Failed,
}

#[derive(Default)]
struct Runs {
    last: Option<(Instant, Result<Report, SyncError>)>,
    made: Vec<Instant>,
}

/// One site's list, and when it was last read.
struct Feed {
    site: Site,
    others: Vec<Site>,
    list_url: String,
    client: reqwest::Client,
    runs: Mutex<Runs>,
}

pub struct Feeds(Vec<Feed>);

impl Feeds {
    pub fn from_env() -> Option<Self> {
        Self::new(SITES.iter().map(|site| {
            let key = format!("FORUM_LIST_{}", site.name.to_uppercase().replace('-', "_"));
            (*site, std::env::var(key).unwrap_or(site.list.to_string()))
        }))
    }

    pub fn new(sites: impl IntoIterator<Item = (Site, String)>) -> Option<Self> {
        let client = reqwest::Client::builder()
            .timeout(FETCH_TIMEOUT)
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .inspect_err(|e| tracing::error!("article lists client: {e}"))
            .ok()?;
        let sites: Vec<_> = sites.into_iter().collect();
        let others = |name| {
            let sites = sites.iter().map(|(site, _)| *site);
            sites.filter(|site| site.name != name).collect()
        };
        Some(Self(
            sites
                .iter()
                .map(|(site, list_url)| Feed {
                    site: *site,
                    others: others(site.name),
                    list_url: list_url.clone(),
                    client: client.clone(),
                    runs: Mutex::default(),
                })
                .collect(),
        ))
    }

    /// Every site at once, so one that hangs keeps none of the others waiting.
    pub async fn sync(
        &self,
        forum: &ForumService,
        members: &MemberService,
    ) -> Vec<(&'static str, Result<Report, SyncError>)> {
        futures_util::future::join_all(
            self.0
                .iter()
                .map(|f| async move { (f.site.name, f.sync(forum, members).await) }),
        )
        .await
    }

    #[cfg(test)]
    pub async fn already_made(&self, n: usize) {
        for f in &self.0 {
            f.runs.lock().await.made = vec![Instant::now(); n];
        }
    }
}

impl Feed {
    async fn sync(
        &self,
        forum: &ForumService,
        members: &MemberService,
    ) -> Result<Report, SyncError> {
        let Ok(mut runs) = self.runs.try_lock() else {
            return Err(SyncError::Busy);
        };
        if let Some((at, answer)) = &runs.last
            && at.elapsed() < MIN_INTERVAL
        {
            return answer.clone().map(|r| Report { fresh: false, ..r });
        }
        runs.made.retain(|at| at.elapsed() < DAY);
        // A caller who hangs up drops the run here, and the wait still holds.
        runs.last = Some((Instant::now(), Err(SyncError::Failed)));
        let Runs { last, made } = &mut *runs;
        let run = self.run(forum, members, made);
        let answer = tokio::time::timeout(RUN_LIMIT, run)
            .await
            .unwrap_or_else(|_| Err("ran out of time".into()))
            .map_err(|e| {
                tracing::warn!("{} articles: {e}", self.site.name);
                SyncError::Failed
            });
        *last = Some((Instant::now(), answer.clone()));
        answer
    }

    async fn run(
        &self,
        forum: &ForumService,
        members: &MemberService,
        made: &mut Vec<Instant>,
    ) -> Result<Report, String> {
        let started = Instant::now();
        let listed = self.list().await?;
        let mut report = Report {
            fresh: true,
            ..Report::default()
        };
        let mut good = Vec::new();
        let mut seen = HashSet::new();
        for entry in listed {
            let t: Listed = match serde_json::from_value(entry) {
                Ok(t) => t,
                Err(_) => {
                    report.refused.push(Refused {
                        id: String::new(),
                        why: "it is not a thread".into(),
                    });
                    continue;
                }
            };
            let why = problem(&t, &self.site, &self.others)
                .or_else(|| (!seen.insert(t.id.clone())).then(|| "listed twice".to_string()));
            match why {
                None => good.push(t),
                Some(why) => report.refused.push(Refused {
                    id: t.id.chars().take(40).collect(),
                    why,
                }),
            }
        }

        let ids: Vec<String> = good.iter().map(|t| t.id.clone()).collect();
        let known = forum.threads_by_ids(&ids).await?;
        let mut posters = HashMap::new();
        for t in good {
            let full = report.posted.len() >= MAX_NEW || made.len() >= self.site.per_day;
            match known.get(&t.id) {
                Some(thread) if self.is_anothers(&thread.body) => {
                    report.refused.push(Refused {
                        id: t.id,
                        why: "its id is another site's thread".into(),
                    });
                }
                Some(thread) if thread.readable => report.there += 1,
                Some(_) => report.hidden.push(t.id),
                None if full || started.elapsed() > RUN_FOR => {
                    report.left += 1;
                }
                None => match publish(forum, members, &mut posters, &t).await {
                    Ok(answer) if answer == "posted" => {
                        made.push(Instant::now());
                        report.posted.push(t.id);
                    }
                    Ok(answer) if answer == "there" => report.there += 1,
                    Ok(_) => report.hidden.push(t.id),
                    Err(why) => report.refused.push(Refused { id: t.id, why }),
                },
            }
        }
        Ok(report)
    }

    /// A body its author has edited may link anywhere; another site's has its
    /// link and not this one's.
    fn is_anothers(&self, body: &str) -> bool {
        !body.contains(self.site.articles) && self.others.iter().any(|o| body.contains(o.articles))
    }

    async fn list(&self) -> Result<Vec<serde_json::Value>, String> {
        let res = self
            .client
            .get(&self.list_url)
            .send()
            .await
            .map_err(|e| format!("article list: {e}"))?;
        if !res.status().is_success() {
            return Err(format!("article list answered {}", res.status()));
        }
        let mut body = Vec::new();
        let mut chunks = res.bytes_stream();
        while let Some(chunk) = chunks.next().await {
            let chunk = chunk.map_err(|e| format!("article list: {e}"))?;
            if body.len() + chunk.len() > MAX_LIST_BYTES {
                return Err("article list is too large".into());
            }
            body.extend_from_slice(&chunk);
        }
        let list: List = serde_json::from_slice(&body).map_err(|e| format!("article list: {e}"))?;
        if list.threads.len() > MAX_LISTED {
            return Err("article lists too many threads".into());
        }
        Ok(list.threads)
    }
}

async fn publish(
    forum: &ForumService,
    members: &MemberService,
    posters: &mut HashMap<String, String>,
    t: &Listed,
) -> Result<String, String> {
    let failed = |what: &str, e: String| {
        tracing::warn!("article {}: {what}: {e}", t.id);
        what.to_string()
    };
    let author = match posters.get(&t.poster) {
        Some(id) => id.clone(),
        None => {
            let id = members
                .id_by_username(&t.poster)
                .await
                .map_err(|e| failed("the poster could not be looked up", e))?
                .ok_or("there is no account by the poster's name")?;
            posters.insert(t.poster.clone(), id.clone());
            id
        }
    };
    let space = space_id(forum, &t.space).await?;
    let mut also = Vec::new();
    for slug in &t.also_in {
        also.push(space_id(forum, slug).await?);
    }
    let slugs = crate::compose::tag_slugs(Some(&t.space), &t.tags, &[]);
    let tags = forum
        .resolve_or_create_tag_slugs(&slugs, &author)
        .await
        .map_err(|e| failed("its tags could not be made", e))?;
    forum
        .publish_thread(&t.id, &author, &space, &t.title, &t.body, &tags, &also)
        .await
        .map_err(|e| {
            tracing::warn!("article {}: {e}", t.id);
            refusal_reason(&e)
        })
}

async fn space_id(forum: &ForumService, slug: &str) -> Result<String, String> {
    match forum.get_space_by_slug(slug).await {
        Ok(Some(s)) => Ok(s.id),
        Ok(None) => Err(format!("the space {slug} is not open")),
        Err(e) => {
            tracing::warn!("articles: space {slug}: {e}");
            Err("its space could not be looked up".into())
        }
    }
}

/// Why a listed thread is not made. The site is ours, but what it lists is
/// posted under a member's name, so it is held to what an article's thread is.
fn problem(t: &Listed, site: &Site, others: &[Site]) -> Option<String> {
    let hex = |s: &str| {
        s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    };
    let title = t.title.trim().chars().count();
    let spaces: Vec<&String> = std::iter::once(&t.space).chain(&t.also_in).collect();
    let why = if t.id.len() != 32 || !hex(&t.id) {
        "its id is not 32 lowercase hex digits"
    } else if !site.posters.contains(&t.poster.as_str()) {
        "its poster is not an approved one"
    } else if !spaces.iter().all(|s| site.spaces.contains(&s.as_str())) {
        "it names a space its articles do not go in"
    } else if spaces.iter().collect::<HashSet<_>>().len() != spaces.len() {
        "it names a space twice"
    } else if t.also_in.len() > 2 {
        "it is listed in too many spaces"
    } else if !(3..=180).contains(&title) || t.title.chars().any(unseen) {
        "its title is too short, too long or not plain"
    } else if t.body.chars().any(|c| c != '\n' && unseen(c)) {
        "its text is not plain"
    } else if t.body.len() > MAX_BODY {
        "its text is too long"
    } else if !t.body.contains(&format!("]({}", site.articles)) {
        "it does not link to its article"
    } else if !links_home(&t.body, site.origin) {
        "it links somewhere other than its own site"
    } else if t.tags.len() > MAX_TAGS || !t.tags.iter().all(|s| is_tag_slug(s)) {
        "its tags are not tags"
    } else if !t.tags.iter().any(|s| s == site.tag) {
        "it does not have its site's tag"
    } else if t
        .tags
        .iter()
        .any(|s| others.iter().any(|o| s.eq_ignore_ascii_case(o.tag)))
    {
        "it has another site's tag"
    } else {
        return None;
    };
    Some(why.to_string())
}

/// Characters that hide text or turn it around.
fn unseen(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{ad}' | '\u{61c}' | '\u{180e}' | '\u{200b}' | '\u{200e}' | '\u{200f}'
            | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}')
}

/// Every address in the text is on the site. Anything that could be a link
/// another way -- an image, a reference, an autolink, HTML -- is not allowed.
fn links_home(body: &str, origin: &str) -> bool {
    let after = |mark: &str| {
        body.match_indices(mark)
            .all(|(i, _)| body[i + mark.len()..].starts_with(origin))
    };
    after("](")
        && body
            .match_indices("://")
            .all(|(i, _)| body[..i].ends_with("https") && body[i - 5..].starts_with(origin))
        && !["![", "]:", "][", "<", "\\"]
            .iter()
            .any(|bad| body.contains(bad))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn listed() -> Listed {
        Listed {
            id: "01a20e661d8f523d62bd13234c2295e0".into(),
            poster: "h0lybyte".into(),
            space: "markets".into(),
            also_in: vec!["tech".into()],
            title: "A story".into(),
            body: "**Words.**\n\n[Read the story on CityVote](https://cityvote.com/stories/a/)"
                .into(),
            tags: vec!["cityvote".into(), "economy".into()],
        }
    }

    fn why(change: impl FnOnce(&mut Listed)) -> String {
        let mut t = listed();
        change(&mut t);
        problem(&t, &SITES[0], &[]).unwrap_or_default()
    }

    #[test]
    fn a_site_is_held_to_its_own_rules_only() {
        let other = Site {
            name: "other",
            origin: "https://other.example/",
            articles: "https://other.example/posts/",
            spaces: &["gaming"],
            posters: &["someone"],
            tag: "other",
            ..SITES[0]
        };
        assert!(problem(&listed(), &other, &SITES[..1]).is_some());
        let mut t = listed();
        t.poster = "someone".into();
        assert!(problem(&t, &other, &SITES[..1]).unwrap().contains("space"));
        t.space = "gaming".into();
        t.also_in.clear();
        assert!(
            problem(&t, &other, &SITES[..1])
                .unwrap()
                .contains("article")
        );
        t.body = "x [Read](https://other.example/posts/a/)".into();
        assert!(problem(&t, &other, &SITES[..1]).unwrap().contains("tag"));
        t.tags = vec!["other".into()];
        assert_eq!(problem(&t, &other, &SITES[..1]), None);
        t.tags.push("CityVote".into());
        assert!(
            problem(&t, &other, &SITES[..1])
                .unwrap()
                .contains("another site's tag")
        );
        t.tags.pop();
        t.body.push_str(" [x](https://cityvote.com/stories/a/)");
        assert!(
            problem(&t, &other, &SITES[..1])
                .unwrap()
                .contains("its own site")
        );
    }

    #[test]
    fn every_site_is_set_out_whole() {
        let unique = |of: fn(&Site) -> &str| {
            SITES.iter().map(of).collect::<HashSet<_>>().len() == SITES.len()
        };
        assert!(unique(|s| s.name) && unique(|s| s.origin) && unique(|s| s.tag));
        let host_is_plain = |host: &str| {
            host.contains('.')
                && host.split('.').all(crate::visibility::is_name_slug)
                && host.ends_with(|c: char| c.is_ascii_lowercase())
        };
        for s in SITES {
            assert!(crate::visibility::is_name_slug(s.name));
            let list = reqwest::Url::parse(s.list).unwrap();
            assert_eq!(list.scheme(), "http");
            let host = list.host_str().unwrap();
            assert!(host_is_plain(host) && host.ends_with(".svc.cluster.local"));
            let host = s.origin.strip_prefix("https://").unwrap();
            assert!(
                host_is_plain(host.strip_suffix('/').unwrap()),
                "{}",
                s.origin
            );
            assert!(s.articles.starts_with(s.origin) && s.articles.ends_with('/'));
            assert!(crate::visibility::is_name_slug(s.tag) && !s.spaces.contains(&s.tag));
            assert!(!s.spaces.is_empty() && !s.posters.is_empty());
            assert!(
                s.spaces
                    .iter()
                    .chain(s.posters)
                    .all(|x| crate::visibility::is_name_slug(x))
            );
            assert!((1..=100).contains(&s.per_day));
        }
    }

    #[test]
    fn an_article_is_taken_as_listed() {
        assert_eq!(why(|_| ()), "");
    }

    #[test]
    fn plain_prose_is_taken() {
        assert_eq!(
            why(|t| t
                .body
                .push_str(" AT&T &lt;5% (see). Awww. \u{1f468}\u{200d}\u{1f469}")),
            ""
        );
    }

    #[test]
    fn what_an_article_is_not_is_refused() {
        for id in [
            "",
            "abc",
            "01A20E661D8F523D62BD13234C2295E0",
            "01a20e661d8f523d62bd13234c2295e",
            "01a20e66-1d8f-523d-62bd-13234c2295e0",
        ] {
            assert!(why(|t| t.id = id.into()).contains("32 lowercase"), "{id}");
        }
        assert!(why(|t| t.poster = "someone".into()).contains("poster"));
        assert!(why(|t| t.poster = "H0LYBYTE".into()).contains("poster"));
        assert!(why(|t| t.space = "announcements".into()).contains("do not go in"));
        assert!(why(|t| t.also_in = vec!["graveyard".into()]).contains("do not go in"));
        assert!(why(|t| t.also_in = vec!["markets".into()]).contains("twice"));
        assert!(
            why(|t| t.also_in = vec!["tech".into(), "civics".into(), "lounge".into()])
                .contains("too many")
        );
        assert!(why(|t| t.title = " a ".into()).contains("title"));
        assert!(why(|t| t.title = "a\u{0}bcd".into()).contains("title"));
        assert!(why(|t| t.title = "abc\u{202e}def".into()).contains("title"));
        assert!(why(|t| t.title = "abc\u{200b}def".into()).contains("title"));
        assert!(why(|t| t.body.push('\u{2066}')).contains("not plain"));
        assert!(why(|t| t.tags = vec!["cityvote".into(); 16]).contains("tags"));
        assert!(why(|t| t.title = "x".repeat(181)).contains("title"));
        assert!(why(|t| t.body = "no link".into()).contains("link to its article"));
        assert!(why(|t| t.body.push_str(&"x".repeat(MAX_BODY))).contains("too long"));
        assert!(why(|t| t.tags = vec!["economy".into()]).contains("site's tag"));
        assert!(why(|t| t.tags.push("not a tag".into())).contains("tags"));
    }

    #[test]
    fn only_links_to_cityvote_are_taken() {
        for more in [
            "[x](https://evil.example/)",
            "[x](https://cityvote.com.evil.example/)",
            "[x](https://cityvote.com@evil.example/)",
            "[x](//evil.example)",
            "[x](/forum/t/1)",
            "[x](javascript:alert(1))",
            "[x]( https://cityvote.com/)",
            "http://cityvote.com/",
            "https://evil.example",
            "![x](https://cityvote.com/a.png)",
            "[x][1]\n\n[1]: https://cityvote.com/",
            "<https://cityvote.com/>",
            "<b>x</b>",
            "[x\\](https://cityvote.com/",
            "[x](https&#58;//evil.example)",
            "HTTPS://evil.example",
            "[x](https://cityvote.com/https://evil.example)",
        ] {
            assert!(
                why(|t| t.body.push_str(&format!("\n\n{more}"))).contains("somewhere other"),
                "{more}"
            );
        }
    }
}
