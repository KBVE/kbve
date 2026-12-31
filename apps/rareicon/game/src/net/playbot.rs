//! A player with no window: the client's own lightyear stack, driven line by
//! line from stdin and answering in `EVT <kind> <json>` lines, so a script can
//! play a real server and check every step by state. Run by
//! `apps/rareicon/game/tools/merged-play/play.py`.

use std::io::{BufRead, Write};
use std::net::{Ipv4Addr, SocketAddr};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use base64::Engine;
use bevy::prelude::*;
use lightyear::input::native::prelude::{ActionState, InputMarker};
use lightyear::netcode::{CONNECT_TOKEN_BYTES, ConnectToken};
use lightyear::prelude::client::{NetcodeClient, NetcodeConfig};
use lightyear::prelude::input::client::InputSystems;
use lightyear::prelude::*;
use mmorpg_net::dim2::*;
use mmorpg_net::view::ViewAt;
use mmorpg_net::{
    Energy, GameChannel, Health, JoinAccepted, Mana, NpcId as Npc, PlayerId, PlayerName, Rage,
};
use rareicon_world::structures::houses;
use serde_json::{Value, json};

use super::connect::{Greeted, say_hello};

fn say(kind: &str, body: Value) {
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "EVT {kind} {body}");
    let _ = out.flush();
}

fn env(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|value| !value.is_empty())
}

#[derive(Resource, Default)]
struct Keys(PlayerInput);

#[derive(Resource, Clone, Copy)]
struct Goal {
    to: Vec2,
    within: f32,
    run: bool,
    until: Instant,
    last: Vec2,
    checked: Instant,
    sidestep: f32,
    until_side: Option<Instant>,
}

#[derive(Resource, Default)]
struct Told {
    me: Option<u64>,
    purse: Option<u64>,
    bags: Vec<(Value, Value)>,
    world: Option<rareicon_world::WorldTime>,
    /// When `world` was told, which it has run on from since.
    heard_at: Option<Instant>,
    tally: Option<Value>,
}

fn door_auth(url: &str, secret: &str) -> Authentication {
    let body = json!({ "secret": secret }).to_string();
    let answer = ureq::post(url)
        .set("Content-Type", "application/json")
        .send_string(&body)
        .expect("the door answers")
        .into_string()
        .expect("the door says something");
    let answer: Value = serde_json::from_str(&answer).expect("json");
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(answer["token"].as_str().expect("a token"))
        .expect("base64");
    let bytes: [u8; CONNECT_TOKEN_BYTES] = bytes.try_into().expect("a whole token");
    Authentication::Token(ConnectToken::try_from_bytes(&bytes).expect("a token that parses"))
}

fn dial(app: &mut App, addr: SocketAddr, auth: Authentication) {
    let link = app
        .world_mut()
        .spawn((
            Name::from("server"),
            NetcodeClient::new(
                auth,
                NetcodeConfig {
                    client_timeout_secs: env("PLAYBOT_TIMEOUT")
                        .and_then(|secs| secs.parse().ok())
                        .unwrap_or(NetcodeConfig::default().client_timeout_secs),
                    ..default()
                },
            )
            .expect("a netcode client"),
            ReplicationReceiver,
            PeerAddr(addr),
            UdpIo::default(),
            LocalAddr(SocketAddr::from((Ipv4Addr::UNSPECIFIED, 0))),
        ))
        .id();
    app.world_mut().trigger(Connect { entity: link });
}

fn keys(
    mut commands: Commands,
    driven: Query<Entity, (With<Driven>, With<Controlled>, With<Predicted>)>,
    marked: Query<Entity, With<InputMarker<PlayerInput>>>,
) {
    let Ok(wanted) = driven.single() else {
        return;
    };
    for was in &marked {
        if was != wanted {
            commands.entity(was).remove::<InputMarker<PlayerInput>>();
        }
    }
    if !marked.contains(wanted) {
        commands
            .entity(wanted)
            .insert(InputMarker::<PlayerInput>::default());
    }
}

fn press(
    held: Res<Keys>,
    mut controlled: Query<&mut ActionState<PlayerInput>, With<InputMarker<PlayerInput>>>,
) {
    if let Ok(mut state) = controlled.single_mut()
        && state.0 != held.0
    {
        state.0 = held.0;
    }
}

fn bare(way: Vec2, run: bool) -> PlayerInput {
    let dead = 0.38;
    PlayerInput::Move(MoveIntent {
        up: way.y > dead,
        down: way.y < -dead,
        left: way.x < -dead,
        right: way.x > dead,
        run,
        strike: None,
        view: View::Overhead,
    })
}

fn steer(
    mut commands: Commands,
    goal: Option<ResMut<Goal>>,
    mut held: ResMut<Keys>,
    me: Query<&Position, (With<Driven>, With<Controlled>)>,
) {
    let Some(mut goal) = goal else {
        return;
    };
    let Ok(at) = me.single() else {
        return;
    };
    let now = Instant::now();
    let left = goal.to - at.0;
    if left.length() <= goal.within {
        held.0 = PlayerInput::Idle;
        commands.remove_resource::<Goal>();
        say("arrived", json!({"at": [at.0.x, at.0.y]}));
        return;
    }
    if now > goal.until {
        held.0 = PlayerInput::Idle;
        commands.remove_resource::<Goal>();
        say(
            "stuck",
            json!({"at": [at.0.x, at.0.y], "to": [goal.to.x, goal.to.y]}),
        );
        return;
    }
    if now.duration_since(goal.checked) > Duration::from_millis(900) {
        if at.0.distance(goal.last) < 6.0 {
            goal.sidestep = -goal.sidestep;
            goal.until_side = Some(now + Duration::from_millis(900));
        }
        goal.last = at.0;
        goal.checked = now;
    }
    let mut way = left.normalize_or_zero();
    if goal.until_side.is_some_and(|until| now < until) {
        way = Vec2::from_angle(goal.sidestep).rotate(way);
    }
    held.0 = bare(way, goal.run);
}

macro_rules! inbox {
    ($app:ident, $($kind:ident),* $(,)?) => {
        $(
            #[allow(non_snake_case)]
            fn $kind(
                mut links: Query<&mut MessageReceiver<$kind>>,
            ) {
                for mut link in &mut links {
                    for heard in link.receive() {
                        say("msg", json!({"type": stringify!($kind), "v": heard}));
                    }
                }
            }
            $app.add_systems(Update, $kind);
        )*
    };
}

fn listen(
    mut told: ResMut<Told>,
    mut accepted: Query<&mut MessageReceiver<JoinAccepted>>,
    mut bagged: Query<&mut MessageReceiver<Bagged>>,
    mut pursed: Query<&mut MessageReceiver<Pursed>>,
    mut hours: Query<&mut MessageReceiver<Hour>>,
    mut tallies: Query<&mut MessageReceiver<WarTally>>,
    mut patches: Query<&mut MessageReceiver<Patch>>,
) {
    for mut link in &mut accepted {
        for heard in link.receive() {
            told.me = Some(heard.player_id);
            say(
                "joined",
                json!({"id": heard.player_id, "name": heard.name, "guest": heard.guest}),
            );
        }
    }
    for mut link in &mut bagged {
        for heard in link.receive() {
            let body = serde_json::to_value(heard.body).unwrap_or(Value::Null);
            let slots = serde_json::to_value(&heard.slots).unwrap_or(Value::Null);
            say("bag", json!({"body": body, "slots": slots}));
            told.bags.retain(|(held, _)| *held != body);
            told.bags.push((body, slots));
        }
    }
    for mut link in &mut pursed {
        for heard in link.receive() {
            told.purse = Some(heard.0);
            say("purse", json!(heard.0));
        }
    }
    for mut link in &mut hours {
        for heard in link.receive() {
            told.world = Some(heard.world);
            told.heard_at = Some(Instant::now());
        }
    }
    for mut link in &mut tallies {
        for heard in link.receive() {
            let tally = serde_json::to_value(heard).unwrap_or(Value::Null);
            say("tally", tally.clone());
            told.tally = Some(tally);
        }
    }
    for mut link in &mut patches {
        for _ in link.receive() {}
    }
}

fn send<T: lightyear::prelude::Message + serde::de::DeserializeOwned>(
    world: &mut World,
    body: &str,
) -> Value {
    let message: T = match serde_json::from_str(body) {
        Ok(message) => message,
        Err(fault) => return json!({"bad": fault.to_string()}),
    };
    let mut links = world.query::<&mut MessageSender<T>>();
    let mut sent = 0;
    if let Some(mut sender) = links.iter_mut(world).next() {
        sender.send::<GameChannel>(message);
        sent += 1;
    }
    json!({"sent": sent})
}

macro_rules! wire {
    ($name:expr, $world:expr, $body:expr, $($kind:ident),* $(,)?) => {
        match $name {
            $(stringify!($kind) => send::<$kind>($world, $body),)*
            other => json!({"bad": format!("no message {other}")}),
        }
    };
}

fn state(world: &mut World) -> Value {
    let (me, purse, bags, clock, tally, running) = {
        let told = world.resource::<Told>();
        (
            told.me,
            told.purse,
            told.bags.clone(),
            told.world.map(|world| world.elapsed),
            told.tally.clone(),
            told.world
                .zip(told.heard_at)
                .map(|(world, at)| world.elapsed + at.elapsed().as_secs_f64()),
        )
    };
    let mut bodies = world.query::<(
        Option<&PlayerId>,
        Option<&Companion>,
        Option<&PlayerName>,
        Option<&Position>,
        Option<&Gait>,
        Option<&Health>,
        Option<&Mana>,
        Option<&Energy>,
        Option<&Rage>,
        Option<&Wearing>,
        Option<&Afflicted>,
        Has<Driven>,
        Option<&Storey>,
        Option<&Velocity>,
    )>();
    let mut own = Value::Null;
    let mut party = Vec::new();
    for (
        id,
        companion,
        name,
        at,
        gait,
        health,
        mana,
        energy,
        rage,
        wearing,
        afflicted,
        driven,
        storey,
        velocity,
    ) in bodies.iter(world)
    {
        if companion.is_none() && (id.map(|id| id.0) != me || me.is_none()) {
            continue;
        }
        if companion.is_some_and(|companion| Some(companion.owner.0) != me) {
            continue;
        }
        let place = at.map(|at| at.0).or(gait.map(|gait| gait.from));
        let row = json!({
            "name": name.map(|name| name.0.clone()),
            "slot": companion.map(|companion| companion.slot),
            "at": place.map(|at| [at.x, at.y]),
            "storey": storey.map(|storey| storey.0),
            "velocity": velocity.map(|velocity| [velocity.0.x, velocity.0.y]),
            "hp": health.map(|pool| [pool.current, pool.max]),
            "mana": mana.map(|pool| [pool.current, pool.max]),
            "energy": energy.map(|pool| [pool.current, pool.max]),
            "rage": rage.map(|pool| [pool.current, pool.max]),
            "wearing": wearing.map(|wearing| serde_json::to_value(wearing).unwrap_or(Value::Null)),
            "afflicted": afflicted.is_some(),
            "driven": driven,
        });
        if companion.is_some() {
            party.push(row);
        } else {
            own = row;
        }
    }
    json!({
        "id": me, "purse": purse, "body": own, "party": party, "bags": bags
            .iter()
            .map(|(body, slots)| json!({"body": body, "slots": slots}))
            .collect::<Vec<_>>(),
        "clock": clock, "tally": tally,
        // The hour told, run on by this end's clock since it came: told only
        // every few seconds, it is what a lift's timetable is read at.
        "now": running,
    })
}

/// Everybody replicated to this end, by what they are.
fn near(world: &mut World) -> Value {
    let mut bodies = world.query::<(
        Entity,
        Option<&PlayerName>,
        Option<&Npc>,
        Option<&Beast>,
        Option<&Soldier>,
        Option<&Position>,
        Option<&Gait>,
        Option<&Health>,
        Option<&Saying>,
        Option<&Wary>,
    )>();
    let english = crate::i18n::english();
    let rows: Vec<Value> = bodies
        .iter(world)
        .filter(|(_, name, npc, beast, soldier, ..)| {
            name.is_some() || npc.is_some() || beast.is_some() || soldier.is_some()
        })
        .map(|(entity, name, npc, beast, soldier, at, gait, health, saying, wary)| {
            let place = at.map(|at| at.0).or(gait.map(|gait| gait.from));
            json!({
                "e": entity.to_bits(),
                "name": name.map(|name| name.0.clone()),
                "npc": npc.map(|npc| npc.0),
                "beast": beast.map(|beast| beast.npc.0),
                "born": beast.map(|beast| [beast.born.x, beast.born.y]),
                "side": soldier.map(|soldier| soldier.side),
                "squad": soldier.map(|soldier| soldier.squad),
                "at": place.map(|at| [at.x, at.y]),
                "gait": gait.map(|gait| [gait.velocity.x as f64, gait.velocity.y as f64, gait.since]),
                "hp": health.map(|pool| [pool.current, pool.max]),
                "saying": saying.map(|saying| super::talk::words(saying, &english)),
                "wary": wary.is_some(),
            })
        })
        .collect();
    json!(rows)
}

fn world_rows(world: &mut World) -> Value {
    let mut carts = world.query::<&rareicon_world::transport::cart::CartPose>();
    let mut sown = world.query::<&rareicon_world::farming::Sown>();
    let mut doors = world.query::<&rareicon_world::great_doors::DoorOpen>();
    json!({
        "carts": carts.iter(world).map(|pose| json!({
            "cart": pose.cart.0, "at": [pose.at.x, pose.at.y],
            "heading": pose.heading, "held_by": pose.held_by,
        })).collect::<Vec<_>>(),
        "sown": sown.iter(world).map(|sown| json!({
            "field": [sown.field.x, sown.field.y], "plant": sown.plant.0,
            "tiles": sown.tiles, "left": sown.left, "reaped": sown.reaped,
        })).collect::<Vec<_>>(),
        "doors": doors.iter(world).map(|state| json!({
            "door": serde_json::to_value(state.door).unwrap_or(Value::Null),
            "open": state.open, "locked": state.lock.is_some(),
        })).collect::<Vec<_>>(),
    })
}

/// Whether a body walks from `from` to `to` by the rule the server walks it.
fn walks(from: Vec2, to: Vec2) -> bool {
    use rareicon_world::structures::{Storey as Floor, step_on};
    let now = rareicon_world::WorldTime::default();
    let tile = rareicon_world::chunk::world_to_tile(to);
    let trunk = rareicon_world::props::trunk_tile(rareicon_world::props::grove_at(to));
    if rareicon_world::props::stone_at(tile).is_some()
        || (trunk == tile
            && rareicon_world::props::tree_at(rareicon_world::props::grove_at(to)).is_some())
    {
        return false;
    }
    let slid = rareicon_world::height::slide(from, to - from, FEET);
    let (stood, on) = step_on(from, slid, Floor::GROUND, FEET, now);
    on == Floor::GROUND && stood.distance(to) < 1.0
}

/// Tile centres from `from` to within `within` of `to`, breadth first.
fn path(from: Vec2, to: Vec2, within: f32) -> Vec<[f32; 2]> {
    use std::collections::{HashMap, VecDeque};
    let size = rareicon_world::TILE_SIZE as f32;
    let centre = |tile: IVec2| (tile.as_vec2() + Vec2::splat(0.5)) * size;
    let start = rareicon_world::chunk::world_to_tile(from);
    let mut came: HashMap<IVec2, IVec2> = HashMap::new();
    let mut open = VecDeque::from([start]);
    came.insert(start, start);
    let mut found = None;
    while let Some(tile) = open.pop_front() {
        if centre(tile).distance(to) <= within {
            found = Some(tile);
            break;
        }
        if came.len() > 120_000 {
            break;
        }
        for step in [IVec2::X, IVec2::NEG_X, IVec2::Y, IVec2::NEG_Y] {
            let next = tile + step;
            let middle = (centre(tile) + centre(next)) / 2.0;
            if !came.contains_key(&next)
                && walks(centre(tile), middle)
                && walks(middle, centre(next))
            {
                came.insert(next, tile);
                open.push_back(next);
            }
        }
    }
    let Some(mut tile) = found else {
        return Vec::new();
    };
    let mut way = vec![tile];
    while tile != start {
        tile = came[&tile];
        way.push(tile);
    }
    way.reverse();
    way.into_iter()
        .map(|tile| {
            let at = centre(tile);
            [at.x, at.y]
        })
        .collect()
}

/// The world's own tables, which both ends read, for what a script must aim at.
fn ask(line: &str) -> Value {
    let mut words = line.split_whitespace();
    let tile = rareicon_world::TILE_SIZE as f32;
    match words.next().unwrap_or("") {
        "recipe" => {
            let name = words.next().unwrap_or("");
            rareicon_world::craft::recipes()
                .iter()
                .find(|recipe| recipe.action == name)
                .map_or(Value::Null, |recipe| {
                    json!({
                        "key": recipe.key, "profession": recipe.profession,
                        "level": recipe.required_level, "secs": recipe.secs,
                        "inputs": recipe.inputs.iter().map(|(key, count)| [key.0, *count]).collect::<Vec<_>>(),
                        "stations": recipe.stations,
                    })
                })
        }
        "recipes" => {
            let rows: Vec<Value> = rareicon_world::craft::recipes()
                .iter()
                .map(|recipe| json!({
                    "action": recipe.action, "key": recipe.key, "profession": recipe.profession,
                    "level": recipe.required_level, "secs": recipe.secs,
                    "inputs": recipe.inputs.iter().map(|(key, count)| [key.0, *count]).collect::<Vec<_>>(),
                    "stations": recipe.stations, "binds": recipe.binds.map(|(key, slot)| json!([key.0, format!("{slot:?}")])),
                }))
                .collect();
            json!(rows)
        }
        "stations" => {
            let name = words.next().unwrap_or("");
            let spots: Vec<Value> = houses()
                .flat_map(|house| {
                    house
                        .plan
                        .furnish
                        .iter()
                        .filter(|furnish| rareicon_world::craft::station_of(furnish.piece) == Some(name))
                        .map(|furnish| {
                            let piece = house.origin()
                                + (furnish.tile.as_vec2() + Vec2::splat(0.5)) * tile;
                            json!({"piece": furnish.piece, "at": [piece.x, piece.y], "storey": furnish.storey})
                        })
                        .collect::<Vec<_>>()
                })
                .collect();
            json!(spots)
        }
        "reach" => {
            // Every spot on one storey beside a piece that reaches `action`.
            let name = words.next().unwrap_or("");
            let (x, y): (f32, f32) = (
                words
                    .next()
                    .and_then(|word| word.parse().ok())
                    .unwrap_or(0.0),
                words
                    .next()
                    .and_then(|word| word.parse().ok())
                    .unwrap_or(0.0),
            );
            let storey = words.next().and_then(|word| word.parse().ok()).unwrap_or(0);
            let recipe = rareicon_world::craft::recipes()
                .iter()
                .find(|recipe| recipe.action == name);
            let reached = recipe.is_some_and(|recipe| {
                rareicon_world::craft::in_reach(recipe, Vec2::new(x, y), Storey(storey))
            });
            let at = Vec2::new(x, y);
            json!({
                "reached": reached,
                "walkable": rareicon_world::chamfer::walkable_at(at / tile),
                // What `saving::reopen` asks, which is handed pixels.
                "reopens": rareicon_world::chamfer::walkable_at(at),
            })
        }
        "props" => {
            let (x, y, reach): (f32, f32, i32) = (
                words
                    .next()
                    .and_then(|word| word.parse().ok())
                    .unwrap_or(0.0),
                words
                    .next()
                    .and_then(|word| word.parse().ok())
                    .unwrap_or(0.0),
                words
                    .next()
                    .and_then(|word| word.parse().ok())
                    .unwrap_or(30),
            );
            let middle = (Vec2::new(x, y) / tile).floor().as_ivec2();
            let mut rows = Vec::new();
            for dy in -reach..=reach {
                for dx in -reach..=reach {
                    let at = middle + IVec2::new(dx, dy);
                    let place = (at.as_vec2() + Vec2::splat(0.5)) * tile;
                    if let Some(node) = rareicon_world::props::stone_node(at) {
                        rows.push(json!({"kind": "stone", "node": node, "at": [place.x, place.y]}));
                    }
                    if rareicon_world::props::has_plant(at) {
                        let row =
                            rareicon_world::items::get(rareicon_world::yields::flower(at)[0].0);
                        rows.push(
                            json!({"kind": "plant", "item": row.r#ref, "at": [place.x, place.y]}),
                        );
                    }
                    let cell = rareicon_world::props::grove_at(place);
                    if rareicon_world::props::trunk_tile(cell) == at
                        && let Some(drawing) = rareicon_world::props::tree_at(cell)
                    {
                        let roots = rareicon_world::props::roots_at(cell);
                        rows.push(json!({
                            "kind": "tree", "node": rareicon_world::yields::tree_node(drawing),
                            "at": [roots.x, roots.y],
                        }));
                    }
                }
            }
            json!(rows)
        }
        "carts" => {
            let rows: Vec<Value> = rareicon_world::transport::cart::laid()
                .iter()
                .enumerate()
                .map(|(nth, laid)| {
                    let pose = laid.pose(rareicon_world::transport::cart::CartId(nth as u16));
                    json!({"cart": nth, "kind": format!("{:?}", laid.kind), "at": [pose.at.x, pose.at.y], "heading": pose.heading})
                })
                .collect();
            json!(rows)
        }
        "fields" => {
            let rows: Vec<Value> = houses()
                .flat_map(|house| {
                    let crops: Vec<_> = rareicon_world::farming::crops_of(&house)
                        .iter()
                        .map(|crop| format!("{:?}", crop.plant))
                        .collect();
                    rareicon_world::farming::fields_of(&house)
                        .into_iter()
                        .map(move |field| json!({"field": format!("{field:?}"), "crops": crops.clone()}))
                        .collect::<Vec<_>>()
                })
                .collect();
            json!(rows)
        }
        "lock" => {
            // Presses that set every pin, by the rule the authority plays back.
            use rareicon_world::thievery::{self, Lock, PickTier};
            let body: Value =
                serde_json::from_str(line.trim_start_matches("lock ")).unwrap_or_default();
            let Ok(lock) = serde_json::from_value::<Lock>(body["lock"].clone()) else {
                return json!({"bad": "no lock"});
            };
            let pick =
                PickTier::named(body["pick"].as_str().unwrap_or("")).unwrap_or(PickTier::ALL[0]);
            let level = body["level"].as_u64().unwrap_or(1) as u32;
            let (tier, seed) = (lock.tier(), lock.seed());
            let give = thievery::give(tier, pick, level);
            let mut at = 0u32;
            let mut presses = Vec::new();
            for pin in 0..tier.pins() {
                at += 220;
                while thievery::needle(tier, at).abs_diff(thievery::spot(seed, pin)) > give / 2 {
                    at += 1;
                }
                presses.push(at);
            }
            json!({"tier": format!("{tier:?}"), "mechanism": format!("{:?}", lock.mechanism()), "presses": presses})
        }
        "hoe" => json!(rareicon_world::items::HOE),
        "stalls" => {
            use rareicon_world::thievery::Lock;
            let rows: Vec<Value> = rareicon_world::settlement::settlements()
                .iter()
                .flat_map(|settlement| settlement.props.iter())
                .filter(|prop| rareicon_world::villagers::wares(prop).is_some())
                .filter_map(|prop| {
                    let town = rareicon_world::watch::watching(prop.at * tile)?;
                    let house = prop.at.floor().as_ivec2();
                    let front =
                        (prop.at + rareicon_world::villagers::front_of(&prop.piece) * 1.5) * tile;
                    let lock = Lock::Shop(house);
                    Some(json!({
                        "house": [house.x, house.y], "town": format!("{town:?}"),
                        "front": [front.x, front.y], "piece": prop.piece,
                        "mechanism": format!("{:?}", lock.mechanism()),
                        "walkable": rareicon_world::chamfer::walkable_at(front / tile),
                        "reopens": rareicon_world::chamfer::walkable_at(front),
                    }))
                })
                .collect();
            json!(rows)
        }
        "sow" => {
            use rareicon_world::farming::{Field, Wants, fields_of, this_years, wants};
            let mut rows = Vec::new();
            for house in houses() {
                for (nth, ground) in fields_of(&house).into_iter().enumerate() {
                    let field = Field {
                        farm: house.id,
                        low: ground.low,
                        size: ground.size,
                        nth: nth as u16,
                    };
                    for day in 24..48 {
                        let now = rareicon_world::WorldTime::from_days(f64::from(day) + 0.42);
                        if let (Wants::Sow { .. }, Some(crop)) = (
                            wants(&house, &field, None, now),
                            this_years(&house, &field, now),
                        ) {
                            rows.push(json!({
                                "low": [field.low.x, field.low.y], "size": [field.size.x, field.size.y],
                                "seed": crop.seed.0, "plant": crop.plant.0, "elapsed": now.elapsed,
                            }));
                            break;
                        }
                    }
                }
            }
            json!(rows)
        }
        "path" => {
            let mut numbers = words.filter_map(|word| word.parse::<f32>().ok());
            let mut next = || numbers.next().unwrap_or(0.0);
            let (from, to) = (Vec2::new(next(), next()), Vec2::new(next(), next()));
            json!(path(from, to, next()))
        }
        // Each tower's cars where they stand and how they stand at the
        // world's `elapsed`: the mouth a body boards by, the deck it steps
        // off onto, and whether each car is down, up or riding.
        "lift" => {
            use rareicon_world::structures::{self, CARS};
            let now = rareicon_world::WorldTime {
                elapsed: words
                    .next()
                    .and_then(|word| word.parse().ok())
                    .unwrap_or(0.0),
            };
            let point = |at: Vec2| json!([at.x, at.y]);
            json!(
                structures::all()
                    .take(4)
                    .map(|tower| json!({
                        "deck": point(tower.stands),
                        "cars": (0..CARS).map(|which| json!({
                            "car": point(tower.car_of(which)),
                            "mouth": point(tower.boarding_of(which)),
                            "state": format!("{:?}", structures::car_of(now, which)),
                            "ground_open": structures::mouth(now, which, false).open(),
                            "top_open": structures::mouth(now, which, true).open(),
                        })).collect::<Vec<_>>(),
                    }))
                    .collect::<Vec<_>>()
            )
        }
        // Where each key held alone walks, in world units.
        "keys" => {
            let way = |intent: MoveIntent| {
                let way = intent.to_world_dir();
                json!([way.x, way.y])
            };
            json!({
                "up": way(MoveIntent { up: true, ..default() }),
                "down": way(MoveIntent { down: true, ..default() }),
                "left": way(MoveIntent { left: true, ..default() }),
                "right": way(MoveIntent { right: true, ..default() }),
            })
        }
        #[cfg(feature = "host")]
        "war" => {
            let at = rareicon_server::war::field();
            json!({"field": [at.x, at.y]})
        }
        "watching" => {
            let (x, y): (f32, f32) = (
                words
                    .next()
                    .and_then(|word| word.parse().ok())
                    .unwrap_or(0.0),
                words
                    .next()
                    .and_then(|word| word.parse().ok())
                    .unwrap_or(0.0),
            );
            json!({"town": rareicon_world::watch::watching(Vec2::new(x, y)).map(|town| format!("{town:?}"))})
        }
        other => json!({"bad": format!("nothing to ask of {other}")}),
    }
}

fn run(app: &mut App, line: &str) {
    let (word, rest) = line.split_once(' ').unwrap_or((line, ""));
    let world = app.world_mut();
    match word {
        "state" => say("state", state(world)),
        "near" => say("near", near(world)),
        "rows" => say("rows", world_rows(world)),
        // Off this thread: a stalled frame trips a debug assert in lightyear's
        // checkpoint map; see the plan.
        "ask" => {
            let rest = rest.to_string();
            std::thread::spawn(move || say("ask", ask(&rest)));
        }
        "keys" => {
            let wanted = serde_json::from_str(rest).unwrap_or_default();
            world.resource_mut::<Keys>().0 = wanted;
            world.remove_resource::<Goal>();
        }
        "stop" => {
            world.resource_mut::<Keys>().0 = PlayerInput::Idle;
            world.remove_resource::<Goal>();
        }
        // Keys held by name until `stop`: `press right run`.
        "press" => {
            let held: Vec<&str> = rest.split_whitespace().collect();
            let on = |key: &str| held.contains(&key);
            world.resource_mut::<Keys>().0 = PlayerInput::Move(MoveIntent {
                up: on("up"),
                down: on("down"),
                left: on("left"),
                right: on("right"),
                run: on("run"),
                ..default()
            });
            world.remove_resource::<Goal>();
        }
        "goto" => {
            let mut words = rest
                .split_whitespace()
                .filter_map(|word| word.parse::<f32>().ok());
            let (x, y) = (words.next().unwrap_or(0.0), words.next().unwrap_or(0.0));
            let within = words.next().unwrap_or(6.0);
            let secs = words.next().unwrap_or(40.0);
            let now = Instant::now();
            world.insert_resource(Goal {
                to: Vec2::new(x, y),
                within,
                run: words.next().is_some(),
                until: now + Duration::from_secs_f32(secs),
                last: Vec2::splat(f32::MAX),
                checked: now,
                sidestep: 1.2,
                until_side: None,
            });
        }
        "send" => {
            let (name, body) = rest.split_once(' ').unwrap_or((rest, "null"));
            let answer = wire!(
                name,
                world,
                body,
                DeedRequest,
                Took,
                Craft,
                Sip,
                PutOn,
                TakeOff,
                CastRequest,
                PickLock,
                LiftPurse,
                Sneak,
                Hitch,
                Ride,
                Look,
                Stow,
                SetDown,
                TakeUp,
                PutDown,
                PickUp,
                Buy,
                Sell,
                Reply,
                TakeOver,
                SetStance,
                March,
                ViewAt,
                Hail,
                SummonRequest,
            );
            say("sent", json!({"type": name, "r": answer}));
        }
        "stall" => {
            let ms = rest.trim().parse().unwrap_or(0);
            std::thread::sleep(Duration::from_millis(ms));
            say("stalled", json!(ms));
        }
        "quit" => std::process::exit(0),
        other => say("bad", json!({"line": other})),
    }
}

fn lines() -> Receiver<String> {
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines().map_while(Result::ok) {
            if tx.send(line).is_err() {
                break;
            }
        }
        std::process::exit(0);
    });
    rx
}

fn player_app() -> App {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins)
        .add_plugins(bevy::state::app::StatesPlugin);
    super::connect::client(&mut app, |_, _| {});
    app.init_resource::<Keys>()
        .init_resource::<Told>()
        .add_systems(Update, say_hello.run_if(not(resource_exists::<Greeted>)))
        .add_systems(Update, (keys, steer, listen))
        .add_systems(
            FixedPreUpdate,
            press.in_set(InputSystems::WriteClientInputs),
        );
    inbox!(
        app, Gathered, Crafted, Thieved, Laden, Heard, Offered, Closing, Notched
    );
    app.finish();
    app.cleanup();
    app
}

/// `PLAYBOT_ADDR`, and `PLAYBOT_DOOR` with `PLAYBOT_SECRET` to come in as a
/// keyed guest, or nothing to mint a dev token as a keyless one.
#[test]
#[ignore = "a player, for tools/merged-play to drive"]
fn play() {
    let addr: SocketAddr = env("PLAYBOT_ADDR")
        .expect("PLAYBOT_ADDR")
        .parse()
        .expect("an address");
    let auth = match (env("PLAYBOT_DOOR"), env("PLAYBOT_SECRET")) {
        (Some(door), Some(secret)) => door_auth(&door, &secret),
        _ => Authentication::Manual {
            server_addr: addr,
            client_id: env("PLAYBOT_ID")
                .and_then(|id| id.parse().ok())
                .unwrap_or(7),
            private_key: [0; 32],
            protocol_id: PROTOCOL_ID,
        },
    };
    let mut app = player_app();
    dial(&mut app, addr, auth);
    let heard = lines();
    let frame = Duration::from_millis(8);
    loop {
        let began = Instant::now();
        app.update();
        while let Ok(line) = heard.try_recv() {
            run(&mut app, line.trim());
        }
        if let Some(rest) = frame.checked_sub(began.elapsed()) {
            std::thread::sleep(rest);
        }
    }
}

/// A hosted world as `net::host` builds it, staging a war, behind a UDP port
/// rather than a channel so two separate commanders can dial it.
#[cfg(feature = "host")]
#[test]
#[ignore = "a host, for tools/merged-play to drive"]
fn host_war() {
    use bevy::log::LogPlugin;
    use lightyear::netcode::NetcodeServer;
    use lightyear::prelude::server::{NetcodeConfig, ServerPlugins, ServerUdpIo, Start};

    let addr: SocketAddr = env("PLAYBOT_ADDR")
        .expect("PLAYBOT_ADDR")
        .parse()
        .expect("an address");
    let tick = Duration::from_secs_f64(1.0 / f64::from(mmorpg_net::TICK_HZ));
    rareicon_world::warm::WATCH.want();
    std::thread::spawn(rareicon_world::warm::watch);
    let mut app = App::new();
    app.add_plugins(MinimalPlugins)
        .add_plugins(bevy::state::app::StatesPlugin)
        .add_plugins(LogPlugin::default())
        .add_plugins(ServerPlugins {
            tick_duration: tick,
        })
        .add_plugins(RoomPlugin)
        .add_plugins(mmorpg_net::dim2::ProtocolPlugin)
        .add_plugins(rareicon_server::RareiconServer)
        .insert_resource(rareicon_server::war::WarMatch)
        .insert_resource(rareicon_server::ArriveAt(rareicon_server::war::field()))
        .add_systems(Startup, move |mut commands: Commands| {
            let mut config = NetcodeConfig::default()
                .with_protocol_id(PROTOCOL_ID)
                .with_key([0; 32])
                .with_client_timeout_secs(600);
            config.server_addr_check = false;
            let server = commands
                .spawn((
                    Name::from("rareicon"),
                    NetcodeServer::new(config),
                    LocalAddr(addr),
                    ServerUdpIo,
                ))
                .id();
            commands.trigger(Start { entity: server });
        });
    app.finish();
    app.cleanup();
    say("hosting", json!({"addr": addr.to_string()}));
    let mut last = Instant::now();
    loop {
        let began = Instant::now();
        app.update();
        if began.elapsed() > Duration::from_millis(250) {
            say("slow", json!({"ms": began.elapsed().as_millis()}));
        }
        if began.duration_since(last) > Duration::from_secs(2) {
            last = began;
            let world = app.world_mut();
            let mut soldiers = world.query::<(&Soldier, &Position, &Health)>();
            let rows: Vec<Value> = soldiers
                .iter(world)
                .map(|(soldier, at, health)| {
                    json!([soldier.side, soldier.squad, at.0.x, at.0.y, health.current])
                })
                .collect();
            say("soldiers", json!(rows));
        }
        if let Some(rest) = tick.checked_sub(began.elapsed()) {
            std::thread::sleep(rest);
        }
    }
}
