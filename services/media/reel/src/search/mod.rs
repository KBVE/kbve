//! One search over many sources. A source is one implementation of [`Source`] in
//! [`sources`]; nothing else knows which there are. The shape, the merging and
//! the order are torlink's (MIT, bairon.dev).

pub mod archive;
pub mod catalogue;
pub mod swarm;

use std::collections::{BTreeMap, HashMap};
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const CACHE_FOR: Duration = Duration::from_secs(300);
const CACHED: usize = 100;
pub const DEADLINE: Duration = Duration::from_secs(20);
/// Peer counts are a nicety: a slow tracker does not hold the answer up.
pub const COUNT_DEADLINE: Duration = Duration::from_secs(4);
const COUNTED: usize = 5000;
pub const MAX_QUERY: usize = 200;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Movies,
    Tv,
    Audio,
}

impl std::str::FromStr for Kind {
    type Err = ();
    fn from_str(s: &str) -> Result<Self, ()> {
        match s {
            "movies" => Ok(Self::Movies),
            "tv" => Ok(Self::Tv),
            "audio" => Ok(Self::Audio),
            _ => Err(()),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Query {
    pub text: String,
    /// None for everything a source has.
    pub kind: Option<Kind>,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct Found {
    pub info_hash: String,
    pub name: String,
    pub source: &'static str,
    pub kind: Kind,
    pub size: u64,
    /// None where neither the source nor a tracker could say, which is not none.
    pub seeders: Option<u32>,
    pub leechers: Option<u32>,
    /// Whether it also comes over the web, peers or not.
    pub web: bool,
    /// Unix seconds.
    pub added: Option<i64>,
    pub licence: String,
    /// Where it is described.
    pub page: String,
    /// What to give `POST /torrents`.
    pub add: String,
}

pub type Answer = Result<Vec<Found>, String>;
pub type Asking<'a> = Pin<Box<dyn Future<Output = Answer> + Send + 'a>>;

pub trait Source: Send + Sync {
    /// Short, unique and stable.
    fn id(&self) -> &'static str;
    fn label(&self) -> &'static str;
    fn kinds(&self) -> &'static [Kind];
    fn search<'a>(&'a self, q: &'a Query) -> Asking<'a>;
}

/// Adding a source is a module and a line here.
pub fn sources() -> Vec<Arc<dyn Source>> {
    vec![
        Arc::new(archive::Archive::default()),
        Arc::new(catalogue::OpenFilms),
    ]
}

#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct Outcome {
    pub label: &'static str,
    pub ok: bool,
    pub count: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct Document {
    pub query: String,
    pub kind: Option<Kind>,
    pub count: usize,
    pub sources: BTreeMap<&'static str, Outcome>,
    pub results: Vec<Found>,
}

type Cached = HashMap<(&'static str, Option<Kind>, String), (Instant, Vec<Found>)>;
type Counted = HashMap<String, (Instant, swarm::Peers)>;

#[derive(Clone)]
pub struct Search {
    sources: Arc<Vec<Arc<dyn Source>>>,
    cache: Arc<Mutex<Cached>>,
    deadline: Duration,
    counters: Arc<Vec<Arc<dyn swarm::Counter>>>,
    counted: Arc<Mutex<Counted>>,
    count_deadline: Duration,
}

impl Search {
    /// `only` names the sources to use; empty is all of them.
    pub fn new(sources: Vec<Arc<dyn Source>>, only: &[String]) -> Self {
        let wanted = |id: &str| only.is_empty() || only.iter().any(|o| o == id);
        Self {
            sources: Arc::new(sources.into_iter().filter(|s| wanted(s.id())).collect()),
            cache: Arc::default(),
            deadline: DEADLINE,
            counters: Arc::default(),
            counted: Arc::default(),
            count_deadline: COUNT_DEADLINE,
        }
    }

    /// Trackers to ask for each result's seeders and leechers.
    pub fn counting(mut self, counters: Vec<Arc<dyn swarm::Counter>>) -> Self {
        self.counters = Arc::new(counters);
        self
    }

    pub async fn run(&self, q: &Query) -> Document {
        let chosen = self
            .sources
            .iter()
            .filter(|s| q.kind.is_none_or(|k| s.kinds().contains(&k)));
        let mut asked = tokio::task::JoinSet::new();
        for s in chosen {
            let (this, s, q) = (self.clone(), s.clone(), q.clone());
            asked.spawn(async move {
                let answer = match tokio::time::timeout(this.deadline, this.ask(&*s, &q)).await {
                    Ok(a) => a,
                    Err(_) => Err(format!("no answer in {} s", this.deadline.as_secs())),
                };
                (s, answer)
            });
        }
        let mut outcomes = BTreeMap::new();
        let mut all = Vec::new();
        while let Some(done) = asked.join_next().await {
            let Ok((s, answer)) = done else { continue };
            let outcome = Outcome {
                label: s.label(),
                ok: answer.is_ok(),
                count: answer.as_ref().map_or(0, Vec::len),
                error: answer.as_ref().err().cloned(),
            };
            if let Some(e) = &outcome.error {
                tracing::warn!(event = "search_source_failed", source = s.id(), error = %e, "search source failed");
            }
            outcomes.insert(s.id(), outcome);
            all.extend(answer.unwrap_or_default());
        }
        let mut results = dedupe(all);
        self.count(&mut results).await;
        let results = order(results, &q.text);
        Document {
            query: q.text.clone(),
            kind: q.kind,
            count: results.len(),
            sources: outcomes,
            results,
        }
    }

    /// Each result's swarm, from every tracker at once, the largest count kept.
    /// Once any tracker has answered, one that none of them knows has no peers.
    async fn count(&self, found: &mut [Found]) {
        if self.counters.is_empty() || found.is_empty() {
            return;
        }
        let mut known = swarm::Counts::new();
        let mut ask = Vec::new();
        {
            let counted = self.counted.lock().unwrap();
            for f in found.iter() {
                match counted.get(&f.info_hash) {
                    Some((at, p)) if at.elapsed() < CACHE_FOR => {
                        known.insert(f.info_hash.clone(), *p);
                    }
                    _ if !ask.contains(&f.info_hash) => ask.push(f.info_hash.clone()),
                    _ => {}
                }
            }
        }
        let mut answered = ask.is_empty();
        if !ask.is_empty() {
            let ask = Arc::new(ask);
            let mut asked = tokio::task::JoinSet::new();
            for c in self.counters.iter() {
                let (c, ask, wait) = (c.clone(), ask.clone(), self.count_deadline);
                asked.spawn(async move {
                    let heard = match tokio::time::timeout(wait, c.count(&ask)).await {
                        Ok(h) => h,
                        Err(_) => Err(format!("no answer in {} s", wait.as_secs())),
                    };
                    (c.id(), heard)
                });
            }
            let mut heard = swarm::Counts::new();
            while let Some(done) = asked.join_next().await {
                let Ok((id, counts)) = done else { continue };
                match counts {
                    Ok(counts) => {
                        answered = true;
                        for (h, p) in counts {
                            let e = heard.entry(h).or_default();
                            *e = e.most(p);
                        }
                    }
                    Err(e) => {
                        tracing::debug!(event = "search_count_failed", tracker = id, error = %e, "tracker did not count");
                    }
                }
            }
            if answered {
                let now = Instant::now();
                let mut counted = self.counted.lock().unwrap();
                for h in ask.iter() {
                    let p = heard.get(h).copied().unwrap_or_default();
                    counted.insert(h.clone(), (now, p));
                }
                if counted.len() > COUNTED {
                    counted.retain(|_, (at, _)| at.elapsed() < CACHE_FOR);
                }
            }
            known.extend(heard);
        }
        for f in found.iter_mut() {
            let p = match known.get(&f.info_hash) {
                Some(p) => *p,
                None if answered => swarm::Peers::default(),
                None => continue,
            };
            f.seeders = Some(f.seeders.unwrap_or(0).max(p.seeders));
            f.leechers = Some(f.leechers.unwrap_or(0).max(p.leechers));
        }
    }

    async fn ask(&self, s: &dyn Source, q: &Query) -> Answer {
        let key = (s.id(), q.kind, q.text.to_lowercase());
        if let Some((at, r)) = self.cache.lock().unwrap().get(&key)
            && at.elapsed() < CACHE_FOR
        {
            return Ok(r.clone());
        }
        let found: Vec<Found> = s.search(q).await?.into_iter().filter(sound).collect();
        let mut cache = self.cache.lock().unwrap();
        cache.insert(key, (Instant::now(), found.clone()));
        while cache.len() > CACHED {
            let oldest = cache.iter().min_by_key(|(_, (at, _))| *at);
            let Some(k) = oldest.map(|(k, _)| k.clone()) else {
                break;
            };
            cache.remove(&k);
        }
        Ok(found)
    }
}

/// A source's answer is someone else's data.
fn sound(f: &Found) -> bool {
    let link = |u: &str| u.starts_with("https://");
    f.info_hash.len() == 40
        && f.info_hash
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        && !f.name.trim().is_empty()
        && (link(&f.add) || f.add.starts_with("magnet:?"))
        && link(&f.page)
}

/// The healthiest of one torrent's rows, with what only the others knew.
fn merge(a: Found, b: Found) -> Found {
    let (win, lost) = if b.seeders > a.seeders {
        (b, a)
    } else {
        (a, b)
    };
    Found {
        added: win.added.or(lost.added),
        leechers: win.leechers.max(lost.leechers),
        web: win.web || lost.web,
        // A .torrent carries its own trackers and web seeds.
        add: if win.add.starts_with("magnet:") && !lost.add.starts_with("magnet:") {
            lost.add
        } else {
            win.add
        },
        ..win
    }
}

fn dedupe(all: Vec<Found>) -> Vec<Found> {
    let mut at: HashMap<String, usize> = HashMap::new();
    let mut out: Vec<Found> = Vec::new();
    for f in all {
        match at.get(&f.info_hash) {
            Some(i) => out[*i] = merge(out[*i].clone(), f),
            None => {
                at.insert(f.info_hash.clone(), out.len());
                out.push(f);
            }
        }
    }
    out
}

/// Healthiest first, then newest, then by name so it is the same every time.
/// What is called what was typed, then the healthiest, then the newest.
fn order(mut all: Vec<Found>, text: &str) -> Vec<Found> {
    let text = text.to_lowercase();
    let typed: Vec<&str> = text.split_whitespace().collect();
    let named = |f: &Found| {
        let name = f.name.to_lowercase();
        typed.iter().all(|w| name.contains(w))
    };
    let health = |f: &Found| {
        (
            f.seeders.unwrap_or(0).max(u32::from(f.web)),
            f.added.unwrap_or(0),
        )
    };
    all.sort_by(|a, b| {
        (named(b), health(b))
            .cmp(&(named(a), health(a)))
            .then_with(|| a.name.cmp(&b.name))
    });
    all
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    pub fn found(hash: char, name: &str, seeders: Option<u32>) -> Found {
        Found {
            info_hash: hash.to_string().repeat(40),
            name: name.into(),
            source: "t",
            kind: Kind::Movies,
            size: 1,
            seeders,
            leechers: None,
            web: false,
            added: None,
            licence: "CC0".into(),
            page: "https://x/".into(),
            add: "magnet:?xt=urn:btih:x".into(),
        }
    }

    struct Fake {
        id: &'static str,
        kinds: &'static [Kind],
        wait: Duration,
        answer: Answer,
        asked: Arc<AtomicUsize>,
    }
    impl Source for Fake {
        fn id(&self) -> &'static str {
            self.id
        }
        fn label(&self) -> &'static str {
            self.id
        }
        fn kinds(&self) -> &'static [Kind] {
            self.kinds
        }
        fn search<'a>(&'a self, _: &'a Query) -> Asking<'a> {
            Box::pin(async move {
                self.asked.fetch_add(1, Ordering::Relaxed);
                tokio::time::sleep(self.wait).await;
                self.answer.clone()
            })
        }
    }

    fn fake(id: &'static str, answer: Answer) -> Fake {
        Fake {
            id,
            kinds: &[Kind::Movies],
            wait: Duration::ZERO,
            answer,
            asked: Arc::default(),
        }
    }

    fn q(text: &str) -> Query {
        Query {
            text: text.into(),
            kind: None,
        }
    }

    #[tokio::test]
    async fn one_bad_source_costs_only_its_own_answers() {
        let slow = Fake {
            wait: Duration::from_secs(60),
            ..fake("slow", Ok(vec![]))
        };
        let all: Vec<Arc<dyn Source>> = vec![
            Arc::new(fake("good", Ok(vec![found('a', "A", Some(3))]))),
            Arc::new(fake("down", Err("HTTP 503".into()))),
            Arc::new(slow),
        ];
        let mut s = Search::new(all, &[]);
        s.deadline = Duration::from_millis(50);
        let d = s.run(&q("x")).await;
        assert_eq!(d.count, 1);
        assert!(d.sources["good"].ok && !d.sources["down"].ok && !d.sources["slow"].ok);
        assert_eq!(d.sources["down"].error.as_deref(), Some("HTTP 503"));
    }

    #[tokio::test]
    async fn answers_are_kept_and_failures_are_not() {
        let (good, down) = (fake("good", Ok(vec![])), fake("down", Err("x".into())));
        let (a, b) = (good.asked.clone(), down.asked.clone());
        let s = Search::new(vec![Arc::new(good), Arc::new(down)], &[]);
        s.run(&q("Cat")).await;
        s.run(&q("cat")).await;
        assert_eq!(
            (a.load(Ordering::Relaxed), b.load(Ordering::Relaxed)),
            (1, 2)
        );
    }

    #[tokio::test]
    async fn sources_are_chosen_by_kind_and_by_name() {
        let all = || -> Vec<Arc<dyn Source>> {
            vec![
                Arc::new(fake("films", Ok(vec![]))),
                Arc::new(Fake {
                    kinds: &[Kind::Audio],
                    ..fake("music", Ok(vec![]))
                }),
            ]
        };
        let audio = Query {
            kind: Some(Kind::Audio),
            ..q("x")
        };
        let ids = |d: &Document| d.sources.keys().copied().collect::<Vec<_>>();
        assert_eq!(ids(&Search::new(all(), &[]).run(&audio).await), ["music"]);
        let only = Search::new(all(), &["films".to_string()]);
        assert_eq!(ids(&only.run(&q("x")).await), ["films"]);
        assert!(only.run(&audio).await.sources.is_empty());
    }

    #[tokio::test]
    async fn rows_that_could_not_be_added_are_dropped() {
        let mut bad = vec![found('a', "ok", None)];
        for (i, f) in [
            Found {
                info_hash: "ABC".into(),
                ..found('b', "short", None)
            },
            Found {
                name: " ".into(),
                ..found('c', "blank", None)
            },
            Found {
                add: "http://10.0.0.1/x.torrent".into(),
                ..found('d', "plain", None)
            },
            Found {
                page: "javascript:alert(1)".into(),
                ..found('e', "page", None)
            },
        ]
        .into_iter()
        .enumerate()
        {
            assert!(!sound(&f), "{i}");
            bad.push(f);
        }
        let d = Search::new(vec![Arc::new(fake("s", Ok(bad)))], &[])
            .run(&q("x"))
            .await;
        assert_eq!(d.count, 1);
    }

    #[test]
    fn one_torrent_is_one_row_and_the_healthiest_comes_first() {
        let file = Found {
            add: "https://x/a.torrent".into(),
            added: Some(9),
            web: true,
            ..found('a', "A from a file", None)
        };
        let all = vec![
            found('b', "B", Some(2)),
            file,
            found('a', "A", Some(5)),
            found('c', "C", None),
        ];
        let r = order(dedupe(all), "");
        let names: Vec<&str> = r.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, ["A", "B", "C"]);
        assert_eq!(
            (r[0].add.as_str(), r[0].added, r[0].web),
            ("https://x/a.torrent", Some(9), true)
        );
    }

    #[test]
    fn every_source_has_its_own_name() {
        let mut ids: Vec<&str> = sources().iter().map(|s| s.id()).collect();
        let n = ids.len();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), n);
    }

    struct Tally {
        answer: Result<swarm::Counts, String>,
        asked: Arc<AtomicUsize>,
    }
    impl swarm::Counter for Tally {
        fn id(&self) -> &'static str {
            "tally"
        }
        fn count<'a>(&'a self, _: &'a [String]) -> swarm::Counting<'a> {
            Box::pin(async move {
                self.asked.fetch_add(1, Ordering::Relaxed);
                self.answer.clone()
            })
        }
    }

    fn tally(pairs: &[(char, u32, u32)]) -> Arc<dyn swarm::Counter> {
        let counts = pairs
            .iter()
            .map(|(h, s, l)| {
                let p = swarm::Peers {
                    seeders: *s,
                    leechers: *l,
                };
                (h.to_string().repeat(40), p)
            })
            .collect();
        Arc::new(Tally {
            answer: Ok(counts),
            asked: Arc::default(),
        })
    }

    #[tokio::test]
    async fn trackers_count_each_result_and_the_largest_count_wins() {
        let rows = vec![
            found('a', "A", None),
            found('b', "B", Some(40)),
            found('c', "C", None),
        ];
        let s = Search::new(vec![Arc::new(fake("s", Ok(rows)))], &[]).counting(vec![
            tally(&[('a', 3, 9), ('b', 7, 1)]),
            tally(&[('a', 12, 2)]),
            Arc::new(Tally {
                answer: Err("down".into()),
                asked: Arc::default(),
            }),
        ]);
        let d = s.run(&q("x")).await;
        let by = |n: &str| {
            let f = d.results.iter().find(|f| f.name == n).unwrap();
            (f.seeders, f.leechers)
        };
        assert_eq!(by("A"), (Some(12), Some(9)));
        assert_eq!(by("B"), (Some(40), Some(1)));
        assert_eq!(by("C"), (Some(0), Some(0)));
        assert_eq!(d.results[0].name, "B");
    }

    #[tokio::test]
    async fn no_tracker_answering_leaves_the_swarm_unknown() {
        let down = Tally {
            answer: Err("down".into()),
            asked: Arc::default(),
        };
        let s = Search::new(
            vec![Arc::new(fake("s", Ok(vec![found('a', "A", None)])))],
            &[],
        )
        .counting(vec![Arc::new(down)]);
        let d = s.run(&q("x")).await;
        assert_eq!((d.results[0].seeders, d.results[0].leechers), (None, None));
    }

    #[tokio::test]
    async fn counts_are_kept_for_a_while() {
        let t = Tally {
            answer: Ok(swarm::Counts::new()),
            asked: Arc::default(),
        };
        let asked = t.asked.clone();
        let s = Search::new(
            vec![Arc::new(fake("s", Ok(vec![found('a', "A", None)])))],
            &[],
        )
        .counting(vec![Arc::new(t)]);
        s.run(&q("x")).await;
        let d = s.run(&q("x")).await;
        assert_eq!(asked.load(Ordering::Relaxed), 1);
        assert_eq!(d.results[0].seeders, Some(0));
    }

    #[test]
    fn what_is_called_what_was_typed_comes_first() {
        let r = order(
            vec![
                found('a', "Something else", Some(900)),
                found('b', "The Apollo 11 Film", Some(1)),
            ],
            "apollo 11",
        );
        assert_eq!(r[0].name, "The Apollo 11 Film");
    }
}
