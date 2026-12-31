//! Those of the npcdb who keep a post in the city: a row's `rentearth.post`
//! is where, as `x y z heading` in the city's frame, and its `rentearth.wears`
//! what they have on. Each is made while the player is near.

use std::sync::OnceLock;
use std::time::Duration;

use bevy::prelude::*;
use bevy::time::common_conditions::on_real_timer;

use crate::actors::figure::Figure;
use crate::actors::model::Cast;
use crate::actors::people::{Npc, Player};
use crate::actors::sight::{Comes, PATIENCE, Sight};
use crate::items::gear::Wears;
use crate::places::city::Arrival;
use crate::places::solid::{Solids, embody};

/// Metres from the player one is made within, past which it is made though the
/// eye is on the place, and past which it is unmade.
const MADE: f32 = 200.0;
const TINY: f32 = 160.0;
const KEPT: f32 = 230.0;
/// How far over its row's height the deck is looked for from, and under.
const OVER: f32 = 2.0;
const UNDER: f32 = 4.0;
const EVERY: Duration = Duration::from_millis(500);

pub struct PostsPlugin;

impl Plugin for PostsPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, keep.run_if(on_real_timer(EVERY)));
    }
}

struct Post {
    npc: &'static str,
    at: Vec3,
    /// Radians, as a [`Figure`]'s yaw.
    yaw: f32,
    wears: &'static str,
    cast: Option<&'static str>,
}

#[derive(Component)]
struct Kept(usize);

fn posts() -> &'static [Post] {
    static POSTS: OnceLock<Vec<Post>> = OnceLock::new();
    POSTS.get_or_init(|| {
        let rows = &crate::base::rows::npcs().npcs;
        rows.iter()
            .filter_map(|npc| {
                let said = |key: &str| crate::base::rows::said(npc, key);
                let (at, yaw) = stand(said("rentearth.post")?)?;
                Some(Post {
                    npc: &npc.r#ref,
                    at,
                    yaw,
                    wears: said("rentearth.wears").unwrap_or_default(),
                    cast: said("rentearth.cast"),
                })
            })
            .collect()
    })
}

/// A post as its row gives it.
fn stand(said: &str) -> Option<(Vec3, f32)> {
    let n: Vec<f32> = said
        .split_whitespace()
        .map(|v| v.parse().ok())
        .collect::<Option<_>>()?;
    let [x, y, z, heading] = n[..] else {
        return None;
    };
    Some((Vec3::new(x, y, z), heading.to_radians()))
}

fn keep(
    mut commands: Commands,
    arrival: Option<Res<Arrival>>,
    player: Query<&Transform, With<Player>>,
    kept: Query<(Entity, &Kept)>,
    sight: Sight,
    solids: Solids,
    mut seen: Local<std::collections::HashMap<usize, u32>>,
) {
    if arrival.is_none_or(|arrival| *arrival != Arrival::Arrived) {
        return;
    }
    let Ok(player) = player.single() else {
        return;
    };
    let frame = crate::places::scene::city_frame();
    for (nth, post) in posts().iter().enumerate() {
        let at = frame.transform_point(post.at);
        let off = at.distance(player.translation);
        let made = kept.iter().find(|(_, kept)| kept.0 == nth);
        match made {
            Some((entity, ..)) if off > KEPT => commands.entity(entity).despawn(),
            None if off < MADE => {
                let before = off <= TINY && sight.sees(at);
                let waits = seen.entry(nth).or_default();
                *waits = if before { *waits + 1 } else { 0 };
                if before && *waits < (PATIENCE / EVERY.as_secs_f32()) as u32 {
                    continue;
                }
                let from = at.y + OVER;
                let Some(floor) = solids
                    .top(at.xz(), from)
                    .filter(|top| from - top <= OVER + UNDER)
                else {
                    continue;
                };
                let turn = frame.rotation.to_euler(EulerRot::YXZ).0;
                let mut figure = commands.spawn((
                    Kept(nth),
                    Npc(post.npc.into()),
                    Figure {
                        yaw: post.yaw + turn,
                        on: Some(floor),
                        relaxed: true,
                        ..default()
                    },
                    Wears::parse(&post.wears.replace(' ', ",")),
                    Transform::from_translation(at.with_y(floor)),
                ));
                if before {
                    figure.insert(Comes::here());
                }
                if let Some(cast) = post.cast {
                    figure.insert(Cast(cast.into()));
                }
                let figure = figure.id();
                embody(&mut commands, figure);
                info!("posts: {} stands at {:.1}", post.npc, at.with_y(floor));
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_post_is_four_numbers() {
        let (at, yaw) = stand("546.5 1 -277 180").unwrap();
        assert_eq!(at, Vec3::new(546.5, 1.0, -277.0));
        assert!((yaw - std::f32::consts::PI).abs() < 1e-6);
        assert!(stand("546.5 1 -277").is_none());
        assert!(stand("a b c d").is_none());
    }

    #[test]
    fn every_broker_but_the_one_at_the_landing_keeps_a_post_of_its_own() {
        use crate::actors::people::BROKER_ROW;
        use kbve_proto::kbve::npc::v1::NpcTypeFlag;
        let brokers: Vec<_> = crate::base::rows::npcs()
            .npcs
            .iter()
            .filter(|npc| npc.type_flags & NpcTypeFlag::Broker as i32 != 0)
            .filter(|npc| npc.games.iter().any(|game| game == crate::GAME))
            .collect();
        assert!(brokers.iter().any(|npc| npc.r#ref == BROKER_ROW));
        let posted: Vec<_> = brokers
            .iter()
            .filter(|npc| npc.r#ref != BROKER_ROW)
            .collect();
        assert!(posted.len() >= 2, "more than one broker in the city");
        let mut places = Vec::new();
        for npc in posted {
            let (at, _) = crate::base::rows::said(npc, "rentearth.post")
                .and_then(stand)
                .unwrap_or_else(|| panic!("{} has no post", npc.r#ref));
            assert!(
                places.iter().all(|other: &Vec3| other.distance(at) > 5.0),
                "{} stands on another's post",
                npc.r#ref
            );
            places.push(at);
        }
        let landing = crate::base::rows::npc(BROKER_ROW).unwrap();
        assert!(
            crate::base::rows::said(landing, "rentearth.post").is_none(),
            "the landing's broker is stood beside the player"
        );
    }
}
