//! Films whose makers gave them away. Also what proves a fetch works.

use super::{Asking, Found, Kind, Query, Source};

pub struct OpenFilms;

struct Film {
    hash: &'static str,
    name: &'static str,
    file: &'static str,
    size: u64,
    page: &'static str,
}

/// All CC BY, Blender Foundation.
const FILMS: &[Film] = &[
    Film {
        hash: "dd8255ecdc7ca55fb0bbf81323d87062db1f6d1c",
        name: "Big Buck Bunny (2008)",
        file: "big-buck-bunny",
        size: 276_445_467,
        page: "https://peach.blender.org/about/",
    },
    Film {
        hash: "08ada5a7a6183aae1e09d831df6748d566095a10",
        name: "Sintel (2010)",
        file: "sintel",
        size: 129_302_391,
        page: "https://durian.blender.org/about/",
    },
    Film {
        hash: "209c8226b299b308beaf2b9cd3fb49212dbd13ec",
        name: "Tears of Steel (2012)",
        file: "tears-of-steel",
        size: 571_426_507,
        page: "https://mango.blender.org/about/",
    },
    Film {
        hash: "c9e15763f722f23e98a29decdfae341b98d53056",
        name: "Cosmos Laundromat (2015)",
        file: "cosmos-laundromat",
        size: 220_864_086,
        page: "https://gooseberry.blender.org/about/",
    },
];

impl Source for OpenFilms {
    fn id(&self) -> &'static str {
        "open-films"
    }
    fn label(&self) -> &'static str {
        "Open films"
    }
    fn kinds(&self) -> &'static [Kind] {
        &[Kind::Movies]
    }
    fn search<'a>(&'a self, q: &'a Query) -> Asking<'a> {
        let text = q.text.to_lowercase();
        let words: Vec<&str> = text.split_whitespace().collect();
        let matches = |f: &&Film| {
            let about = format!("{} blender open film", f.name).to_lowercase();
            words.iter().all(|w| about.contains(w))
        };
        let found = FILMS.iter().filter(matches).map(|f| Found {
            info_hash: f.hash.into(),
            name: f.name.into(),
            source: self.id(),
            kind: Kind::Movies,
            size: f.size,
            seeders: None,
            leechers: None,
            web: true,
            added: None,
            licence: "CC BY".into(),
            page: f.page.into(),
            add: format!("https://webtorrent.io/torrents/{}.torrent", f.file),
        });
        let found = found.collect();
        Box::pin(async move { Ok(found) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn every_word_has_to_match() {
        let n = |t: &str| {
            let q = Query {
                text: t.into(),
                kind: None,
            };
            async move { OpenFilms.search(&q).await.unwrap().len() }
        };
        assert_eq!(n("sintel").await, 1);
        assert_eq!(n("Blender open film").await, 4);
        assert_eq!(n("").await, 4);
        assert_eq!(n("sintel bunny").await, 0);
    }
}
