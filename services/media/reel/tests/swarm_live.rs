//! A real search, counted by the real trackers.

use reel::search::{Kind, Query, Search, sources, swarm};

#[tokio::test]
#[ignore = "asks the public trackers"]
async fn the_open_films_are_counted() {
    let d = Search::new(sources(), &["open-films".to_string()])
        .counting(swarm::counters())
        .run(&Query {
            text: "sintel".into(),
            kind: Some(Kind::Movies),
        })
        .await;
    let f = &d.results[0];
    println!("{} {:?} {:?}", f.name, f.seeders, f.leechers);
    assert!(f.seeders.unwrap_or(0) > 0, "Sintel has always been seeded");
    assert!(f.leechers.is_some());
}

#[tokio::test]
#[ignore = "asks archive.org and the public trackers"]
async fn every_archive_row_has_a_count() {
    let d = Search::new(sources(), &["archive".to_string()])
        .counting(swarm::counters())
        .run(&Query {
            text: "apollo".into(),
            kind: None,
        })
        .await;
    assert!(d.count > 0);
    for f in d.results.iter().take(5) {
        println!("{} {:?} {:?}", f.name, f.seeders, f.leechers);
    }
    assert!(
        d.results
            .iter()
            .all(|f| f.seeders.is_some() && f.leechers.is_some())
    );
}
