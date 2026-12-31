//! The OSRS Wiki's item mapping and latest Grand Exchange prices, held in memory.
//!
//! Reads never wait on the network: a refresh builds a whole new table and
//! swaps it in, and a request takes whichever table is current.

use std::collections::HashMap;
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

const MAPPING_URL: &str = "https://prices.runescape.wiki/api/v1/osrs/mapping";
const LATEST_URL: &str = "https://prices.runescape.wiki/api/v1/osrs/latest";
/// The wiki asks for a descriptive agent with a contact, and blocks generic ones.
const USER_AGENT: &str = "KBVE item_tracker - @h0lybyte on Discord";

const PRICE_REFRESH: Duration = Duration::from_secs(60);
/// Ten missed refreshes: past this a table is served uncached and flagged in `/health`.
pub const PRICE_STALE: Duration = Duration::from_secs(10 * 60);
const MAPPING_REFRESH: Duration = Duration::from_secs(6 * 60 * 60);
const MAPPING_RETRY: Duration = Duration::from_secs(15);

#[derive(Debug, Clone, Deserialize)]
pub struct Item {
    pub id: u32,
    pub name: String,
}

#[derive(Debug, Clone, Copy, Default, Deserialize, Serialize, PartialEq, Eq)]
pub struct Price {
    pub high: Option<u64>,
    #[serde(rename = "highTime")]
    pub high_time: Option<u64>,
    pub low: Option<u64>,
    #[serde(rename = "lowTime")]
    pub low_time: Option<u64>,
}

#[derive(Default)]
pub struct Catalog {
    by_id: HashMap<u32, Arc<Item>>,
    by_slug: HashMap<String, u32>,
}

impl Catalog {
    pub fn new(items: Vec<Item>) -> Self {
        let mut catalog = Self::default();
        let mut items = items;
        // Two names can share a slug; the lower id keeps it, whatever order the
        // wiki lists them in.
        items.sort_by_key(|i| i.id);
        for item in items {
            catalog.by_slug.entry(slug(&item.name)).or_insert(item.id);
            catalog.by_id.insert(item.id, Arc::new(item));
        }
        catalog
    }

    /// A numeric id, or a name in any of the shapes links have used for it:
    /// `dragon-hunter-crossbow`, `Dragon_hunter_crossbow`, `Dragon hunter crossbow`.
    pub fn find(&self, query: &str) -> Option<&Arc<Item>> {
        match query.parse::<u32>() {
            Ok(id) => self.by_id.get(&id),
            Err(_) => self
                .by_slug
                .get(&slug(query))
                .and_then(|id| self.by_id.get(id)),
        }
    }

    pub fn len(&self) -> usize {
        self.by_id.len()
    }
}

/// The slug kbve.com builds its OSRS pages under, so an API lookup and a page
/// URL agree on what an item is called.
pub fn slug(name: &str) -> String {
    name.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("-")
}

#[derive(Default)]
pub struct Prices {
    catalog: RwLock<Option<Arc<Catalog>>>,
    latest: RwLock<Option<Arc<Latest>>>,
}

struct Latest {
    table: HashMap<u32, Price>,
    at: Instant,
}

impl Prices {
    /// `None` until the first mapping arrives.
    pub fn catalog(&self) -> Option<Arc<Catalog>> {
        self.catalog
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    pub fn price(&self, id: u32) -> Price {
        let latest = self.latest.read().unwrap_or_else(|e| e.into_inner());
        latest
            .as_ref()
            .and_then(|l| l.table.get(&id).copied())
            .unwrap_or_default()
    }

    /// `None` until the first price table arrives.
    pub fn price_age(&self) -> Option<Duration> {
        let latest = self.latest.read().unwrap_or_else(|e| e.into_inner());
        latest.as_ref().map(|l| l.at.elapsed())
    }

    pub fn set_catalog(&self, catalog: Catalog) {
        *self.catalog.write().unwrap_or_else(|e| e.into_inner()) = Some(Arc::new(catalog));
    }

    pub fn set_latest(&self, latest: HashMap<u32, Price>) {
        self.set_latest_at(latest, Instant::now());
    }

    pub fn set_latest_at(&self, latest: HashMap<u32, Price>, at: Instant) {
        *self.latest.write().unwrap_or_else(|e| e.into_inner()) =
            Some(Arc::new(Latest { table: latest, at }));
    }
}

/// Keeps `prices` current for the life of the process.
pub fn spawn_refresh(prices: Arc<Prices>) -> anyhow::Result<()> {
    let client = reqwest::Client::builder()
        .user_agent(USER_AGENT)
        .connect_timeout(Duration::from_secs(3))
        .timeout(Duration::from_secs(15))
        .build()?;

    let (c, p) = (client.clone(), Arc::clone(&prices));
    tokio::spawn(async move {
        loop {
            let wait = match fetch_mapping(&c).await {
                Ok(items) => {
                    let catalog = Catalog::new(items);
                    tracing::info!(items = catalog.len(), "osrs mapping loaded");
                    p.set_catalog(catalog);
                    MAPPING_REFRESH
                }
                // Without a mapping nothing can be answered, so the first one
                // is retried soon rather than at the next scheduled refresh.
                Err(e) if p.catalog().is_none() => {
                    tracing::warn!(error = %e, "osrs mapping fetch failed; retrying");
                    MAPPING_RETRY
                }
                Err(e) => {
                    tracing::warn!(error = %e, "osrs mapping refresh failed; keeping the last one");
                    MAPPING_REFRESH
                }
            };
            tokio::time::sleep(wait).await;
        }
    });

    tokio::spawn(async move {
        let mut tick = tokio::time::interval(PRICE_REFRESH);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tick.tick().await;
            match fetch_latest(&client).await {
                Ok(latest) => prices.set_latest(latest),
                Err(e) => tracing::warn!(error = %e, "osrs price refresh failed"),
            }
        }
    });

    Ok(())
}

async fn fetch_mapping(client: &reqwest::Client) -> reqwest::Result<Vec<Item>> {
    client
        .get(MAPPING_URL)
        .send()
        .await?
        .error_for_status()?
        .json()
        .await
}

async fn fetch_latest(client: &reqwest::Client) -> reqwest::Result<HashMap<u32, Price>> {
    #[derive(Deserialize)]
    struct Latest {
        data: HashMap<u32, Price>,
    }
    let latest: Latest = client
        .get(LATEST_URL)
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    Ok(latest.data)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(id: u32, name: &str) -> Item {
        Item {
            id,
            name: name.into(),
        }
    }

    #[test]
    fn finds_by_id_and_every_name_shape() {
        let c = Catalog::new(vec![
            item(21012, "Dragon hunter crossbow"),
            item(4708, "Ahrim's hood"),
        ]);
        for q in [
            "21012",
            "dragon-hunter-crossbow",
            "Dragon_hunter_crossbow",
            "Dragon hunter crossbow",
        ] {
            assert_eq!(c.find(q).map(|i| i.id), Some(21012), "{q}");
        }
        assert_eq!(c.find("ahrim-s-hood").map(|i| i.id), Some(4708));
        assert!(c.find("not-an-item").is_none());
        assert!(c.find("1").is_none());
    }

    #[test]
    fn a_shared_slug_goes_to_the_lower_id() {
        let c = Catalog::new(vec![
            item(9, "Dragon dagger (p)"),
            item(3, "Dragon dagger(p)"),
        ]);
        assert_eq!(c.find("dragon-dagger-p").map(|i| i.id), Some(3));
    }

    #[test]
    fn the_wiki_latest_shape_parses() {
        let raw = r#"{"high":5,"highTime":1700000000,"low":3,"lowTime":null}"#;
        let p: Price = serde_json::from_str(raw).unwrap();
        assert_eq!(
            p,
            Price {
                high: Some(5),
                high_time: Some(1_700_000_000),
                low: Some(3),
                low_time: None
            }
        );
    }
}
