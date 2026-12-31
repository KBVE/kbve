//! A way of carrying oneself: the stand, walk, jog, sprint, turns and breaks a figure plays in
//! place of its character's own, each a sequence named in `assets/models/carriages.json`.

use std::collections::{BTreeMap, HashMap};
use std::sync::OnceLock;

use crate::actors::people::Npc;
use crate::combat::melee::MOVES;

use super::*;

/// On a figure: the carriage it has, by name. Given to one without by its
/// npcdb row's `animation_set`, or its character's row's.
#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub struct Carriage(pub String);

/// A carriage as written: the sequence it has for each state, by name.
#[derive(serde::Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub(super) struct Way {
    idle: Option<String>,
    walk: Option<String>,
    jog: Option<String>,
    sprint: Option<String>,
    turn_l: Option<String>,
    turn_r: Option<String>,
    breaks: Vec<String>,
    /// Setting off and pulling up. Play has no state for either: the museum
    /// chains them.
    walk_start: Option<String>,
    walk_stop: Option<String>,
    jog_start: Option<String>,
    jog_stop: Option<String>,
}

#[derive(serde::Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
struct Written {
    carriages: BTreeMap<String, Way>,
    /// What the crowd's figures have, each by a number of its own: null is
    /// the character's own.
    crowd: Vec<Option<String>>,
}

fn written() -> &'static Written {
    static WRITTEN: OnceLock<Written> = OnceLock::new();
    WRITTEN.get_or_init(|| {
        crate::base::kept::read(&crate::assets_dir().join("models/carriages.json"))
            .unwrap_or_default()
    })
}

/// Each npcdb row's `animation_set`, by its ref.
fn sets() -> &'static HashMap<&'static str, &'static str> {
    static SETS: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    SETS.get_or_init(|| {
        crate::base::rows::npcs()
            .npcs
            .iter()
            .filter_map(|npc| Some((npc.r#ref.as_str(), npc.animation_set.as_deref()?)))
            .collect()
    })
}

impl Carriage {
    /// What someone who is `row` of the npcdb and drawn as `cast` has: their
    /// own row's, else their character's.
    pub fn of(row: Option<&str>, cast: &str) -> Option<Self> {
        row.and_then(|row| sets().get(row))
            .or_else(|| sets().get(cast))
            .map(|set| Self((*set).to_owned()))
    }

    /// What one of the crowd has, by a number of its own.
    pub fn of_crowd(own: u32) -> Option<Self> {
        among(&written().crowd, own)
    }
}

fn among(crowd: &[Option<String>], own: u32) -> Option<Carriage> {
    crowd
        .get(own as usize % crowd.len().max(1))?
        .clone()
        .map(Carriage)
}

/// A carriage on a model: each state's sequence where the model has it, and
/// none where the state is left to the character's own.
#[derive(Clone, Default)]
pub(super) struct Borne {
    pub(super) idle: Option<Part>,
    pub(super) walk: Option<Gait>,
    pub(super) jog: Option<Gait>,
    pub(super) sprint: Option<Part>,
    /// To the left, and to the right.
    pub(super) turns: [Option<Part>; 2],
    pub(super) breaks: Vec<Part>,
}

impl Borne {
    fn of(way: &Way, every: &BTreeMap<String, Part>) -> Self {
        let part = |name: &Option<String>| every.get(name.as_deref()?).copied();
        // One the bake measured no travel in has no pace to hold its feet to
        // the ground by.
        let going = |name: &Option<String>| part(name).filter(|part| part.cycle.speed > 0.0);
        let gait = |part: Part| Gait {
            node: part.node,
            start: part.cycle.start,
            length: part.cycle.length,
            speed: part.cycle.speed,
        };
        Self {
            idle: part(&way.idle),
            walk: going(&way.walk).map(gait),
            jog: going(&way.jog).map(gait),
            sprint: going(&way.sprint),
            turns: [part(&way.turn_l), part(&way.turn_r)],
            breaks: (way.breaks.iter())
                .filter_map(|name| every.get(name).copied())
                .collect(),
        }
    }

    pub(super) fn nodes(&self) -> impl Iterator<Item = AnimationNodeIndex> + '_ {
        [self.idle, self.sprint]
            .into_iter()
            .chain(self.turns)
            .flatten()
            .chain(self.breaks.iter().copied())
            .map(|part| part.node)
            .chain([self.walk, self.jog].into_iter().flatten().map(|g| g.node))
    }
}

fn carried_as(
    written: &BTreeMap<String, Way>,
    every: &BTreeMap<String, Part>,
) -> HashMap<String, Borne> {
    written
        .iter()
        .map(|(name, way)| (name.clone(), Borne::of(way, every)))
        .filter(|(_, carried)| carried.nodes().next().is_some())
        .collect()
}

/// The sequences any carriage, a sidearm, a blow or a pair plays, by name.
pub(super) fn played() -> std::collections::HashSet<&'static str> {
    (written().carriages.values())
        .flat_map(|way| {
            [
                &way.idle,
                &way.walk,
                &way.jog,
                &way.sprint,
                &way.turn_l,
                &way.turn_r,
            ]
            .into_iter()
            .flatten()
            .chain(&way.breaks)
        })
        .map(String::as_str)
        .chain(SIDEARM.map(|(_, name)| name))
        .chain(KNOCKS)
        .chain(FALLS)
        .chain(STUN)
        .chain(THROWN_UP)
        .chain(MOVES.into_iter().flat_map(|mv| [mv.by, mv.on]))
        .collect()
}

/// Each carriage a model with these sequences has any of.
pub(super) fn carried(every: &BTreeMap<String, Part>) -> HashMap<String, Borne> {
    carried_as(&written().carriages, every)
}

fn chained(written: &BTreeMap<String, Way>, known: &[&str]) -> Vec<(String, Vec<String>)> {
    let mut chains = Vec::new();
    for (name, way) in written {
        for (pace, going, start, stop) in [
            ("walk", &way.walk, &way.walk_start, &way.walk_stop),
            ("jog", &way.jog, &way.jog_start, &way.jog_stop),
        ] {
            let clips: Option<Vec<String>> = [&way.idle, start, going, stop, &way.idle]
                .into_iter()
                .map(|clip| clip.clone().filter(|clip| known.contains(&clip.as_str())))
                .collect();
            if let Some(clips) = clips {
                chains.push((format!("carriage.{name}.{pace}"), clips));
            }
        }
    }
    chains
}

impl Models {
    /// The carriages a character has any sequence of, by name.
    pub fn carriages(&self, cast: &str) -> Vec<String> {
        let mut names: Vec<String> = (self.0.get(cast).into_iter())
            .flat_map(|model| model.carried.keys().cloned())
            .collect();
        names.sort();
        names
    }

    /// Each carriage's standing, setting off, going, pulling up and standing
    /// again, where a character has all of them: for the museum to chain.
    pub fn carriage_chains(&self, cast: &str) -> Vec<(String, Vec<String>)> {
        let Some(model) = self.0.get(cast) else {
            return Vec::new();
        };
        let known: Vec<&str> = model.every.keys().map(String::as_str).collect();
        chained(&written().carriages, &known)
    }
}

type Uncarried = (Added<Figure>, Without<Carriage>);

pub(super) fn carry(
    mut commands: Commands,
    figures: Query<(Entity, Option<&Npc>, Option<&Cast>), Uncarried>,
) {
    for (figure, npc, cast) in &figures {
        let cast = cast.map_or(default_cast(), |cast| cast.0.as_str());
        if let Some(carriage) = Carriage::of(npc.map(|npc| npc.0.as_str()), cast) {
            commands.entity(figure).insert(carriage);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn part(node: usize, speed: f32) -> Part {
        Part {
            node: AnimationNodeIndex::new(node),
            cycle: Measure {
                speed,
                start: 0.0,
                length: 1.0,
                support: [0.0; 16],
                swung: 0.0,
                drift: None,
                heading: None,
                faced: None,
                rises: None,
                high: None,
            },
        }
    }

    fn named(name: &str) -> Option<String> {
        Some(name.to_owned())
    }

    fn way() -> Way {
        Way {
            idle: named("f_idle"),
            walk: named("f_walk"),
            jog: named("f_jog"),
            sprint: named("f_sprint"),
            turn_l: named("f_turn_l"),
            turn_r: named("f_turn_r"),
            breaks: vec!["f_break".into(), "f_scan".into()],
            walk_start: named("f_walk_start"),
            walk_stop: named("f_walk_stop"),
            ..default()
        }
    }

    fn every(names: &[(&str, f32)]) -> BTreeMap<String, Part> {
        (names.iter().enumerate())
            .map(|(node, (name, speed))| ((*name).to_owned(), part(node + 10, *speed)))
            .collect()
    }

    #[test]
    fn a_carriage_has_its_own_sequence_for_each_state() {
        let every = every(&[
            ("f_idle", 0.0),
            ("f_walk", 1.4),
            ("f_jog", 4.6),
            ("f_sprint", 6.9),
            ("f_turn_l", 0.0),
            ("f_turn_r", 0.0),
            ("f_break", 0.0),
            ("f_scan", 0.0),
        ]);
        let carried = Borne::of(&way(), &every);
        let node = |name: &str| every[name].node;
        assert_eq!(carried.idle.map(|p| p.node), Some(node("f_idle")));
        assert_eq!(carried.walk.map(|g| g.node), Some(node("f_walk")));
        assert_eq!(carried.jog.map(|g| g.node), Some(node("f_jog")));
        assert_eq!(carried.sprint.map(|p| p.node), Some(node("f_sprint")));
        assert_eq!(
            carried.turns.map(|p| p.map(|p| p.node)),
            [Some(node("f_turn_l")), Some(node("f_turn_r"))]
        );
        assert_eq!(carried.breaks.len(), 2);
        assert_eq!(carried.nodes().count(), 8);
        // Its feet are held to the ground by its own measured pace.
        assert_eq!(carried.walk.map(|g| g.speed), Some(1.4));
        assert_eq!(carried.jog.map(|g| g.reach()), Some(4.6));
    }

    #[test]
    fn a_state_it_has_no_sequence_for_is_left_to_the_characters_own() {
        let every = every(&[("f_idle", 0.0), ("f_jog", 4.6)]);
        let carried = Borne::of(&way(), &every);
        assert!(carried.idle.is_some() && carried.jog.is_some());
        assert!(carried.walk.is_none() && carried.sprint.is_none());
        assert_eq!(carried.turns.map(|p| p.is_some()), [false, false]);
        assert!(carried.breaks.is_empty());
        // The walk left to the character's, its own jog still takes over
        // from it by speed.
        let walk = Gait {
            node: AnimationNodeIndex::new(1),
            start: 0.0,
            length: 4.0,
            speed: 2.0,
        };
        let (_, w, j, reach) = gaits(carried.walk.unwrap_or(walk), carried.jog, 4.6, 1.0);
        assert_eq!((w, j), (0.0, 1.0));
        assert!((reach - 4.6).abs() < 1e-5);
    }

    #[test]
    fn one_measured_going_nowhere_is_not_moved_to() {
        let every = every(&[
            ("f_idle", 0.0),
            ("f_walk", 0.0),
            ("f_jog", 0.0),
            ("f_sprint", 0.0),
        ]);
        let carried = Borne::of(&way(), &every);
        assert!(carried.idle.is_some(), "a stand covers no ground");
        assert!(carried.walk.is_none() && carried.jog.is_none() && carried.sprint.is_none());
    }

    #[test]
    fn without_the_packs_no_one_has_a_carriage() {
        let written = BTreeMap::from([("feminine".to_owned(), way())]);
        let own = every(&[("idle", 0.0), ("walk", 2.0), ("jog", 5.1), ("sprint", 7.1)]);
        assert!(carried_as(&written, &own).is_empty());
        assert!(chained(&written, &["idle", "walk", "jog"]).is_empty());
        let packed = every(&[("idle", 0.0), ("walk", 2.0), ("f_idle", 0.0)]);
        assert_eq!(carried_as(&written, &packed).len(), 1);
    }

    #[test]
    fn a_carriage_with_its_start_and_stop_is_chained() {
        let written = BTreeMap::from([("feminine".to_owned(), way())]);
        let known = ["f_idle", "f_walk", "f_walk_start", "f_walk_stop", "f_jog"];
        assert_eq!(
            chained(&written, &known),
            [(
                "carriage.feminine.walk".to_owned(),
                ["f_idle", "f_walk_start", "f_walk", "f_walk_stop", "f_idle"]
                    .map(str::to_owned)
                    .to_vec()
            )]
        );
    }

    #[test]
    fn someone_carries_themselves_as_their_row_says_or_their_characters() {
        assert_eq!(
            Carriage::of(Some("rentearth-lucky"), "rentearth-technician"),
            Some(Carriage("feminine".into()))
        );
        assert_eq!(
            Carriage::of(None, "rentearth-lucky"),
            Some(Carriage("feminine".into())),
            "anyone drawn as her moves as her body does"
        );
        assert_eq!(Carriage::of(None, "rentearth-technician"), None);
        assert_eq!(Carriage::of(Some("no-such-row"), "no-such-cast"), None);
    }

    #[test]
    fn what_a_sidearm_a_blow_or_a_pair_plays_is_not_shelved() {
        let played = played();
        for name in KNOCKS.into_iter().chain(FALLS).chain(STUN).chain(THROWN_UP) {
            assert!(played.contains(name), "{name}");
        }
        for mv in MOVES {
            assert!(played.contains(mv.by) && played.contains(mv.on), "{mv:?}");
        }
        for (role, name) in SIDEARM {
            assert!(played.contains(name), "{role}: {name}");
        }
    }

    #[test]
    fn the_crowd_is_dealt_its_carriages_round() {
        let crowd = [None, named("dekker"), named("gideon")];
        assert_eq!(among(&crowd, 0), None);
        assert_eq!(among(&crowd, 4), Some(Carriage("dekker".into())));
        assert_eq!(among(&crowd, 5), Some(Carriage("gideon".into())));
        assert_eq!(among(&[], 7), None);
    }

    #[test]
    fn what_is_written_reads_and_names_only_carriages_there_are() {
        let path =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/models/carriages.json");
        let written: Written =
            serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        assert!(written.carriages.contains_key("feminine"));
        for name in written.crowd.iter().flatten() {
            assert!(written.carriages.contains_key(name), "{name}");
        }
        for set in ["rentearth-lucky", "rentearth-broker", "rentearth-h0lybyte"]
            .into_iter()
            .filter_map(|row| sets().get(row))
        {
            assert!(written.carriages.contains_key(*set), "{set}");
        }
    }
}
