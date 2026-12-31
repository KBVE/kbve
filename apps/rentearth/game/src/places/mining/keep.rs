//! What has been mined and learnt, kept with the player's game.

use std::collections::HashMap;

use bevy::app::AppExit;
use bevy::math::I64Vec3;
use bevy::prelude::*;
use kbve_proto::kbve::profession::v1::{NodeKept, WorkKept};

use super::lode::Key;
use super::work::{Veins, now};
use crate::actors::people::Player;
use crate::items::cooking::Skills;

const FILE: &str = "work";
/// Seconds after the last of it changes that it is written.
const SETTLES: f32 = 2.0;
/// Seconds after which any vein is whole again, and forgotten.
const FORGOTTEN: u64 = 7 * 24 * 3600;

/// The experience kept, till there is a player to have it.
#[derive(Resource)]
pub struct Learnt(HashMap<String, u64>);

fn kept(veins: &Veins, learnt: &HashMap<String, u64>, now: u64) -> WorkKept {
    let mut nodes: Vec<NodeKept> = veins
        .0
        .iter()
        .filter(|(_, (_, at))| now < at + FORGOTTEN)
        .map(|(key, (taken, at))| NodeKept {
            seed: key.seed,
            x: key.cell.x,
            y: key.cell.y,
            z: key.cell.z,
            taken: *taken,
            worked_at: *at,
        })
        .collect();
    nodes.sort_by_key(|n| (n.seed, n.x, n.y, n.z));
    WorkKept {
        experience: learnt.iter().map(|(k, v)| (k.clone(), *v)).collect(),
        nodes,
    }
}

fn read(kept: WorkKept) -> (Veins, HashMap<String, u64>) {
    let veins = kept
        .nodes
        .into_iter()
        .map(|n| {
            let key = Key {
                seed: n.seed,
                cell: I64Vec3::new(n.x, n.y, n.z),
            };
            (key, (n.taken, n.worked_at))
        })
        .collect();
    (Veins(veins), kept.experience.into_iter().collect())
}

pub fn load(mut commands: Commands) {
    let found = crate::base::save::read::<WorkKept>(FILE, None).unwrap_or_default();
    let (veins, learnt) = read(found);
    commands.insert_resource(veins);
    commands.insert_resource(Learnt(learnt));
}

/// The player has what they had learnt back.
pub fn recall(
    mut commands: Commands,
    learnt: Option<Res<Learnt>>,
    mut player: Query<&mut Skills, With<Player>>,
) {
    let (Some(learnt), Ok(mut skills)) = (learnt, player.single_mut()) else {
        return;
    };
    for (profession, xp) in &learnt.0 {
        let held = skills.0.entry(profession.clone()).or_default();
        *held = (*held).max(*xp);
    }
    commands.remove_resource::<Learnt>();
}

pub fn write(
    time: Res<Time<Real>>,
    veins: Res<Veins>,
    learnt: Option<Res<Learnt>>,
    player: Query<Ref<Skills>, With<Player>>,
    mut exits: MessageReader<AppExit>,
    mut due: Local<Option<f32>>,
) {
    let Ok(skills) = player.single() else {
        return;
    };
    let changed = |added: bool, changed: bool| changed && !added;
    if learnt.is_none()
        && (changed(veins.is_added(), veins.is_changed())
            || changed(skills.is_added(), skills.is_changed()))
    {
        *due = Some(SETTLES);
    }
    let leaving = exits.read().next().is_some();
    let Some(left) = due.as_mut() else {
        return;
    };
    *left -= time.delta_secs();
    if *left > 0.0 && !leaving {
        return;
    }
    *due = None;
    let kept = kept(&veins, &skills.0, now());
    if leaving {
        crate::base::save::write(FILE, &kept);
        return;
    }
    bevy::tasks::AsyncComputeTaskPool::get()
        .spawn(async move { crate::base::save::write(FILE, &kept) })
        .detach();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_mined_and_learnt_reads_back_as_kept_and_the_long_grown_back_is_dropped() {
        let key = |n| Key {
            seed: 9,
            cell: I64Vec3::new(n, -70_000, 3),
        };
        let veins = Veins(HashMap::from([
            (key(1), (12, 1_000_000)),
            (key(2), (40, 1_000_000 - FORGOTTEN)),
        ]));
        let learnt = HashMap::from([("mining".to_string(), 321)]);
        let json = kbve_proto::json::to_value(&kept(&veins, &learnt, 1_000_010)).unwrap();
        let back: WorkKept = kbve_proto::json::from_str(&json.to_string()).unwrap();
        let (veins, learnt) = read(back);
        assert_eq!(veins.0, HashMap::from([(key(1), (12, 1_000_000))]));
        assert_eq!(learnt["mining"], 321);
    }
}
