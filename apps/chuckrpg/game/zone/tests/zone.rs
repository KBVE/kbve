//! Browsers' own predictor against a zone over real sockets.

use std::time::{Duration, Instant};

use futures_util::{SinkExt, StreamExt};
use kbve_proto::kbve::chuckrpg::v1::{
    ZoneAlly, ZoneAllyLook, ZoneAsk, ZoneBlow, ZoneChange, ZoneClientMessage, ZoneCreatureDoes,
    ZoneCreatureKind, ZoneDeed, ZoneDeedKind, ZoneFoe, ZoneHeap, ZoneLies, ZoneLook, ZoneLoose,
    ZoneLying, ZoneMark, ZoneMarkKind, ZoneOwn, ZonePile, ZonePlace, ZoneRefusalKind, ZoneSearch,
    ZoneShelf, ZoneSource, ZoneSourceKind, ZoneStrike, ZoneTable, ZoneTableStands, ZoneTaken,
    ZoneTrade, ZoneTradeDoes, ZoneVitals, zone_ask, zone_client_message, zone_place, zone_shelf,
    zone_thing,
};
use kbve_proto::kbve::common::v1::Vec3F;
use kbve_proto::kbve::item::v1::HeldItem;
use prost::Message as _;
use psx_client::{Hands, Heard, Predictor, Thing};
use psx_sim::dungeon::{APART, SPAN};
use psx_sim::{Input, Ride, cage};
use psx_zone::account::Accounts;
use psx_zone::saves::{Does, Saves};
use psx_zone::sheet::Sheet;
use psx_zone::sources;
use tokio::net::{TcpListener, TcpStream};
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, connect_async};

type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;

struct Player {
    ws: Socket,
    mind: Predictor,
}

async fn zone() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let at = format!("ws://{}/ws", listener.local_addr().unwrap());
    tokio::spawn(psx_zone::server::serve(
        listener,
        None,
        None,
        None,
        None,
        std::future::pending(),
    ));
    at
}

fn dressed(worn: &str) -> ZoneLook {
    ZoneLook {
        worn: vec![worn.into()],
        held: "iron-sword".into(),
        allies: vec![ZoneAllyLook {
            number: 4,
            kind: "skeleton".into(),
            ..Default::default()
        }],
    }
}

impl Player {
    async fn join(at: &str, name: &str, worn: &str) -> Self {
        Self::join_at(at, name, worn, [13.0, 0.0, 40.0], false).await
    }

    async fn join_at(at: &str, name: &str, worn: &str, foot: [f32; 3], below: bool) -> Self {
        Self::join_as(at, name, worn, (foot, below), (None, 0)).await
    }

    /// Joins with a character, as the page of that number.
    async fn plays(at: &str, slot: u32, page: u32) -> Self {
        let door = ([13.0, 0.0, 40.0], false);
        Self::join_as(at, "ann", "rags", door, (Some(slot), page)).await
    }

    async fn join_as(
        at: &str,
        name: &str,
        worn: &str,
        (foot, below): ([f32; 3], bool),
        plays: (Option<u32>, u32),
    ) -> Self {
        let (mut ws, _) = connect_async(at).await.unwrap();
        let mut mind = Predictor::default();
        mind.plays = plays;
        let frame = mind.join(name, "", foot, below, dressed(worn));
        ws.send(Message::Binary(frame.into())).await.unwrap();
        let mut p = Self { ws, mind };
        assert!(matches!(p.hear().await, Heard::Welcome(_)));
        while p.mind.me().is_none() {
            p.hear().await;
        }
        p
    }

    async fn hear(&mut self) -> Heard {
        let wait = tokio::time::timeout(Duration::from_secs(5), self.ws.next());
        match wait.await.expect("the zone went quiet") {
            Some(Ok(Message::Binary(b))) => self.mind.hear(&b),
            other => panic!("{other:?}"),
        }
    }

    async fn send(&mut self, frame: Vec<u8>) {
        self.ws.send(Message::Binary(frame.into())).await.unwrap();
    }

    /// What it is next told of the dungeon.
    async fn marked(&mut self) -> Vec<ZoneMark> {
        loop {
            let (_, told) = self.mind.marks();
            if !told.is_empty() {
                return told;
            }
            self.hear().await;
        }
    }

    /// What it is told of the houses, up to its answer.
    async fn answered(&mut self) -> Vec<Thing> {
        let mut told = Vec::new();
        while !told.iter().any(|t| matches!(t, Thing::Answered(..))) {
            self.hear().await;
            told.extend(self.mind.things());
        }
        told
    }

    /// Goes `yaw` for `ticks`, as a page would, and waits for the zone's word.
    async fn walk(&mut self, yaw: f32, ticks: u32, hands: Hands) {
        let mut clock = tokio::time::interval(Duration::from_secs(1) / 30);
        for _ in 0..ticks {
            clock.tick().await;
            let input = Input {
                x: yaw.sin(),
                z: yaw.cos(),
                yaw,
                ..Input::default()
            };
            let frame = self.mind.input(input, hands).unwrap();
            self.ws.send(Message::Binary(frame.into())).await.unwrap();
        }
        while self.mind.pending() > 0 {
            self.hear().await;
        }
    }
}

#[tokio::test]
async fn two_players_see_each_other_walk_strike_and_dress() {
    let at = zone().await;
    let mut ann = Player::join(&at, "ann", "blue-dress").await;
    let mut bob = Player::join(&at, "bob", "hooded-cloak").await;
    let hands = Hands {
        blows: 3,
        step: 1,
        guarding: true,
        sheathed: false,
        shots: 2,
        drawn: 0.75,
        act: 1,
        acts: 5,
        hurts: 2,
        dead: false,
        string: 12.5,
        tugs: true,
        spell: 21,
        minion: true,
    };
    ann.mind.band(vec![ZoneAlly {
        number: 4,
        foot: Some(Vec3F {
            x: 14.0,
            y: 0.0,
            z: 38.0,
        }),
        ..Default::default()
    }]);
    let from = ann.mind.me().unwrap().foot;
    ann.walk(std::f32::consts::PI, 45, hands).await;
    let to = ann.mind.me().unwrap().foot;
    assert!(from[2] - to[2] > 3.0, "{from:?} {to:?}");
    assert_eq!(ann.mind.corrections(), 0);

    loop {
        bob.hear().await;
        let seen = &bob.mind.others()[0];
        let foot = seen.foot.unwrap();
        if [foot.x, foot.y, foot.z] == to {
            let pose = seen.pose.unwrap();
            assert_eq!((pose.blows, pose.step, pose.guarding), (3, 1, true));
            assert_eq!((pose.shots, pose.drawn), (2, 0.75));
            assert_eq!((pose.act, pose.acts, pose.hurts), (1, 5, 2));
            assert_eq!(
                (pose.string, pose.tugs, pose.spell, pose.minion),
                (12.5, true, 21, true)
            );
            assert_eq!((seen.allies.len(), seen.allies[0].number), (1, 4));
            break;
        }
    }
    let ann_is = bob.mind.members().find(|m| m.name == "ann").unwrap();
    assert_eq!(ann_is.look, Some(dressed("blue-dress")));

    let frame = Predictor::look(dressed("rags"));
    ann.ws.send(Message::Binary(frame.into())).await.unwrap();
    while !bob.mind.members().any(|m| m.look == Some(dressed("rags"))) {
        bob.hear().await;
    }

    ann.ws.close(None).await.unwrap();
    while !bob.mind.others().is_empty() {
        bob.hear().await;
    }
    assert_eq!(bob.mind.members().count(), 1);
}

/// Something that is laid out: its house, its id, what it is and where.
fn laid() -> (String, u32, String, [f32; 3]) {
    let houses: serde_json::Value =
        serde_json::from_str(include_str!("../src/houses.json")).unwrap();
    let first = |(key, h): (&String, &serde_json::Value)| {
        let (id, laid) = h["things"].as_object()?.iter().next()?;
        let at = [0, 1, 2].map(|i| laid["at"][i].as_f64().unwrap() as f32);
        let item = laid["ref"].as_str()?.to_owned();
        Some((key.clone(), id.parse().unwrap(), item, at))
    };
    houses.as_object().unwrap().iter().find_map(first).unwrap()
}

#[tokio::test]
async fn one_apple_goes_to_one_player_and_all_are_told() {
    let (house, id, _, foot) = laid();
    let at = zone().await;
    let mut ann = Player::join_at(&at, "ann", "rags", foot, false).await;
    let mut bob = Player::join_at(&at, "bob", "rags", foot, false).await;
    for p in [&mut ann, &mut bob] {
        assert_eq!(p.mind.things(), [Thing::Anew]);
        let frame = Predictor::ask(ZoneAsk {
            number: 7,
            house: house.clone(),
            ask: Some(zone_ask::Ask::Take(id)),
        });
        p.ws.send(Message::Binary(frame.into())).await.unwrap();
    }
    let is_change = |t: &&Thing| matches!(t, Thing::Changed(c) if c.house == house && c.change == Some(zone_thing::Change::Taken(id)));
    let mut got = 0;
    for p in [&mut ann, &mut bob] {
        let told = p.answered().await;
        assert_eq!(told.iter().filter(is_change).count(), 1, "{told:?}");
        got += usize::from(told.contains(&Thing::Answered(7, true)));
    }
    assert_eq!(got, 1);
    let mut late = Player::join(&at, "late", "rags").await;
    let told = late.mind.things();
    assert_eq!((told.len(), told.iter().filter(is_change).count()), (2, 1));
}

#[tokio::test]
async fn a_door_one_opens_stands_open_for_all_and_for_who_comes_later() {
    let at = zone().await;
    let mut ann = Player::join(&at, "ann", "rags").await;
    let mut bob = Player::join(&at, "bob", "rags").await;
    for swung in [-1, 0, 1] {
        let frame = ann.mind.gate(0, swung);
        ann.ws.send(Message::Binary(frame.into())).await.unwrap();
        while bob.mind.swung(0) != swung {
            bob.hear().await;
        }
    }
    let late = Player::join(&at, "late", "rags").await;
    assert_eq!((late.mind.swung(0), late.mind.swung(1)), (1, 0));
}

#[tokio::test]
async fn a_page_with_other_ground_is_told_so() {
    use kbve_proto::kbve::chuckrpg::v1::ZoneJoin;
    let (mut ws, _) = connect_async(zone().await).await.unwrap();
    let join = ZoneClientMessage {
        message: Some(zone_client_message::Message::Join(ZoneJoin {
            ground: 1,
            ..Default::default()
        })),
    };
    ws.send(Message::Binary(join.encode_to_vec().into()))
        .await
        .unwrap();
    let Some(Ok(Message::Binary(b))) = ws.next().await else {
        panic!("no answer")
    };
    assert_eq!(
        Predictor::default().hear(&b),
        Heard::Refused(ZoneRefusalKind::Ground.into())
    );
}

#[tokio::test]
async fn rubbish_and_silence_do_not_stop_the_zone() {
    let at = zone().await;
    let (mut ws, _) = connect_async(&at).await.unwrap();
    ws.send(Message::Binary(vec![0xff; 64].into()))
        .await
        .unwrap();
    let mut ann = Player::join(&at, "ann", "rags").await;
    ann.ws
        .send(Message::Binary(vec![7; 200].into()))
        .await
        .unwrap();
    ann.walk(1.0, 5, Hands::default()).await;
}

#[tokio::test]
async fn pings_alone_do_not_keep_a_seat() {
    let at = zone().await;
    let mut idle = Player::join(&at, "idle", "rags").await;
    for _ in 0..34 {
        if idle.ws.send(Message::Ping(vec![1].into())).await.is_err() {
            return;
        }
        let wait = Duration::from_millis(500);
        while let Ok(heard) =
            tokio::time::timeout_at(tokio::time::Instant::now() + wait / 8, idle.ws.next()).await
        {
            if !matches!(heard, Some(Ok(_))) {
                return;
            }
            if matches!(heard, Some(Ok(Message::Pong(_)))) {
                break;
            }
        }
        tokio::time::sleep(wait).await;
    }
    panic!("still seated");
}

#[tokio::test]
async fn the_page_is_served_beside_the_socket() {
    let root = std::env::temp_dir().join(format!("psx-page-{}", std::process::id()));
    std::fs::create_dir_all(root.join("play/assets")).unwrap();
    std::fs::write(root.join("play/index.html"), "the game").unwrap();
    std::fs::write(root.join("play/assets/a-1.js"), "1").unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let at = listener.local_addr().unwrap();
    let pages = Some(root.clone());
    tokio::spawn(psx_zone::server::serve(
        listener,
        None,
        pages,
        None,
        None,
        std::future::pending(),
    ));
    let get = |path: &'static str| async move {
        let r = reqwest::get(format!("http://{at}{path}")).await.unwrap();
        let cache = r.headers()["cache-control"].to_str().unwrap().to_owned();
        (r.url().path().to_owned(), r.status().as_u16(), cache)
    };
    let page = ("/play/".into(), 200, "no-cache".into());
    assert_eq!(get("/play").await, page, "relative links need the slash");
    assert_eq!(get("/play/").await, page);
    assert!(get("/play/assets/a-1.js").await.2.contains("immutable"));
    assert_eq!(get("/play/assets/gone.js").await.1, 404);
    assert_eq!(get("/play/assets/gone.js").await.2, "no-store");
    Player::join(&format!("ws://{at}/play/ws"), "ann", "rags").await;
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn characters_are_kept_beside_the_page() {
    let root = std::env::temp_dir().join(format!("psx-characters-{}", std::process::id()));
    std::fs::create_dir_all(root.join("play")).unwrap();
    std::fs::write(root.join("play/index.html"), "the game").unwrap();
    let saves = psx_zone::saves::Saves::open(&root.join("saves.sqlite")).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let at = format!("http://{}/play", listener.local_addr().unwrap());
    tokio::spawn(psx_zone::server::serve(
        listener,
        None,
        Some(root.clone()),
        Some(saves),
        None,
        std::future::pending(),
    ));
    let web = reqwest::Client::new();
    let ask = |r: reqwest::RequestBuilder| async move {
        let r = r.send().await.unwrap();
        (r.status().as_u16(), r.text().await.unwrap())
    };
    let one = |n: u8, seen: u8| format!("{at}/saves/{n}?revision={seen}&page=7");
    let all = format!("{at}/saves");
    assert_eq!(ask(web.get(&all)).await, (200, r#"{"saves":[]}"#.into()));
    let put = ask(web.put(one(2, 0)).body(r#"{"when":5}"#)).await;
    assert_eq!(put, (200, r#"{"revision":1}"#.into()));
    let late = ask(web.put(one(2, 0)).body("{}")).await;
    assert_eq!(late, (409, r#"{"revision":1}"#.into()));
    // A page from before the zone held characters writes no more.
    let old = format!("{at}/saves/2?revision=1");
    for r in [web.put(&old).body("{}"), web.delete(&old)] {
        assert_eq!(ask(r).await, (409, r#"{"revision":1}"#.into()));
    }
    let kept = r#"{"saves":[{"slot":2,"revision":1,"save":{"when":5},"sheet":{"#;
    let (code, told) = ask(web.get(&all)).await;
    assert!(code == 200 && told.starts_with(kept), "{told}");
    let cache = web.get(&all).send().await.unwrap().headers()["cache-control"].clone();
    assert_eq!(cache, "no-store");
    assert_eq!(ask(web.put(one(3, 0)).body("{}")).await.0, 404);
    assert_eq!(ask(web.put(one(0, 0)).body("[1]")).await.0, 400);
    let large = format!("{{\"a\":\"{}\"}}", "x".repeat(3 << 20));
    // It is refused unread, so the line may be cut before the answer is heard.
    let put = reqwest::Client::new().put(one(0, 0)).body(large);
    if let Ok(refused) = put.send().await {
        assert_eq!(refused.status(), 413);
    }
    assert_eq!(ask(web.delete(one(2, 1))).await.0, 200);
    let none = r#"{"saves":[{"slot":2,"revision":2,"save":null,"sheet":null,"sheet_ms":null}]}"#;
    assert_eq!(ask(web.get(&all)).await, (200, none.into()));
    assert_eq!(ask(web.get(format!("{at}/"))).await.1, "the game");
    std::fs::remove_dir_all(root).unwrap();
}

fn mark(id: &str, kind: ZoneMarkKind, value: i32) -> ZoneMark {
    ZoneMark {
        id: id.into(),
        kind: kind.into(),
        value,
        at: None,
    }
}

#[tokio::test]
async fn the_dungeon_is_the_same_for_all_who_are_in_it() {
    let at = zone().await;
    let down = [500.0, 0.0, 20.0];
    let mut ann = Player::join_at(&at, "ann", "blue-dress", down, true).await;
    let mut bob = Player::join_at(&at, "bob", "blue-dress", down, true).await;
    let mut up = Player::join(&at, "cat", "blue-dress").await;

    // Pages have them where they are, walls or none.
    let to = [501.0, 0.0, 20.5];
    let asked = Input {
        ride: Some(Ride { foot: to }),
        ..Input::default()
    };
    let frame = ann.mind.input(asked, Hands::default()).unwrap();
    ann.send(frame).await;
    for other in [&mut bob, &mut up] {
        loop {
            other.hear().await;
            let seen = other.mind.others().iter().find(|p| p.player_id == 1);
            let Some(seen) = seen else { continue };
            assert!(seen.below && !seen.riding);
            let foot = seen.foot.unwrap();
            if [foot.x, foot.y, foot.z] == to {
                break;
            }
        }
    }

    ann.mind.marks();
    bob.mind.marks();
    let door = mark("13,0,4", ZoneMarkKind::Door, -1);
    ann.send(Predictor::mark(door.clone())).await;
    assert_eq!(bob.marked().await, std::slice::from_ref(&door));
    // From the valley nothing down there can be reached.
    up.send(Predictor::mark(mark("13,0,4", ZoneMarkKind::Door, 0)))
        .await;
    let crate_ = mark("13,1,9", ZoneMarkKind::Blows, 2);
    bob.send(Predictor::mark(crate_.clone())).await;
    assert_eq!(ann.marked().await, std::slice::from_ref(&door));
    assert_eq!(ann.marked().await, std::slice::from_ref(&crate_));

    // Both open one chest at once.
    for p in [&mut ann, &mut bob] {
        p.mind.things();
        p.send(Predictor::ask(ZoneAsk {
            number: 4,
            house: "loot 13,0,7".into(),
            ask: Some(zone_ask::Ask::Take(0)),
        }))
        .await;
    }
    let chest = mark("13,0,7", ZoneMarkKind::Worked, 1);
    let mut got = 0;
    for p in [&mut ann, &mut bob] {
        got += usize::from(p.answered().await.contains(&Thing::Answered(4, true)));
    }
    assert_eq!(got, 1);
    assert_eq!(ann.marked().await, std::slice::from_ref(&chest));

    let mut late = Player::join_at(&at, "dan", "blue-dress", down, true).await;
    let (anew, mut told) = late.mind.marks();
    assert!(anew);
    told.sort_by_key(|m| m.kind);
    let cage = mark("cage", ZoneMarkKind::Worked, 1 + 8 * 3 + 64 * 3);
    told.sort_by(|a, b| (a.kind, &a.id).cmp(&(b.kind, &b.id)));
    assert_eq!(told, [crate_, door, chest, cage]);
}

#[tokio::test]
async fn the_cage_of_the_lift_comes_for_all_when_one_calls_it() {
    let at = zone().await;
    let landing = [18.0, 0.0, 100.6];
    let mut ann = Player::join_at(&at, "ann", "blue-dress", landing, true).await;
    let mut bob = Player::join_at(&at, "bob", "blue-dress", landing, true).await;
    ann.mind.marks();
    bob.mind.marks();
    let call = mark("0,2,lift call", ZoneMarkKind::Worked, 1);
    ann.send(Predictor::mark(call)).await;
    let cage = |step, floor| mark("cage", ZoneMarkKind::Worked, 1 + step + 8 * floor);
    for player in [&mut ann, &mut bob] {
        assert_eq!(player.marked().await, [cage(1, 3)]);
        assert_eq!(player.marked().await, [cage(2, 0)]);
    }
}

#[tokio::test]
async fn a_vein_that_one_works_out_is_worked_out_for_all() {
    let at = zone().await;
    let foot = [16.0, 0.0, 20.0];
    let mut ann = Player::join_at(&at, "ann", "blue-dress", foot, false).await;
    let mut bob = Player::join_at(&at, "bob", "blue-dress", foot, false).await;
    ann.mind.marks();
    bob.mind.marks();
    for far in ["vein 90,20", "vein 17,20"] {
        ann.send(Predictor::mark(mark(far, ZoneMarkKind::Worked, 1)))
            .await;
    }
    for player in [&mut ann, &mut bob] {
        let told = player.marked().await;
        assert_eq!(told, [mark("vein 17,20", ZoneMarkKind::Worked, 720)]);
    }
    // Another by it, at the same moment.
    for p in [&mut ann, &mut bob] {
        p.mind.things();
        p.send(Predictor::ask(ZoneAsk {
            number: 2,
            house: "vein 18,21".into(),
            ask: Some(zone_ask::Ask::Take(0)),
        }))
        .await;
    }
    let mut got = 0;
    for p in [&mut ann, &mut bob] {
        got += usize::from(p.answered().await.contains(&Thing::Answered(2, true)));
    }
    assert_eq!(got, 1);
    let mut late = Player::join_at(&at, "dan", "blue-dress", foot, false).await;
    let (_, told) = late.mind.marks();
    let vein = told.iter().find(|m| m.id == "vein 17,20").unwrap();
    assert!((700..=720).contains(&vein.value));
}

#[tokio::test]
async fn a_fruit_goes_to_one_player_and_is_gone_for_all() {
    let at = zone().await;
    let foot = [14.0, 0.0, 83.0];
    let mut ann = Player::join_at(&at, "ann", "blue-dress", foot, false).await;
    let mut bob = Player::join_at(&at, "bob", "blue-dress", foot, false).await;
    let fruit = "pick p15.3,83/0.2";
    let ask = |number, id: &str| {
        Predictor::ask(ZoneAsk {
            number,
            house: id.into(),
            ask: Some(zone_ask::Ask::Take(0)),
        })
    };
    for p in [&mut ann, &mut bob] {
        p.mind.things();
        p.mind.marks();
        p.send(ask(7, fruit)).await;
    }
    let mut got = 0;
    for p in [&mut ann, &mut bob] {
        let told = p.answered().await;
        got += usize::from(told.contains(&Thing::Answered(7, true)));
        assert_eq!(p.marked().await, [mark(fruit, ZoneMarkKind::Worked, 1200)]);
    }
    assert_eq!(got, 1);
    for id in ["pick p23.6,125.4/0.0", fruit, "pick nonsense"] {
        ann.send(ask(8, id)).await;
        assert_eq!(ann.answered().await, [Thing::Answered(8, false)], "{id}");
    }
    // As pages up to 0.1.50 have it.
    let other = "pick p15.3,83/0.1";
    ann.send(Predictor::mark(mark(other, ZoneMarkKind::Worked, 1)))
        .await;
    assert_eq!(
        bob.marked().await,
        [mark(other, ZoneMarkKind::Worked, 1200)]
    );
    bob.send(ask(9, other)).await;
    assert_eq!(bob.answered().await, [Thing::Answered(9, false)]);
    let mut late = Player::join_at(&at, "dan", "blue-dress", foot, false).await;
    let (_, told) = late.mind.marks();
    let left = told.iter().find(|m| m.id == fruit).unwrap().value;
    assert!((1180..=1200).contains(&left));
}

#[tokio::test]
async fn a_wolf_is_the_same_for_all_and_dead_for_all() {
    let at = zone().await;
    let mut ann = Player::join_at(&at, "ann", "blue-dress", [16.0, 0.0, -53.0], false).await;
    let mut bob = Player::join_at(&at, "bob", "blue-dress", [30.0, 0.0, -30.0], false).await;
    let bite = loop {
        ann.hear().await;
        if let Some(bite) = ann.mind.bites().pop() {
            break bite;
        }
    };
    assert!(bite.harm > 0.0 && bite.ally.is_none());
    assert!(bob.mind.bites().is_empty());
    for _ in 0..2 {
        let frame = Predictor::strike(ZoneStrike {
            creature_id: bite.creature_id,
            harm: 99.0,
            shakes: false,
        });
        ann.send(frame).await;
    }
    loop {
        bob.hear().await;
        let all = bob.mind.creatures();
        let one = all.iter().find(|c| c.creature_id == bite.creature_id);
        if one.is_some_and(|c| c.left == 0.0) {
            assert_eq!(one.unwrap().does(), ZoneCreatureDoes::Dead);
            break;
        }
    }
    // It leapt at one of them, who alone is by it.
    let skin = |number| {
        Predictor::ask(ZoneAsk {
            number,
            house: format!("wolf {}", bite.creature_id),
            ask: Some(zone_ask::Ask::Take(0)),
        })
    };
    for p in [&mut ann, &mut bob] {
        p.mind.things();
        p.send(skin(3)).await;
    }
    assert_eq!(ann.answered().await, [Thing::Answered(3, true)]);
    assert_eq!(bob.answered().await, [Thing::Answered(3, false)]);
    ann.send(skin(4)).await;
    assert_eq!(ann.answered().await, [Thing::Answered(4, false)]);
}

#[tokio::test]
async fn one_of_the_village_struck_down_is_down_for_all() {
    let at = zone().await;
    let mut ann = Player::join(&at, "ann", "rags").await;
    for harm in [10.0, 99.0] {
        let frame = Predictor::strike(ZoneStrike {
            creature_id: 1001,
            harm,
            shakes: false,
        });
        ann.send(frame).await;
    }
    // One who comes later is told as well.
    let mut bob = Player::join(&at, "bob", "rags").await;
    loop {
        bob.hear().await;
        let all = bob.mind.creatures();
        let one = all.iter().find(|c| c.creature_id == 1001);
        if one.is_some_and(|c| c.left == 0.0) {
            assert_eq!(one.unwrap().does(), ZoneCreatureDoes::Down);
            assert_eq!(one.unwrap().kind(), ZoneCreatureKind::Villager);
            break;
        }
    }
}

#[tokio::test]
async fn a_pack_hurts_one_of_the_village_for_all() {
    let at = zone().await;
    let mut ann = Player::join_at(&at, "ann", "rags", [16.0, 0.0, -36.0], false).await;
    let mut bob = Player::join_at(&at, "bob", "rags", [18.0, 0.0, -34.0], false).await;
    loop {
        let smith = ZoneFoe {
            id: "folk 1".into(),
            kind: "villager".into(),
            foot: Some(Vec3F {
                x: 16.0,
                y: 0.0,
                z: -54.0,
            }),
            ..Default::default()
        };
        ann.send(Predictor::lead(vec![smith])).await;
        ann.hear().await;
        bob.hear().await;
        let all = bob.mind.creatures();
        if all.iter().any(|c| c.creature_id == 1001 && c.left < 1.0) {
            break;
        }
    }
    assert!(ann.mind.bites().is_empty() && bob.mind.bites().is_empty());
}

#[tokio::test]
async fn a_foe_one_page_moves_is_seen_struck_and_searched_by_all() {
    let at = zone().await;
    let foot = [40.0, 0.0, 40.0];
    let mut ann = Player::join_at(&at, "ann", "rags", foot, true).await;
    let mut bob = Player::join_at(&at, "bob", "rags", foot, true).await;
    let foe = |x| ZoneFoe {
        id: "3,4,0".into(),
        kind: "skeleton".into(),
        foot: Some(Vec3F { x, y: 0.0, z: 40.0 }),
        below: true,
        ..Default::default()
    };
    ann.send(Predictor::lead(vec![foe(41.0)])).await;
    while bob.mind.foes().is_empty() {
        bob.hear().await;
    }
    bob.send(Predictor::lead(vec![foe(60.0)])).await;
    let blow = || {
        Predictor::blow(ZoneBlow {
            foe: "3,4,0".into(),
            limb: 1,
            harm: 3.0,
            ..Default::default()
        })
    };
    ann.send(blow()).await;
    bob.send(blow()).await;
    for p in [&mut ann, &mut bob] {
        let mut blows = 0;
        loop {
            p.hear().await;
            let told = p.mind.fights();
            blows += told.blows.len();
            if told.fates.iter().any(|f| f.dead) {
                break;
            }
            assert!(p.mind.foes().iter().all(|f| f.foot.unwrap().x == 41.0));
        }
        assert_eq!(blows, 1, "only the other's");
    }
    let search = || {
        Predictor::search(ZoneSearch {
            foe: "3,4,0".into(),
            takes: Some(ZoneTaken {
                r#ref: "coin".into(),
                count: 5,
            }),
            had: 0,
        })
    };
    ann.send(search()).await;
    bob.send(search()).await;
    let mut late = 0;
    for p in [&mut ann, &mut bob] {
        loop {
            p.hear().await;
            let told = p.mind.fights();
            late += told.late.len();
            if told.fates.iter().any(|f| f.taken.len() == 1) {
                break;
            }
        }
    }
    // Who was late may be told a tick after what was taken.
    while late == 0 {
        ann.hear().await;
        bob.hear().await;
        late += ann.mind.fights().late.len() + bob.mind.fights().late.len();
    }
    assert_eq!(late, 1);
    let mut eve = Player::join_at(&at, "eve", "rags", foot, true).await;
    let told = eve.mind.fights();
    assert!(told.anew && told.fates.len() == 1 && told.fates[0].dead);
}

struct Zone {
    ws: String,
    web: String,
    stop: tokio::sync::oneshot::Sender<()>,
    ends: tokio::task::JoinHandle<anyhow::Result<()>>,
}

/// A zone that keeps characters in the file at `path`.
async fn keeps(path: &std::path::Path) -> Zone {
    keeps_for(path, None).await
}

async fn keeps_for(path: &std::path::Path, accounts: Option<Accounts>) -> Zone {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let at = listener.local_addr().unwrap();
    let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
    let saves = Saves::open(path).unwrap();
    let until = async { drop(stopped.await) };
    Zone {
        ws: format!("ws://{at}/ws"),
        web: format!("http://{at}"),
        stop,
        ends: tokio::spawn(psx_zone::server::serve(
            listener,
            accounts,
            None,
            Some(saves),
            None,
            until,
        )),
    }
}

/// A file with one character in its first slot.
fn file(name: &str) -> std::path::PathBuf {
    let path = std::env::temp_dir().join(format!("psx-zone-{name}-{}", std::process::id()));
    for end in ["", "-wal", "-shm"] {
        let _ = std::fs::remove_file(format!("{}{end}", path.display()));
    }
    let saves = Saves::open(&path).unwrap();
    saves.put("anyone", 0, 0, Does::Save("{}")).unwrap();
    path
}

fn on_disk(path: &std::path::Path) -> Sheet {
    let mut all = Saves::open(path).unwrap().all("anyone").unwrap();
    all.remove(0).sheet.unwrap()
}

/// The page finds or loses some coins.
fn deed(page: u32, seq: u32, coins: i32) -> Vec<u8> {
    let kind = if coins < 0 {
        ZoneDeedKind::Used
    } else {
        ZoneDeedKind::Found
    };
    said(zone_client_message::Message::Deed(ZoneDeed {
        seq,
        kind: kind.into(),
        changes: vec![ZoneChange {
            r#ref: "coin".into(),
            by: coins,
        }],
        page,
        ..Default::default()
    }))
}

fn said(message: zone_client_message::Message) -> Vec<u8> {
    ZoneClientMessage {
        message: Some(message),
    }
    .encode_to_vec()
}

fn coins(sheet: &Sheet) -> u32 {
    sheet.have.get("coin").copied().unwrap_or(0)
}

impl Player {
    /// Waits for word of its character that is as asked.
    async fn own(&mut self, is: impl Fn(&ZoneOwn) -> bool) -> ZoneOwn {
        let within = tokio::time::Instant::now() + Duration::from_secs(8);
        loop {
            while !self.mind.owns.is_empty() {
                let own = self.mind.owns.remove(0);
                if is(&own) {
                    return own;
                }
            }
            assert!(tokio::time::Instant::now() < within, "never told so");
            self.hear().await;
        }
    }
}

fn wired_coins(own: &ZoneOwn) -> u32 {
    let have = &own.sheet.as_ref().unwrap().have;
    have.iter()
        .find(|h| h.r#ref == "coin")
        .map_or(0, |h| h.count)
}

#[tokio::test]
async fn deeds_are_answered_and_on_the_disk_after_a_player_is_gone_without_a_word() {
    let path = file("gone");
    let zone = keeps(&path).await;
    let had = coins(&on_disk(&path));
    let mut ann = Player::plays(&zone.ws, 0, 7).await;
    let first = ann.own(|o| o.page == 7).await;
    assert_eq!((first.ack, wired_coins(&first)), (0, had));
    ann.send(deed(0, 1, 2)).await;
    ann.send(deed(0, 2, 1)).await;
    ann.send(deed(0, 2, 1)).await;
    let own = ann.own(|o| o.ack == 2).await;
    assert!(own.refused.is_empty() && own.sheet.is_none());
    let own = ann.own(|o| o.kept == 2).await;
    assert!(own.kept_ms > 0);
    assert_eq!(coins(&on_disk(&path)), had + 3);
    ann.send(deed(0, 3, 1)).await;
    let vitals = ZoneVitals {
        health: 3.0,
        energy: 4.0,
        mana: 5.0,
    };
    ann.send(said(zone_client_message::Message::Vitals(vitals)))
        .await;
    ann.own(|o| o.ack == 3).await;
    drop(ann);
    tokio::time::sleep(Duration::from_millis(1000)).await;
    let sheet = on_disk(&path);
    assert_eq!((coins(&sheet), sheet.ack(7)), (had + 4, 3));
    assert_eq!(sheet.vitals.unwrap().health, 3.0);
    let place = sheet.place.unwrap();
    assert!(!place.below && (place.foot[0], place.foot[2]) == (13.0, 40.0));
    let told = reqwest::get(format!("{}/metrics", zone.web)).await.unwrap();
    let told = told.text().await.unwrap();
    assert!(
        told.contains("psx_zone_deeds_total{kind=\"found\"} 3\n"),
        "{told}"
    );
    assert!(told.contains("psx_zone_characters 1\n"), "{told}");
    std::fs::remove_file(path).unwrap();
}

#[tokio::test]
async fn a_zone_told_to_stop_writes_all_and_the_next_goes_on_from_there() {
    let path = file("stop");
    let (old, new) = (keeps(&path).await, keeps(&path).await);
    let had = coins(&on_disk(&path));
    let mut ann = Player::plays(&old.ws, 0, 7).await;
    for seq in 1..=20 {
        ann.send(deed(0, seq, 1)).await;
    }
    ann.own(|o| o.ack > 0).await;
    old.stop.send(()).unwrap();
    old.ends.await.unwrap().unwrap();
    let kept = on_disk(&path);
    assert!(kept.ack(7) > 0);
    assert_eq!(coins(&kept), had + kept.ack(7));
    assert!(connect_async(&old.ws).await.is_err());

    // The page sends all again and more, and as an earlier one of the page that joins.
    let mut ann = Player::plays(&new.ws, 0, 8).await;
    let before = ann.own(|_| true).await;
    assert_eq!((before.page, before.ack), (7, kept.ack(7)));
    let own = ann.own(|o| o.page == 8).await;
    assert_eq!(wired_coins(&own), coins(&kept));
    for seq in 1..=25 {
        ann.send(deed(7, seq, 1)).await;
    }
    ann.own(|o| o.page == 7 && o.ack == 25).await;
    let own = ann.own(|o| o.page == 8 && o.sheet.is_some()).await;
    assert_eq!(wired_coins(&own), had + 25);
    ann.own(|o| o.page == 7 && o.kept == 25).await;
    std::fs::remove_file(path).unwrap();
}

#[tokio::test]
async fn a_socket_stays_open_until_all_is_written() {
    let path = file("waits");
    let zone = keeps(&path).await;
    let mut ann = Player::plays(&zone.ws, 0, 7).await;
    ann.send(deed(0, 1, 1)).await;
    ann.own(|o| o.kept == 1).await;
    let other = rusqlite::Connection::open(&path).unwrap();
    other.execute_batch("BEGIN IMMEDIATE").unwrap();
    ann.send(deed(0, 2, 1)).await;
    ann.own(|o| o.ack == 2).await;
    zone.stop.send(()).unwrap();
    let until = tokio::time::Instant::now() + Duration::from_millis(1500);
    while let Ok(heard) = tokio::time::timeout_at(until, ann.ws.next()).await {
        assert!(matches!(heard, Some(Ok(_))), "{heard:?}");
    }
    other.execute_batch("COMMIT").unwrap();
    while let Some(Ok(_)) = ann.ws.next().await {}
    assert_eq!(on_disk(&path).ack(7), 2);
    zone.ends.await.unwrap().unwrap();
    std::fs::remove_file(path).unwrap();
}

#[tokio::test]
async fn the_zone_a_character_has_left_for_another_cannot_write_it() {
    let path = file("two");
    let (old, new) = (keeps(&path).await, keeps(&path).await);
    let had = coins(&on_disk(&path));
    let mut ann = Player::plays(&old.ws, 0, 7).await;
    ann.send(deed(0, 1, 1)).await;
    ann.own(|o| o.kept == 1).await;
    let mut late = Player::plays(&new.ws, 0, 8).await;
    late.send(deed(0, 1, 5)).await;
    ann.send(deed(0, 2, -1)).await;
    loop {
        if matches!(ann.hear().await, Heard::Refused(k) if k == i32::from(ZoneRefusalKind::Elsewhere))
        {
            break;
        }
    }
    late.own(|o| (o.page, o.kept) == (8, 1)).await;
    old.stop.send(()).unwrap();
    old.ends.await.unwrap().unwrap();
    assert_eq!(coins(&on_disk(&path)), had + 6);
    std::fs::remove_file(path).unwrap();
}

#[tokio::test]
async fn a_refusal_has_the_whole_sheet_and_goes_to_that_player_alone() {
    let path = file("refused");
    let zone = keeps(&path).await;
    let had = coins(&on_disk(&path));
    let mut ann = Player::plays(&zone.ws, 0, 7).await;
    let mut bob = Player::join(&zone.ws, "bob", "rags").await;
    ann.own(|o| o.sheet.is_some()).await;
    ann.send(deed(0, 1, 1)).await;
    ann.send(deed(0, 2, -30_000)).await;
    let own = ann.own(|o| o.ack == 2).await;
    assert_eq!((own.refused.as_slice(), own.page), (&[2][..], 7));
    assert_eq!(wired_coins(&own), had + 1);
    // One who has no character here has none of this, whatever they send.
    bob.send(deed(0, 1, 1)).await;
    for _ in 0..30 {
        assert_ne!(bob.hear().await, Heard::Own);
    }
    std::fs::remove_file(path).unwrap();
}

#[tokio::test]
async fn a_newer_page_takes_over_with_all_the_older_did() {
    let path = file("newer");
    let zone = keeps(&path).await;
    let had = coins(&on_disk(&path));
    let mut ann = Player::plays(&zone.ws, 0, 7).await;
    for seq in 1..=30 {
        ann.send(deed(0, seq, 1)).await;
    }
    ann.own(|o| o.ack == 30).await;
    let mut late = Player::plays(&zone.ws, 0, 8).await;
    let own = late.own(|o| o.page == 7).await;
    assert_eq!(own.ack, 30);
    assert_eq!(wired_coins(&late.own(|o| o.page == 8).await), had + 30);
    while !matches!(ann.hear().await, Heard::Refused(_)) {}
    if own.kept < 30 {
        late.own(|o| (o.page, o.kept) == (7, 30)).await;
    }
    late.send(deed(0, 1, -1)).await;
    late.own(|o| (o.page, o.kept) == (8, 1)).await;
    assert_eq!(coins(&on_disk(&path)), had + 29);
    std::fs::remove_file(path).unwrap();
}

#[tokio::test]
async fn a_page_another_has_played_since_does_not_take_the_place_back() {
    let path = file("outlived");
    let zone = keeps(&path).await;
    let ann = Player::plays(&zone.ws, 0, 7).await;
    drop(ann);
    let mut late = Player::plays(&zone.ws, 0, 8).await;
    let (mut ws, _) = connect_async(&zone.ws).await.unwrap();
    let mut mind = Predictor::default();
    mind.plays = (Some(0), 7);
    let frame = mind.join("ann", "", [13.0, 0.0, 40.0], false, dressed("rags"));
    ws.send(Message::Binary(frame.into())).await.unwrap();
    let Some(Ok(Message::Binary(told))) = ws.next().await else {
        panic!("it was not told");
    };
    assert_eq!(
        mind.hear(&told),
        Heard::Refused(ZoneRefusalKind::Elsewhere.into())
    );
    late.send(deed(0, 1, 1)).await;
    late.own(|o| (o.page, o.ack) == (8, 1)).await;
    std::fs::remove_file(path).unwrap();
}

#[tokio::test]
async fn more_deeds_than_can_wait_close_the_socket_and_none_is_passed_over() {
    let path = file("many");
    let zone = keeps(&path).await;
    let mut ann = Player::plays(&zone.ws, 0, 7).await;
    for seq in 1..=2000 {
        let frame = Message::Binary(deed(0, seq, -1).into());
        if ann.ws.send(frame).await.is_err() {
            break;
        }
    }
    while let Some(Ok(_)) = ann.ws.next().await {}
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(on_disk(&path).ack(7) >= 512);
    std::fs::remove_file(path).unwrap();
}

#[tokio::test]
async fn a_character_erased_while_it_is_played_stays_erased() {
    let path = file("erased");
    let zone = keeps(&path).await;
    let mut ann = Player::plays(&zone.ws, 0, 7).await;
    ann.send(deed(0, 1, 1)).await;
    ann.own(|o| o.ack == 1).await;
    let web = reqwest::Client::new();
    let all = || async {
        let told = web.get(format!("{}/saves", zone.web)).send().await.unwrap();
        told.text().await.unwrap()
    };
    // The one that is played is told of, before it is on the disk.
    assert!(all().await.contains("[[7,1]]"));
    let one = format!("{}/saves/0?revision=1&page=7", zone.web);
    assert_eq!(web.delete(one).send().await.unwrap().status(), 200);
    while !matches!(ann.hear().await, Heard::Refused(_)) {}
    tokio::time::sleep(Duration::from_millis(500)).await;
    let none = r#"{"saves":[{"slot":0,"revision":2,"save":null,"sheet":null,"sheet_ms":null}]}"#;
    assert_eq!(all().await, none);
    let one = format!("{}/saves/0?revision=2&adopts=1&page=7", zone.web);
    let put = web.put(one).body("{}").send().await.unwrap();
    assert_eq!(put.text().await.unwrap(), r#"{"revision":3}"#);
    assert_eq!(on_disk(&path), Sheet::starter());
    std::fs::remove_file(path).unwrap();
}

#[tokio::test]
async fn one_who_joins_before_their_first_save_keeps_what_they_did() {
    let path = file("unborn");
    let zone = keeps(&path).await;
    let mut ann = Player::plays(&zone.ws, 1, 7).await;
    ann.send(deed(0, 1, 1)).await;
    ann.own(|o| o.ack == 1).await;
    let one = format!("{}/saves/1?revision=0&page=7", zone.web);
    let put = reqwest::Client::new().put(one).body("{}");
    assert_eq!(put.send().await.unwrap().status(), 200);
    ann.own(|o| o.kept == 1).await;
    let all = Saves::open(&path).unwrap().all("anyone").unwrap();
    let sheet = all[1].sheet.as_ref().unwrap();
    assert_eq!(coins(sheet), coins(&Sheet::starter()) + 1);
    std::fs::remove_file(path).unwrap();
}

/// Takes something from a source, as page 0, which is the one that joined.
fn moved(seq: u32, kind: ZoneSourceKind, id: &str, (what, by): (&str, u32)) -> Vec<u8> {
    let source = ZoneSource {
        kind: kind.into(),
        id: id.into(),
    };
    said(zone_client_message::Message::Deed(ZoneDeed {
        seq,
        kind: ZoneDeedKind::Moved.into(),
        changes: vec![ZoneChange {
            r#ref: what.into(),
            by: by as i32,
        }],
        from: Some(ZonePlace {
            place: Some(zone_place::Place::Source(source)),
        }),
        ..Default::default()
    }))
}

#[tokio::test]
async fn a_chest_two_players_open_goes_to_the_first_and_refusals_are_counted() {
    let path = file("chest");
    Saves::open(&path)
        .unwrap()
        .put("anyone", 1, 0, Does::Save("{}"))
        .unwrap();
    let zone = keeps(&path).await;
    let chest = sources::all(ZoneSourceKind::Prop).next().unwrap();
    let has = sources::held(ZoneSourceKind::Prop, chest).unwrap()[0];
    let mut ann = Player::plays(&zone.ws, 0, 7).await;
    ann.send(moved(1, ZoneSourceKind::Prop, chest, has)).await;
    assert!(ann.own(|o| o.ack == 1).await.refused.is_empty());
    // An account has one seat, so the other comes after.
    drop(ann);
    let mut bob = Player::plays(&zone.ws, 1, 8).await;
    bob.send(moved(1, ZoneSourceKind::Prop, chest, (has.0, 1)))
        .await;
    bob.send(moved(2, ZoneSourceKind::Prop, "9999,9999,0", has))
        .await;
    let own = bob.own(|o| o.ack == 2).await;
    assert_eq!(own.refused, [1, 2]);
    assert_eq!(own.sheet.unwrap().have, Sheet::starter().wire().have);
    let told = reqwest::get(format!("{}/metrics", zone.web)).await.unwrap();
    let told = told.text().await.unwrap();
    for line in [
        "psx_zone_deeds_total{kind=\"moved\"} 3\n",
        "psx_zone_deeds_refused_total{kind=\"moved\"} 2\n",
        "psx_zone_moves_refused_total{source=\"prop\",reason=\"spent\"} 1\n",
        "psx_zone_moves_refused_total{source=\"prop\",reason=\"unknown\"} 1\n",
        "psx_zone_moves_refused_total{source=\"prop\",reason=\"allowance\"} 0\n",
        "psx_zone_deeds_fell_total 0\n",
    ] {
        assert!(told.contains(line), "{line}{told}");
    }
    std::fs::remove_file(path).unwrap();
}

#[tokio::test]
async fn what_is_taken_of_the_dead_by_a_deed_is_gone_for_all_and_their_search_is_passed_over() {
    let path = file("spoils");
    let zone = keeps(&path).await;
    let id = sources::all(ZoneSourceKind::Foe).next().unwrap();
    let (what, most) = sources::held(ZoneSourceKind::Foe, id).unwrap()[0];
    let foot = [40.0, 0.0, 40.0];
    let mut ann = Player::join_as(&zone.ws, "ann", "rags", (foot, true), (Some(0), 7)).await;
    let mut bob = Player::join_at(&zone.ws, "bob", "rags", foot, true).await;
    let foe = ZoneFoe {
        id: id.into(),
        kind: "skeleton".into(),
        foot: Some(Vec3F {
            x: 41.0,
            y: 0.0,
            z: 40.0,
        }),
        below: true,
        ..Default::default()
    };
    ann.send(Predictor::lead(vec![foe])).await;
    while bob.mind.foes().is_empty() {
        bob.hear().await;
    }
    ann.send(Predictor::blow(ZoneBlow {
        foe: id.into(),
        limb: 1,
        harm: 99.0,
        ..Default::default()
    }))
    .await;
    let search = |count, had| {
        let takes = Some(ZoneTaken {
            r#ref: what.into(),
            count,
        });
        Predictor::search(ZoneSearch {
            foe: id.into(),
            takes,
            had,
        })
    };
    ann.send(search(most, 0)).await;
    ann.send(moved(1, ZoneSourceKind::Foe, id, (what, 1))).await;
    assert!(ann.own(|o| o.ack == 1).await.refused.is_empty());
    let mut taken = Vec::new();
    while taken.is_empty() {
        bob.hear().await;
        let fates = bob.mind.fights().fates;
        taken = fates
            .into_iter()
            .filter(|f| f.foe == id)
            .flat_map(|f| f.taken)
            .collect();
    }
    assert_eq!((taken[0].r#ref.as_str(), taken[0].count), (what, 1));
    // What a guest had after is not there for a deed.
    if most > 1 {
        bob.send(search(most - 1, 1)).await;
        loop {
            ann.hear().await;
            let fates = ann.mind.fights().fates;
            if fates
                .iter()
                .any(|f| f.taken.iter().any(|t| t.count == most))
            {
                break;
            }
        }
    }
    ann.send(moved(2, ZoneSourceKind::Foe, id, (what, 1))).await;
    assert_eq!(ann.own(|o| o.ack == 2).await.refused, [2]);
    ann.own(|o| o.kept == 2).await;

    // The next zone tells of it as this one did.
    zone.stop.send(()).unwrap();
    zone.ends.await.unwrap().unwrap();
    let next = keeps(&path).await;
    let mut eve = Player::join_at(&next.ws, "eve", "rags", foot, true).await;
    let foe = ZoneFoe {
        id: id.into(),
        kind: "skeleton".into(),
        foot: Some(Vec3F {
            x: 41.0,
            y: 0.0,
            z: 40.0,
        }),
        below: true,
        ..Default::default()
    };
    eve.send(Predictor::lead(vec![foe])).await;
    let mut cat = Player::join_at(&next.ws, "cat", "rags", foot, true).await;
    loop {
        cat.hear().await;
        let fates = cat.mind.fights().fates;
        if let Some(fate) = fates.iter().find(|f| f.foe == id) {
            assert_eq!(fate.taken[0].count, 1, "the file has what deeds took");
            break;
        }
    }
    std::fs::remove_file(path).unwrap();
}

#[tokio::test]
async fn a_page_that_knows_nothing_of_places_plays_only_as_a_guest() {
    let path = file("knows");
    let zone = keeps(&path).await;
    for (slot, seated) in [(Some(0), false), (None, true)] {
        let (mut ws, _) = connect_async(&zone.ws).await.unwrap();
        let mut mind = Predictor::default();
        mind.plays = (slot, 7);
        let frame = mind.join("ann", "", [13.0, 0.0, 40.0], false, dressed("rags"));
        let mut join = ZoneClientMessage::decode(&*frame).unwrap();
        let Some(zone_client_message::Message::Join(j)) = &mut join.message else {
            panic!("not a join");
        };
        j.knows = 0;
        ws.send(Message::Binary(join.encode_to_vec().into()))
            .await
            .unwrap();
        let Some(Ok(Message::Binary(told))) = ws.next().await else {
            panic!("it was not told");
        };
        match mind.hear(&told) {
            Heard::Welcome(_) => assert!(seated && mind.knows == psx_zone::hub::KNOWS),
            heard => assert!(!seated && heard == Heard::Refused(ZoneRefusalKind::Ground.into())),
        }
    }
    std::fs::remove_file(path).unwrap();
}

#[tokio::test]
async fn what_was_broken_or_emptied_is_so_after_a_restart() {
    let path = file("broken");
    let zone = keeps(&path).await;
    let kind = ZoneSourceKind::Prop;
    let all = |id| sources::held(kind, id).unwrap();
    // Three in one block, one of them with more in it than is taken.
    let block = |id: &str| id.rsplit_once(',').unwrap().0.to_owned();
    let first = sources::all(kind).find(|id| all(id)[0].1 > 1).unwrap();
    let mut rest = sources::all(kind).filter(|id| *id != first && block(id) == block(first));
    let [emptied, picked] = [(); 2].map(|()| rest.next().unwrap());
    let at: Vec<f32> = block(first)
        .split(',')
        .map(|n| n.parse().unwrap())
        .collect();
    let foot = [(at[0] + 0.5) * 38.4, 0.0, (at[1] + 0.5) * 38.4];
    let mut ann = Player::join_as(&zone.ws, "ann", "rags", (foot, true), (Some(0), 7)).await;
    for id in [first, emptied] {
        ann.send(Predictor::mark(mark(id, ZoneMarkKind::Blows, 3)))
            .await;
    }
    ann.send(moved(1, kind, first, (all(first)[0].0, 1))).await;
    let mut seq = 1;
    for id in [emptied, picked] {
        for has in all(id) {
            seq += 1;
            ann.send(moved(seq, kind, id, *has)).await;
        }
    }
    let own = ann.own(|o| o.ack == seq).await;
    assert!(own.refused.is_empty());
    tokio::time::sleep(Duration::from_millis(1500)).await;
    zone.stop.send(()).unwrap();
    zone.ends.await.unwrap().unwrap();

    let next = keeps(&path).await;
    let mut bob = Player::join_at(&next.ws, "bob", "rags", foot, true).await;
    let mut told = bob.mind.marks().1;
    for _ in 0..30 {
        bob.hear().await;
        told.extend(bob.mind.marks().1);
    }
    // One who joins as the zone starts may hear it in the welcome and as news.
    let by = |a: &ZoneMark, b: &ZoneMark| (a.kind, &a.id).cmp(&(b.kind, &b.id));
    told.retain(|m| m.id != "cage");
    told.sort_unstable_by(by);
    told.dedup();
    let blows = [first, emptied].map(|id| mark(id, ZoneMarkKind::Blows, 3));
    let worked = [first, emptied, picked].map(|id| mark(id, ZoneMarkKind::Worked, 1));
    let mut all: Vec<_> = blows.into_iter().chain(worked).collect();
    all.sort_unstable_by(by);
    assert_eq!(told, all);

    let ask = ZoneAsk {
        number: 4,
        house: format!("loot {picked}"),
        ask: Some(zone_ask::Ask::Take(0)),
    };
    bob.send(Predictor::ask(ask)).await;
    assert!(bob.answered().await.contains(&Thing::Answered(4, false)));
    std::fs::remove_file(path).unwrap();
}

#[tokio::test]
async fn what_one_with_a_character_takes_from_a_house_is_gone_for_all_and_after_a_restart() {
    let path = file("house");
    let zone = keeps(&path).await;
    let (house, id, item, foot) = laid();
    let mut ann = Player::join_as(&zone.ws, "ann", "rags", (foot, false), (Some(0), 7)).await;
    let mut bob = Player::join_at(&zone.ws, "bob", "rags", foot, false).await;
    let ask = |number| {
        Predictor::ask(ZoneAsk {
            number,
            house: house.clone(),
            ask: Some(zone_ask::Ask::Take(id)),
        })
    };
    let takes = |seq| {
        let shelf = ZoneShelf {
            house: house.clone(),
            at: Some(zone_shelf::At::Take(id)),
        };
        let place = |place| Some(ZonePlace { place: Some(place) });
        said(zone_client_message::Message::Deed(ZoneDeed {
            seq,
            kind: ZoneDeedKind::Moved.into(),
            changes: vec![ZoneChange {
                r#ref: item.clone(),
                by: 1,
            }],
            from: place(zone_place::Place::Shelf(shelf)),
            to: place(zone_place::Place::Bag("saddle:0".into())),
            ..Default::default()
        }))
    };
    // Only a guest asks for it so.
    ann.mind.things();
    ann.send(ask(3)).await;
    assert_eq!(ann.answered().await, [Thing::Answered(3, false)]);
    ann.send(takes(1)).await;
    let own = ann.own(|o| o.ack == 1).await;
    assert!(own.refused.is_empty() && own.kept == 1, "{own:?}");
    let is = |sheet: &Sheet| sheet.bags.as_ref().unwrap()["saddle:0"][&item];
    assert_eq!(is(&on_disk(&path)), 1);
    let gone = Thing::Changed(kbve_proto::kbve::chuckrpg::v1::ZoneThing {
        house: house.clone(),
        change: Some(zone_thing::Change::Taken(id)),
    });
    while !bob.mind.things().contains(&gone) {
        bob.hear().await;
    }
    bob.send(ask(4)).await;
    assert_eq!(bob.answered().await, [Thing::Answered(4, false)]);
    zone.stop.send(()).unwrap();
    zone.ends.await.unwrap().unwrap();

    let next = keeps(&path).await;
    let mut ann = Player::join_as(&next.ws, "ann", "rags", (foot, false), (Some(0), 7)).await;
    assert!(ann.mind.things().contains(&gone));
    ann.send(takes(1)).await;
    ann.send(takes(2)).await;
    assert_eq!(ann.own(|o| o.ack == 2).await.refused, [2]);
    ann.own(|o| o.kept == 2).await;
    assert_eq!(is(&on_disk(&path)), 1);
    let told = reqwest::get(format!("{}/metrics", next.web)).await.unwrap();
    let line = "psx_zone_moves_refused_total{source=\"shelf\",reason=\"spent\"} 1\n";
    assert!(told.text().await.unwrap().contains(line));
    std::fs::remove_file(path).unwrap();
}

fn lays(seq: u32, (x, z): (f32, f32), count: u32) -> Vec<u8> {
    let loose = ZoneLoose {
        number: 1,
        item: Some(HeldItem {
            item_ref: "coin".into(),
            count,
            ..Default::default()
        }),
        ..Default::default()
    };
    said(zone_client_message::Message::Deed(ZoneDeed {
        seq,
        kind: ZoneDeedKind::Laid.into(),
        changes: vec![ZoneChange {
            r#ref: "coin".into(),
            by: -(count as i32),
        }],
        to: Some(ZonePlace {
            place: Some(zone_place::Place::Lying(ZoneLying::default())),
        }),
        heap: Some(ZoneHeap {
            at: Some(Vec3F { x, y: 0.0, z }),
            below: false,
            items: vec![loose],
        }),
        ..Default::default()
    }))
}

fn picks(seq: u32, heap: u64, by: i32) -> Vec<u8> {
    let lying = ZoneLying {
        heap,
        number: 1,
        ..Default::default()
    };
    said(zone_client_message::Message::Deed(ZoneDeed {
        seq,
        kind: ZoneDeedKind::Moved.into(),
        changes: vec![ZoneChange {
            r#ref: "coin".into(),
            by,
        }],
        from: Some(ZonePlace {
            place: Some(zone_place::Place::Lying(lying)),
        }),
        ..Default::default()
    }))
}

impl Player {
    /// Which of its deeds were refused, once all up to `ack` are on the disk.
    async fn refused(&mut self, ack: u32) -> Vec<u32> {
        let mut all = Vec::new();
        loop {
            let own = self.own(|_| true).await;
            all.extend(own.refused);
            if own.kept >= ack {
                return all;
            }
        }
    }

    /// The next it is told of the ground that is as asked.
    async fn lies(&mut self, is: impl Fn(&ZoneLies) -> bool) -> ZoneLies {
        let within = tokio::time::Instant::now() + Duration::from_secs(8);
        loop {
            let all = std::mem::take(&mut self.mind.lies.1);
            if let Some(one) = all.into_iter().find(&is) {
                return one;
            }
            assert!(tokio::time::Instant::now() < within, "never told so");
            self.hear().await;
        }
    }
}

#[tokio::test]
async fn a_heap_is_seen_by_who_is_near_and_who_comes_later_and_a_guest_takes_nothing_of_it() {
    let path = file("ground");
    Saves::open(&path)
        .unwrap()
        .put("anyone", 1, 0, Does::Save("{}"))
        .unwrap();
    let zone = keeps(&path).await;
    let mut guest = Player::join(&zone.ws, "guest", "rags").await;
    let mut ann = Player::plays(&zone.ws, 0, 7).await;
    let had = wired_coins(&ann.own(|o| o.page == 7).await);
    ann.send(lays(1, (900.0, 40.0), 4)).await;
    ann.send(lays(2, (14.0, 40.0), 4)).await;
    let hers = ann.lies(|l| l.heap.is_some()).await;
    assert_eq!((hers.page, hers.seq), (7, 2));
    assert_eq!(Some(hers.player_id), ann.mind.me().map(|m| m.id));
    assert_eq!(ann.refused(2).await, [1]);
    let seen = guest.lies(|l| l.heap.is_some()).await;
    assert_eq!((seen.id, seen.page, seen.seq), (hers.id, 0, 0));
    assert_eq!((seen.heap, seen.player_id), (hers.heap, hers.player_id));

    guest.send(picks(1, hers.id, 4)).await;
    ann.send(picks(3, hers.id, 1)).await;
    let left = guest.lies(|l| l.id == hers.id).await.heap.unwrap();
    assert_eq!(left.items[0].item.as_ref().unwrap().count, 3);
    drop(ann);

    let mut bob = Player::plays(&zone.ws, 1, 8).await;
    let (whole, _) = bob.mind.lies;
    assert!(whole);
    let there = bob.lies(|l| l.id == hers.id).await;
    assert_eq!((there.player_id, there.page), (0, 0));
    bob.send(picks(1, hers.id, 3)).await;
    bob.send(picks(2, hers.id, 1)).await;
    assert_eq!(bob.refused(2).await, [2]);
    let gone = guest.lies(|l| l.id == hers.id).await;
    assert!(gone.heap.is_none_or(|h| h.items.is_empty()));
    let all = Saves::open(&path).unwrap().all("anyone").unwrap();
    let kept: Vec<_> = all
        .iter()
        .map(|k| coins(k.sheet.as_ref().unwrap()))
        .collect();
    assert_eq!(kept, [had - 3, had + 3]);
    std::fs::remove_file(path).unwrap();
}

/// The public half of the key that signed `SIGNED`, whose private half is in the tests of `jedi`.
const KEYS: &str = r#"{"keys":[{"kty":"EC","crv":"P-256","x":"j2rgEJLo0gRbAeA7u7aJQ--x7yD-5Msn89qQ5z8n_Qo","y":"cZ5wojMrGz-Qb795EnDmyq5goqENH5NfmMgykx-KJV8","kid":"test-es256","alg":"ES256","use":"sig"}]}"#;
const HEAD: &str = "eyJhbGciOiJFUzI1NiIsInR5cCI6IkpXVCIsImtpZCI6InRlc3QtZXMyNTYifQ";
/// Each account's claims, which hold until 2100, and what they were signed with.
const SIGNED: [(&str, &str, &str); 2] = [
    (
        "ann",
        "eyJzdWIiOiJhbm4iLCJhdWQiOiJhdXRoZW50aWNhdGVkIiwia2J2ZV91c2VybmFtZSI6ImFubiIsImV4cCI6NDEwMjQ0NDgwMH0",
        "Krg0OEj7E4xgh8bmff7gKa6JluGOKl4jCRxh_0I1OCI-ixQstqX1ZoEQka2Qh0v-l0nH3XFr1fWWBtP0x0neew",
    ),
    (
        "bob",
        "eyJzdWIiOiJib2IiLCJhdWQiOiJhdXRoZW50aWNhdGVkIiwia2J2ZV91c2VybmFtZSI6ImJvYiIsImV4cCI6NDEwMjQ0NDgwMH0",
        "WqrjQqhdPlVvurAwex2ucB3-bkw9-9XTmIH80SZatCzQIA-afcw2MxRmSyWqf05xuCXgr078LRR9pZlNCHjrJA",
    ),
];

/// Accounts as the site has them.
async fn accounts() -> Accounts {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let at = format!("http://{}", listener.local_addr().unwrap());
    let keys = axum::Router::new().route(
        "/auth/v1/.well-known/jwks.json",
        axum::routing::get(|| async { KEYS }),
    );
    tokio::spawn(async { axum::serve(listener, keys).await });
    let accounts = Accounts::at(&at);
    accounts.start().await;
    accounts
}

/// A zone for two accounts with a character each, in a file.
async fn trades(name: &str) -> (std::path::PathBuf, Zone) {
    let path = file(name);
    let saves = Saves::open(&path).unwrap();
    for (name, ..) in SIGNED {
        saves.put(name, 0, 0, Does::Save("{}")).unwrap();
    }
    let zone = keeps_for(&path, Some(accounts().await)).await;
    (path, zone)
}

/// How many coins and arrows both have in the file.
fn purses(saves: &Saves) -> [[u32; 2]; 2] {
    SIGNED.map(|(name, ..)| {
        let sheet = saves.all(name).unwrap().remove(0).sheet.unwrap();
        ["coin", "arrow"].map(|item| sheet.have.get(item).copied().unwrap_or(0))
    })
}

fn pile(item: &str, count: u32) -> ZoneLoose {
    ZoneLoose {
        number: 1,
        item: Some(HeldItem {
            item_ref: item.into(),
            count,
            ..Default::default()
        }),
        ..Default::default()
    }
}

impl Player {
    async fn signed(at: &str, which: usize, page: u32) -> Self {
        Self::signed_at(at, which, page, ([13.0, 0.0, 40.0], false)).await
    }

    async fn signed_at(at: &str, which: usize, page: u32, (foot, below): ([f32; 3], bool)) -> Self {
        let (name, claims, by) = SIGNED[which];
        let (mut ws, _) = connect_async(at).await.unwrap();
        let mut mind = Predictor::default();
        mind.plays = (Some(0), page);
        let token = [HEAD, claims, by].join(".");
        let frame = mind.join(name, &token, foot, below, dressed("rags"));
        ws.send(Message::Binary(frame.into())).await.unwrap();
        let mut p = Self { ws, mind };
        assert!(matches!(p.hear().await, Heard::Welcome(_)));
        while p.mind.me().is_none() {
            p.hear().await;
        }
        p
    }

    /// Waits until the zone has them at `foot` in the dungeon.
    async fn stands(&mut self, foot: [f32; 3]) {
        let within = Instant::now() + Duration::from_secs(10);
        while self.mind.me().unwrap().foot != foot {
            assert!(Instant::now() < within, "never at {foot:?}");
            let input = Input {
                ride: Some(Ride { foot }),
                ..Input::default()
            };
            let frame = self.mind.input(input, Hands::default()).unwrap();
            self.send(frame).await;
            while self.mind.pending() > 0 {
                self.hear().await;
            }
        }
    }

    async fn id_of(&mut self, name: &str) -> u32 {
        loop {
            if let Some(m) = self.mind.members().find(|m| m.name == name) {
                return m.player_id;
            }
            self.hear().await;
        }
    }

    async fn trade(&mut self, does: ZoneTradeDoes, player: u32, items: &[ZoneLoose], table: u32) {
        let frame = Predictor::trade(ZoneTrade {
            does: does.into(),
            player,
            items: items.to_vec(),
            table,
        });
        self.send(frame).await;
    }

    async fn table(&mut self, is: impl Fn(&ZoneTable) -> bool) -> ZoneTable {
        let within = tokio::time::Instant::now() + Duration::from_secs(20);
        loop {
            if let Some(table) = self.mind.table.clone().filter(|t| is(t)) {
                return table;
            }
            let last = &self.mind.table;
            assert!(tokio::time::Instant::now() < within, "never so: {last:?}");
            self.hear().await;
        }
    }
}

/// Has both sit at a table with ten coins of hers and two arrows of his on it.
async fn sits(ann: &mut Player, bob: &mut Player) -> u32 {
    let his = ann.id_of("bob").await;
    ann.trade(ZoneTradeDoes::Ask, his, &[], 0).await;
    let asked = |t: &ZoneTable| t.stands() == ZoneTableStands::Asked;
    let hers = bob.table(asked).await.player;
    bob.trade(ZoneTradeDoes::Accept, hers, &[], 0).await;
    ann.table(|t| t.stands() == ZoneTableStands::Open).await;
    ann.trade(ZoneTradeDoes::Offer, 0, &[pile("coin", 10)], 0)
        .await;
    bob.trade(ZoneTradeDoes::Offer, 0, &[pile("arrow", 2)], 0)
        .await;
    let both = |t: &ZoneTable| !t.mine.is_empty() && !t.theirs.is_empty();
    let table = ann.table(both).await.table;
    assert_eq!(bob.table(both).await.table, table);
    table
}

#[tokio::test]
async fn two_trade_and_hear_so_once_it_is_on_the_disk() {
    let (path, zone) = trades("trade").await;
    let saves = Saves::open(&path).unwrap();
    let was = purses(&saves);
    let mut ann = Player::signed(&zone.ws, 0, 7).await;
    let mut bob = Player::signed(&zone.ws, 1, 8).await;
    let table = sits(&mut ann, &mut bob).await;
    let file = rusqlite::Connection::open(&path).unwrap();
    file.busy_timeout(Duration::from_secs(5)).unwrap();
    file.execute_batch("BEGIN IMMEDIATE").unwrap();
    ann.trade(ZoneTradeDoes::Agree, 0, &[], table).await;
    bob.trade(ZoneTradeDoes::Agree, 0, &[], table).await;
    ann.table(|t| t.agreed && t.they_agreed).await;
    let late = tokio::time::Instant::now() + Duration::from_secs(2);
    while tokio::time::Instant::now() < late {
        ann.hear().await;
        let stands = ann.mind.table.as_ref().unwrap().stands();
        assert_eq!(stands, ZoneTableStands::Open);
    }
    assert_eq!(purses(&saves), was);
    file.execute_batch("COMMIT").unwrap();
    let mut due = was;
    due[0] = [was[0][0] - 10, was[0][1] + 2];
    due[1] = [was[1][0] + 10, was[1][1] - 2];
    for (p, due) in [&mut ann, &mut bob].into_iter().zip(due) {
        p.table(|t| t.stands() == ZoneTableStands::Done).await;
        p.mind.owns.clear();
        let own = p.own(|o| o.sheet.is_some()).await;
        assert_eq!(wired_coins(&own), due[0]);
    }
    assert_eq!(purses(&saves), due);

    // Her page has the trade with her saves, and whether the last of those has settled it.
    let http = reqwest::Client::new();
    let token = [HEAD, SIGNED[0].1, SIGNED[0].2].join(".");
    let deals = async || {
        let asked = http.get(format!("{}/saves", zone.web)).bearer_auth(&token);
        let all = asked.send().await.unwrap().text().await.unwrap();
        let all: serde_json::Value = serde_json::from_str(&all).unwrap();
        all["saves"][0]["sheet"]["deals"].clone()
    };
    assert_eq!(
        deals().await,
        serde_json::json!([{
            "table": table,
            "gave": [{ "item": "coin", "count": 10 }],
            "got": [{ "item": "arrow", "count": 2 }],
        }])
    );
    let settles = format!("{{\"settled\":[{table}]}}");
    for (n, save) in ["{}", &settles, "{}"].into_iter().enumerate() {
        let at = format!("{}/saves/0?revision={}&page=7", zone.web, n + 1);
        let put = http.put(at).bearer_auth(&token).body(save.to_owned());
        assert!(put.send().await.unwrap().status().is_success());
        let deals = deals().await;
        assert_eq!(
            (&deals[0]["table"], &deals[1]),
            (&table.into(), &serde_json::Value::Null)
        );
        assert_eq!(deals[0]["settled"] == true, n == 1);
    }
    std::fs::remove_file(path).unwrap();
}

#[tokio::test]
async fn a_zone_that_stops_as_two_agree_leaves_all_of_it_or_none() {
    let (path, zone) = trades("trade-stops").await;
    let saves = Saves::open(&path).unwrap();
    let was = purses(&saves);
    let mut ann = Player::signed(&zone.ws, 0, 7).await;
    let mut bob = Player::signed(&zone.ws, 1, 8).await;
    let table = sits(&mut ann, &mut bob).await;
    ann.trade(ZoneTradeDoes::Agree, 0, &[], table).await;
    bob.trade(ZoneTradeDoes::Agree, 0, &[], table).await;
    ann.table(|t| t.agreed && t.they_agreed).await;
    zone.stop.send(()).unwrap();
    zone.ends.await.unwrap().unwrap();
    let mut done = was;
    done[0] = [was[0][0] - 10, was[0][1] + 2];
    done[1] = [was[1][0] + 10, was[1][1] - 2];
    let now = purses(&saves);
    assert!(now == was || now == done, "{was:?} {now:?}");
    std::fs::remove_file(path).unwrap();
}

/// Their pages are the same ones before and after, as those of a paused game are.
#[tokio::test]
async fn a_table_is_not_there_after_a_restart_and_a_trade_is_struck_for_both_or_none() {
    for (n, says) in ["open", "half", "agreed", "struck"].into_iter().enumerate() {
        let (path, zone) = trades(&format!("trade-restart-{n}")).await;
        let saves = Saves::open(&path).unwrap();
        let was = purses(&saves);
        let swapped =
            |[ann, bob]: [[u32; 2]; 2]| [[ann[0] - 10, ann[1] + 2], [bob[0] + 10, bob[1] - 2]];
        let mut ann = Player::signed(&zone.ws, 0, 7).await;
        let mut bob = Player::signed(&zone.ws, 1, 8).await;
        let table = sits(&mut ann, &mut bob).await;
        if says != "open" {
            ann.trade(ZoneTradeDoes::Agree, 0, &[], table).await;
            bob.table(|t| t.they_agreed).await;
        }
        if n > 1 {
            bob.trade(ZoneTradeDoes::Agree, 0, &[], table).await;
        }
        match says {
            "agreed" => drop(ann.table(|t| t.agreed && t.they_agreed).await),
            "struck" => drop(ann.table(|t| t.stands() == ZoneTableStands::Done).await),
            _ => {}
        }
        zone.stop.send(()).unwrap();
        zone.ends.await.unwrap().unwrap();
        let kept = purses(&saves);
        let done = kept == swapped(was);
        assert!(done || kept == was, "{says}: {was:?} {kept:?}");
        assert!(says == "agreed" || done == (says == "struck"), "{says}");

        let zone = keeps_for(&path, Some(accounts().await)).await;
        let mut ann = Player::signed(&zone.ws, 0, 7).await;
        let mut bob = Player::signed(&zone.ws, 1, 8).await;
        for (p, kept) in [&mut ann, &mut bob].into_iter().zip(kept) {
            let own = p.own(|o| o.sheet.is_some()).await;
            assert_eq!(wired_coins(&own), kept[0], "{says}");
            let deals = own.sheet.unwrap().deals.into_iter().map(|d| d.table);
            let due: &[u32] = if done { &[table] } else { &[] };
            assert_eq!(deals.collect::<Vec<_>>(), due, "{says}");
        }
        // A yes that is said again is to no table.
        ann.trade(ZoneTradeDoes::Agree, 0, &[], table).await;
        bob.trade(ZoneTradeDoes::Agree, 0, &[], table).await;
        let next = sits(&mut ann, &mut bob).await;
        assert_ne!(next, table, "{says}");
        assert_eq!(purses(&saves), kept, "{says}");
        ann.trade(ZoneTradeDoes::Agree, 0, &[], next).await;
        bob.trade(ZoneTradeDoes::Agree, 0, &[], next).await;
        for p in [&mut ann, &mut bob] {
            p.table(|t| t.stands() == ZoneTableStands::Done).await;
        }
        assert_eq!(purses(&saves), swapped(kept), "{says}");
        zone.stop.send(()).unwrap();
        zone.ends.await.unwrap().unwrap();
        std::fs::remove_file(path).unwrap();
    }
}

#[tokio::test]
async fn one_who_joins_in_another_tab_or_leaves_is_at_no_table() {
    let (path, zone) = trades("trade-tabs").await;
    let saves = Saves::open(&path).unwrap();
    let was = purses(&saves);
    let mut ann = Player::signed(&zone.ws, 0, 7).await;
    let mut bob = Player::signed(&zone.ws, 1, 8).await;
    let table = sits(&mut ann, &mut bob).await;
    ann.trade(ZoneTradeDoes::Agree, 0, &[], table).await;
    bob.table(|t| t.they_agreed).await;
    let mut ann = Player::signed(&zone.ws, 0, 9).await;
    bob.table(|t| t.stands() == ZoneTableStands::Ended).await;
    bob.trade(ZoneTradeDoes::Agree, 0, &[], table).await;
    sits(&mut ann, &mut bob).await;
    ann.ws.close(None).await.unwrap();
    bob.table(|t| t.stands() == ZoneTableStands::Ended).await;
    assert_eq!(purses(&saves), was);
    std::fs::remove_file(path).unwrap();
}

#[tokio::test]
async fn a_table_ends_with_nothing_given_as_one_walks_off_or_takes_the_stairs_or_the_lift() {
    let (path, zone) = trades("trade-off").await;
    let saves = Saves::open(&path).unwrap();
    let was = purses(&saves);
    let floor = SPAN * APART;
    let green = ([0.0; 3], [2.0, 0.0, 0.0]);
    let [x, z] = cage::MIDDLE;
    let lift = ([x, 0.0, z], [x, 0.0, z + 1.0]);
    let mut ann = Player::signed_at(&zone.ws, 0, 7, (green.0, true)).await;
    let mut bob = Player::signed_at(&zone.ws, 1, 8, (green.1, true)).await;
    // Where both are, where he goes, and whether she has him in full there.
    for ((hers, his), to, whole) in [
        (green, [120.0, 0.0, 0.0], true),
        (green, [135.0, 0.0, 0.0], true),
        (green, [136.0, 0.0, 0.0], false),
        (green, [2.0 + floor, 0.0, 0.0], false),
        (lift, [x + floor, 0.0, z + 1.0], true),
    ] {
        ann.stands(hers).await;
        bob.stands(his).await;
        let table = sits(&mut ann, &mut bob).await;
        ann.trade(ZoneTradeDoes::Agree, 0, &[], table).await;
        bob.table(|t| t.they_agreed).await;
        bob.stands(to).await;
        for p in [&mut ann, &mut bob] {
            p.table(|t| t.stands() == ZoneTableStands::Ended).await;
        }
        bob.trade(ZoneTradeDoes::Agree, 0, &[], table).await;
        let [tx, ty, tz] = to;
        let there = Some(Vec3F {
            x: tx,
            y: ty,
            z: tz,
        });
        while ann.mind.others()[0].foot != there {
            ann.hear().await;
        }
        assert_eq!(ann.mind.others()[0].pose.is_some(), whole, "{to:?}");
        let him = ann.id_of("bob").await;
        ann.mind.table = None;
        ann.trade(ZoneTradeDoes::Ask, him, &[], 0).await;
        let no = ann.table(|_| true).await;
        assert_eq!((no.stands(), no.player), (ZoneTableStands::Ended, him));
        // One who says nothing for long is let go of.
        ann.walk(0.0, 1, Hands::default()).await;
    }
    zone.stop.send(()).unwrap();
    zone.ends.await.unwrap().unwrap();
    assert_eq!(purses(&saves), was);
    std::fs::remove_file(path).unwrap();
}

#[tokio::test]
async fn one_who_leaves_is_heard_however_much_they_said_before() {
    let (path, zone) = trades("trade-flood").await;
    let mut ann = Player::signed(&zone.ws, 0, 7).await;
    let mut bob = Player::signed(&zone.ws, 1, 8).await;
    let table = sits(&mut ann, &mut bob).await;
    for _ in 0..400 {
        let frame = Predictor::look(dressed("rags"));
        ann.ws.feed(Message::Binary(frame.into())).await.unwrap();
    }
    ann.trade(ZoneTradeDoes::Leave, 0, &[], table).await;
    let told = bob.table(|t| t.stands() != ZoneTableStands::Open);
    let told = tokio::time::timeout(Duration::from_secs(8), told).await;
    assert_eq!(told.unwrap().stands(), ZoneTableStands::Ended);
    std::fs::remove_file(path).unwrap();
}

#[tokio::test]
async fn a_guest_neither_asks_nor_is_asked() {
    let path = file("trade-guest");
    let zone = keeps(&path).await;
    let mut ann = Player::plays(&zone.ws, 0, 7).await;
    let mut guest = Player::join(&zone.ws, "guest", "rags").await;
    let [hers, theirs] = [guest.id_of("ann").await, ann.id_of("guest").await];
    guest.trade(ZoneTradeDoes::Ask, hers, &[], 0).await;
    ann.trade(ZoneTradeDoes::Ask, theirs, &[], 0).await;
    let told = ann.table(|_| true).await;
    assert_eq!(
        (told.stands(), told.player),
        (ZoneTableStands::Ended, theirs)
    );
    guest.walk(1.0, 5, Hands::default()).await;
    assert_eq!(guest.mind.table, None);
    std::fs::remove_file(path).unwrap();
}

/// Pays an altar for the way out.
fn pays(seq: u32, coins: i32) -> Vec<u8> {
    said(zone_client_message::Message::Deed(ZoneDeed {
        seq,
        kind: ZoneDeedKind::Used.into(),
        by: "altar".into(),
        changes: vec![ZoneChange {
            r#ref: "coin".into(),
            by: coins,
        }],
        ..Default::default()
    }))
}

#[tokio::test]
async fn who_an_altar_takes_out_is_gone_below_stands_by_the_barrow_and_has_paid_once() {
    let path = file("altar");
    let zone = keeps(&path).await;
    // On the fourth level, 64 blocks of 38.4 metres on for each.
    let deep = [3.0 * 64.0 * 38.4 + 20.0, 0.0, 20.0];
    let before = [19.0, 0.0, 40.0];
    let plays = (Some(0), 7);
    let mut ann = Player::join_as(&zone.ws, "ann", "rags", (deep, true), plays).await;
    let mut bob = Player::join_at(&zone.ws, "bob", "rags", deep, true).await;
    let mut cat = Player::join(&zone.ws, "cat", "rags").await;
    let had = wired_coins(&ann.own(|o| o.page == 7 && o.sheet.is_some()).await);

    // Whoever only says they are out is still below.
    let asked = Input {
        ride: Some(Ride { foot: before }),
        ..Input::default()
    };
    let hurt = Hands {
        hurts: 1,
        ..Hands::default()
    };
    let frame = ann.mind.input(asked, Hands::default()).unwrap();
    ann.send(frame).await;
    for other in [&mut bob, &mut cat] {
        for _ in 0..30 {
            other.hear().await;
            let all = other.mind.others();
            assert!(all.iter().all(|p| p.player_id != 1 || p.below));
        }
    }

    // Nobody pays their way out of a fight, nor less than it is.
    let frame = ann.mind.input(asked, hurt).unwrap();
    ann.send(frame).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    ann.send(pays(1, -50)).await;
    let own = ann.own(|o| o.ack == 1).await;
    assert_eq!((own.refused.as_slice(), wired_coins(&own)), (&[1][..], had));
    tokio::time::sleep(Duration::from_millis(6500)).await;
    ann.send(pays(2, -49)).await;
    assert_eq!(ann.own(|o| o.ack == 2).await.refused, [2]);
    ann.send(pays(3, -50)).await;
    let begun = tokio::time::Instant::now();
    ann.own(|o| o.kept >= 3).await;
    assert!(begun.elapsed() < Duration::from_secs(2), "it is waited for");
    assert_eq!(coins(&on_disk(&path)), had - 50);

    // The page goes from the one place to the other as by a doorway, and asks again as it had no answer.
    drop(ann);
    let mut ann = Player::join_as(&zone.ws, "ann", "rags", (before, false), plays).await;
    ann.send(pays(3, -50)).await;
    // In the valley nobody is let out of anywhere.
    ann.send(pays(4, -50)).await;
    let own = ann.own(|o| o.ack == 4).await;
    assert_eq!(
        (own.refused.as_slice(), wired_coins(&own)),
        (&[4][..], had - 50)
    );
    let [x, _, z] = ann.mind.me().unwrap().foot;
    assert!((x - before[0]).hypot(z - before[2]) < 1.0);

    // Others see them go and come, and nobody goes along who did not ask.
    loop {
        cat.hear().await;
        let all = cat.mind.others();
        assert!(all.iter().all(|p| p.player_id != 2 || p.below));
        if all.iter().any(|p| p.player_id == 1) {
            continue;
        }
        if let Some(seen) = all.iter().find(|p| p.player_id == 4) {
            assert!(!seen.below);
            break;
        }
    }
    std::fs::remove_file(path).unwrap();
}

#[tokio::test]
async fn a_page_that_gave_up_its_seat_saves_no_more() {
    let path = file("passed");
    let zone = keeps(&path).await;
    let saves = Saves::open(&path).unwrap();
    saves.put("anyone", 0, 0, Does::Save("{}")).unwrap();
    let web = reqwest::Client::new();
    let put = async |page: u32, seen: u32| {
        let one = format!("{}/saves/0?revision={seen}&page={page}", zone.web);
        let told = web.put(one).body("{}").send().await.unwrap();
        (told.status().as_u16(), told.text().await.unwrap())
    };
    let _ann = Player::plays(&zone.ws, 0, 7).await;
    assert_eq!(put(7, 1).await, (200, r#"{"revision":2}"#.into()));
    let _again = Player::plays(&zone.ws, 0, 8).await;
    assert_eq!(put(7, 2).await, (409, r#"{"revision":2}"#.into()));
    assert_eq!(put(8, 2).await, (200, r#"{"revision":3}"#.into()));
    assert_eq!(put(7, 2).await, (409, r#"{"revision":3}"#.into()));
    std::fs::remove_file(path).unwrap();
}

/// How long a page is without a seat as one release gives way to the next: the new zone is there before the old one is told to stop.
#[tokio::test]
async fn a_page_is_soon_seated_at_the_zone_that_takes_over() {
    let path = file("over");
    let (old, new) = (keeps(&path).await, keeps(&path).await);
    let mut ann = Player::plays(&old.ws, 0, 7).await;
    let mut all = Vec::new();
    for seq in 1..=20 {
        ann.send(deed(0, seq, 1)).await;
    }
    ann.own(|o| o.ack == 20).await;
    let stopped = Instant::now();
    let mut last = stopped;
    old.stop.send(()).unwrap();
    while let Some(Ok(Message::Binary(_))) = ann.ws.next().await {
        last = Instant::now();
    }
    let closed = Instant::now();
    all.push(("the last word after the stop", last - stopped));
    all.push(("from that to the close", closed - last));
    let mut ann = Player::plays(&new.ws, 0, 7).await;
    all.push(("from the close to the seat", closed.elapsed()));
    let own = ann.own(|o| o.sheet.is_some()).await;
    all.push(("from the close to the sheet", closed.elapsed()));
    assert_eq!((own.page, own.ack), (7, 20));
    println!("{all:?}");
    assert!(stopped.elapsed() < Duration::from_secs(3), "{all:?}");
    old.ends.await.unwrap().unwrap();
    std::fs::remove_file(path).unwrap();
}

/// One whose page says nothing any more, though the zone still tells it all.
#[tokio::test]
async fn one_whose_line_dies_loses_nothing_until_the_zone_lets_go_of_them() {
    let path = file("silent");
    let zone = keeps(&path).await;
    let by_the_den = ([16.0, 0.0, -53.0], false);
    let mut ann = Player::join_as(&zone.ws, "ann", "blue-dress", by_the_den, (Some(0), 7)).await;
    ann.send(deed(0, 1, 5)).await;
    let vitals = ZoneVitals {
        health: 31.0,
        energy: 4.0,
        mana: 5.0,
    };
    ann.send(said(zone_client_message::Message::Vitals(vitals)))
        .await;
    ann.own(|o| o.kept == 1).await;
    let was = on_disk(&path);
    let silent = Instant::now();
    let mut harm = 0.0;
    while let Ok(Some(Ok(Message::Binary(b)))) =
        tokio::time::timeout(Duration::from_secs(20), ann.ws.next()).await
    {
        ann.mind.hear(&b);
        harm += ann.mind.bites().iter().map(|b| b.harm).sum::<f32>();
    }
    let lasts = silent.elapsed().as_secs();
    assert!((10..18).contains(&lasts), "let go of after {lasts} s");
    assert!(harm > 0.0, "the wolves were at them");
    zone.stop.send(()).unwrap();
    zone.ends.await.unwrap().unwrap();
    let now = on_disk(&path);
    assert_eq!(now.have, was.have);
    assert_eq!(now.vitals.unwrap().health, 31.0);
    assert_eq!(now.ack(7), 1);
    std::fs::remove_file(path).unwrap();
}

/// Both have given and got, or neither has, however soon after her yes she is cut off.
#[tokio::test]
async fn a_trade_cut_off_halfway_is_whole_for_both_or_none() {
    for (n, ms) in [0, 10, 40, 80, 200, 600].into_iter().enumerate() {
        let (path, zone) = trades(&format!("trade-cut-{n}")).await;
        let saves = Saves::open(&path).unwrap();
        let was = purses(&saves);
        let mut ann = Player::signed(&zone.ws, 0, 7).await;
        let mut bob = Player::signed(&zone.ws, 1, 8).await;
        let table = sits(&mut ann, &mut bob).await;
        bob.trade(ZoneTradeDoes::Agree, 0, &[], table).await;
        ann.trade(ZoneTradeDoes::Agree, 0, &[], table).await;
        tokio::time::sleep(Duration::from_millis(ms)).await;
        drop(ann);
        let over =
            |t: &ZoneTable| matches!(t.stands(), ZoneTableStands::Done | ZoneTableStands::Ended);
        let told = bob.table(over).await.stands();
        zone.stop.send(()).unwrap();
        zone.ends.await.unwrap().unwrap();
        let mut due = was;
        if told == ZoneTableStands::Done {
            due[0] = [was[0][0] - 10, was[0][1] + 2];
            due[1] = [was[1][0] + 10, was[1][1] - 2];
        }
        println!("cut off after {ms} ms: {told:?}");
        assert_eq!(purses(&saves), due, "cut off after {ms} ms: {told:?}");
        std::fs::remove_file(path).unwrap();
    }
}

#[tokio::test]
async fn a_table_at_which_one_has_gone_silent_ends_with_nothing_given() {
    let (path, zone) = trades("trade-silent").await;
    let saves = Saves::open(&path).unwrap();
    let was = purses(&saves);
    let ann_joined = Instant::now();
    let mut ann = Player::signed(&zone.ws, 0, 7).await;
    let mut bob = Player::signed(&zone.ws, 1, 8).await;
    let table = sits(&mut ann, &mut bob).await;
    bob.trade(ZoneTradeDoes::Agree, 0, &[], table).await;
    bob.table(|t| t.agreed).await;
    // His page goes on beside her, and hers neither says anything nor hangs up.
    let mut yaw = 1.0;
    let ended = loop {
        bob.walk(yaw, 5, Hands::default()).await;
        yaw += std::f32::consts::PI;
        let stands = bob.mind.table.as_ref().unwrap().stands();
        if stands != ZoneTableStands::Open || ann_joined.elapsed() > Duration::from_secs(25) {
            break stands;
        }
    };
    assert_eq!(ended, ZoneTableStands::Ended);
    let lasts = ann_joined.elapsed().as_secs();
    assert!(lasts >= 14, "by her silence, not after {lasts} s");
    zone.stop.send(()).unwrap();
    zone.ends.await.unwrap().unwrap();
    assert_eq!(purses(&saves), was);
    drop(ann);
    std::fs::remove_file(path).unwrap();
}

#[tokio::test]
async fn what_a_page_did_that_had_lost_its_seat_is_weighed_once_from_a_later_one() {
    let path = file("late-deeds");
    let zone = keeps(&path).await;
    let had = coins(&on_disk(&path));
    let mut one = Player::plays(&zone.ws, 0, 7).await;
    one.send(deed(0, 1, 5)).await;
    one.own(|o| o.kept == 1).await;
    let mut two = Player::plays(&zone.ws, 0, 8).await;
    // It is told nothing of these, and has them still. The zone may have hung up on it already.
    for late in [deed(0, 2, 40), deed(0, 3, -60)] {
        let _ = one.ws.send(Message::Binary(late.into())).await;
    }
    two.send(deed(0, 1, 2)).await;
    two.own(|o| (o.page, o.kept) == (8, 1)).await;
    assert_eq!(on_disk(&path).ack(7), 1);

    for page in [9, 10] {
        let mut on = Player::plays(&zone.ws, 0, page).await;
        for (seq, coins) in [(1, 5), (2, 40), (3, -60)] {
            on.send(deed(7, seq, coins)).await;
        }
        let own = on.own(|o| (o.page, o.kept) == (7, 3)).await;
        assert!(own.refused.is_empty());
        assert_eq!(coins(&on_disk(&path)), had + 5 + 2 + 40 - 60);
    }
    std::fs::remove_file(path).unwrap();
}

/// A deed that does so much with bread, on a pile of that page where one is given.
fn bread(seq: u32, kind: ZoneDeedKind, by: i32, pile: Option<u32>) -> Vec<u8> {
    let item = HeldItem {
        item_ref: "bread".into(),
        count: by.unsigned_abs(),
        ..Default::default()
    };
    let items = vec![ZoneLoose {
        item: Some(item),
        ..Default::default()
    }];
    let pile = pile.map(|page| ZonePile {
        page,
        number: 1,
        items,
    });
    said(zone_client_message::Message::Deed(ZoneDeed {
        seq,
        kind: kind.into(),
        changes: vec![ZoneChange {
            r#ref: "bread".into(),
            by,
        }],
        piles: pile.into_iter().collect(),
        ..Default::default()
    }))
}

#[tokio::test]
async fn a_pile_taken_up_by_one_page_is_not_had_again_by_the_next() {
    let path = file("pile");
    let zone = keeps(&path).await;
    let mut ann = Player::plays(&zone.ws, 0, 7).await;
    ann.send(bread(1, ZoneDeedKind::Found, 3, None)).await;
    ann.send(bread(2, ZoneDeedKind::Laid, -3, Some(7))).await;
    ann.own(|o| o.kept == 2).await;
    drop(ann);
    let ends = |zone: Zone| async {
        zone.stop.send(()).unwrap();
        zone.ends.await.unwrap().unwrap();
    };
    ends(zone).await;
    let mut had = vec![];
    for page in 8..=11 {
        let zone = keeps(&path).await;
        let mut ann = Player::plays(&zone.ws, 0, page).await;
        let first = ann.own(|o| o.page == page && o.sheet.is_some()).await;
        let piles = first.sheet.unwrap().piles;
        assert_eq!(piles.len(), usize::from(page == 8));
        ann.send(bread(1, ZoneDeedKind::Found, 3, Some(7))).await;
        let own = ann.own(|o| o.page == page && o.ack == 1).await;
        assert_eq!(own.refused.len(), usize::from(page > 8));
        ann.own(|o| o.page == page && o.kept == 1).await;
        drop(ann);
        ends(zone).await;
        had.push(on_disk(&path).have["bread"]);
    }
    assert_eq!(had, [3, 3, 3, 3]);
    std::fs::remove_file(path).unwrap();
}

#[tokio::test]
async fn a_second_page_does_not_have_what_the_first_took_up_a_moment_before() {
    let path = file("pile-seat");
    let zone = keeps(&path).await;
    let mut ann = Player::plays(&zone.ws, 0, 7).await;
    ann.send(bread(1, ZoneDeedKind::Found, 3, None)).await;
    ann.send(bread(2, ZoneDeedKind::Laid, -3, Some(7))).await;
    ann.send(bread(3, ZoneDeedKind::Found, 2, Some(7))).await;
    ann.own(|o| o.ack == 3).await;
    let mut late = Player::plays(&zone.ws, 0, 8).await;
    let sheet = late.own(|o| o.page == 8 && o.sheet.is_some()).await.sheet;
    let left: Vec<_> = (sheet.unwrap().piles.iter())
        .map(|p| p.items[0].item.as_ref().unwrap().count)
        .collect();
    assert_eq!(left, [1]);
    late.send(bread(1, ZoneDeedKind::Found, 3, Some(7))).await;
    let own = late.own(|o| o.page == 8 && o.ack == 1).await;
    assert_eq!(own.refused, [1]);
    late.send(bread(2, ZoneDeedKind::Found, 1, Some(7))).await;
    late.own(|o| o.page == 8 && o.kept == 2).await;
    assert_eq!(on_disk(&path).have["bread"], 3);
    std::fs::remove_file(path).unwrap();
}

#[tokio::test]
async fn a_named_pile_that_was_taken_up_is_not_counted_as_found_again() {
    let path = file("again");
    let zone = keeps(&path).await;
    let mut ann = Player::plays(&zone.ws, 0, 7).await;
    ann.send(bread(1, ZoneDeedKind::Found, 3, None)).await;
    ann.send(bread(2, ZoneDeedKind::Laid, -3, Some(7))).await;
    ann.send(bread(3, ZoneDeedKind::Found, 3, Some(7))).await;
    ann.own(|o| o.ack == 3).await;
    for page in [8, 9] {
        let mut next = Player::plays(&zone.ws, 0, page).await;
        next.send(bread(1, ZoneDeedKind::Found, 3, Some(7))).await;
        next.send(bread(2, ZoneDeedKind::Used, -1, None)).await;
        next.own(|o| o.page == page && o.ack == 2).await;
    }
    tokio::time::sleep(Duration::from_millis(200)).await;
    let told = reqwest::get(format!("{}/metrics", zone.web)).await.unwrap();
    let told = told.text().await.unwrap();
    assert!(told.contains("\npsx_zone_found_again_total 0\n"), "{told}");
    assert!(told.contains("\npsx_zone_found_worth_total "), "{told}");
    std::fs::remove_file(path).unwrap();
}
