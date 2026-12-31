//! Every figure drawn as the MetaHuman's skinned mesh, exported by
//! `bake/export_fbx.sh`, its 2K textures baked by Unreal, lit and shadowed as
//! any mesh.
//!
//! The body and the face come out on two skeletons, as in Unreal, where the
//! face's anim blueprint copies the body's pose each frame. Here the face's
//! joints are paired with the body's by name and copied the same way.

use bevy::app::AnimationSystems;
use bevy::gltf::GltfMaterialName;
use bevy::prelude::*;

use crate::actors::figure::{Figure, GETS_UP};

mod carriage;
mod load;
mod mip;
mod pose;
mod weapon;
pub use carriage::*;
pub use load::*;
pub use mip::*;
pub use pose::*;
pub use weapon::*;

/// The model a figure without a [`Cast`] wears: `RENTEARTH_MODEL_NAME`, or
/// the full-body build `bake/export_fbx.sh` makes.
pub fn default_cast() -> &'static str {
    crate::base::dev::get("RENTEARTH_MODEL_NAME").unwrap_or("rentearth-technician")
}

/// On a figure: which exported character it is drawn as, a folder under
/// `assets/models` (`bake/export_fbx.sh <name>` makes one). Without it, the
/// [`default_cast`]. Each is loaded once, when a figure first wears it.
#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub struct Cast(pub String);

/// `RENTEARTH_PREVIEW=1` draws the characters as a preview bake left them
/// (`RENTEARTH_BAKE_PREVIEW=1 bake/export_fbx.sh`), where there is one.
fn model_dir(cast: &str) -> String {
    static PREVIEW: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    let preview = *PREVIEW
        .get_or_init(|| crate::base::dev::get("RENTEARTH_PREVIEW").is_some_and(|v| v == "1"));
    let previewed = format!("preview/models/{cast}");
    match preview
        && crate::assets_dir()
            .join(&previewed)
            .join("character.glb")
            .is_file()
    {
        true => previewed,
        false => format!("models/{cast}"),
    }
}

/// Whether the default character is drawn from a preview bake.
pub fn previewed() -> bool {
    model_dir(default_cast()).starts_with("preview/")
}

/// The folder under the assets a character is read from, preview or not.
pub fn folder(cast: &str) -> String {
    model_dir(cast)
}

/// One file per character: its mesh, every sequence by name, every texture
/// once. A file per sequence held every texture in memory once per sequence.
fn character(cast: &str) -> String {
    format!("{}/character.glb", model_dir(cast))
}
/// The breaks' names in the file, each numbered from one: see `Model::breaks`.
const BREAKS: [&str; 3] = ["idle_break", "relaxed_idle_break", "crouch_idle_break"];
/// What is played once over the standing and the going, by name: a shuffle
/// of the feet turning on the spot, the harder landings, a slide, going
/// down onto the haunches and up off them, and sitting. Those with a
/// `rifle_` of the same name have it played with a weapon held.
const ACTS: [&str; 42] = [
    "turn_l",
    "turn_r",
    "land_heavy",
    "land_roll",
    "land_stumble",
    "slide",
    "crouch_down",
    "crouch_up",
    "sit",
    "sit_up",
    "rifle_turn_l",
    "rifle_turn_r",
    "rifle_land_heavy",
    "rifle_land_roll",
    "rifle_land_stumble",
    "rifle_crouch_down",
    "rifle_crouch_up",
    "rifle_fire",
    "rifle_hit_f_1",
    "rifle_hit_f_2",
    "rifle_hit_f_3",
    "rifle_hit_f_4",
    "rifle_hit_f_5",
    "rifle_hit_b_1",
    "rifle_hit_b_2",
    "rifle_hit_l_1",
    "rifle_hit_l_2",
    "rifle_hit_r_1",
    "rifle_hit_r_2",
    "rifle_hit",
    "rifle_death",
    "rifle_death_back",
    "getup_from_b",
    "getup_from_f",
    "rifle_aim",
    "rifle_reload",
    "rifle_dryfire",
    "dash_b",
    "dash_l",
    "dash_r",
    "rifle_toss",
    "rifle_melee",
];
/// What of [`ACTS`] the arms do, and are played for from the waist up over
/// a figure going: the weapon held to the eye, its magazine changed, its
/// trigger pulled on none, a shot, and a hit taken.
const ABOVE: [&str; 18] = [
    "rifle_toss",
    "rifle_aim",
    "rifle_reload",
    "rifle_dryfire",
    "rifle_fire",
    "rifle_hit_f_1",
    "rifle_hit_f_2",
    "rifle_hit_f_3",
    "rifle_hit_f_4",
    "rifle_hit_f_5",
    "rifle_hit_b_1",
    "rifle_hit_b_2",
    "rifle_hit_l_1",
    "rifle_hit_l_2",
    "rifle_hit_r_1",
    "rifle_hit_r_2",
    "rifle_hit",
    "rifle_melee",
];
/// The deaths, each chosen by which way its fall carries the body.
const DEATHS: [&str; 2] = ["rifle_death", "rifle_death_back"];
/// The hits pack's (`bake/anim_packs/hits.txt`), none of them in a file
/// baked without it. Knocked back by a blow from the front and forward by
/// one from behind: each a pose held in the air while the body is carried.
pub const KNOCKS: [&str; 2] = ["knock_b_kallari", "knock_f_kwang"];
/// Stunned: down into it, held there, and up out of it.
pub const STUN: [&str; 3] = [
    "stun_start_murdock",
    "stun_loop_murdock",
    "stun_end_murdock",
];
/// The falls a blow throws the body down by, chosen among with [`DEATHS`]:
/// back from one in front, forward from one behind, and where it stands
/// from one at a side.
pub const FALLS: [&str; 3] = ["death_belica", "death_b_murdock", "death_b_gideon"];
/// Metres short of which a fall drops the body where it stands, and how
/// nearly along the blow, as a cosine, one that carries it must go to be
/// chosen over that.
const DROPS: f32 = 0.5;
const ALONG: f32 = 0.5;
/// Seconds a stun's hold is crossed into its end.
const COMES_TO: f32 = 0.2;
/// The ways of getting up off the ground, each chosen by how the body lies;
/// and those a body down by a pair's sequence gets up by, the getups pack's
/// off either side too.
pub const GETUPS: [&str; 2] = ["getup_from_b", "getup_from_f"];
const THROWN_UP: [&str; 4] = [
    "getup_from_b",
    "getup_from_f",
    "getup_stand_l",
    "getup_stand_r",
];
/// Seconds a body down by a pair's sequence takes to come down from where
/// that ends onto the ground it gets up from, and seconds of a pair's
/// sequence played over what the figure was doing, and given back.
pub const LANDS_IN: f32 = 0.45;
const GRIPS: f32 = 0.2;
const LETS_GO: f32 = 0.35;
/// Seconds of a getting up played before the body stirs, and seconds the
/// death and the getting up are crossed over.
const BEFORE_STIRRING: f32 = 0.2;
const STIRS: f32 = 0.3;
/// Seconds a getting up cut short by another fall takes to fade under it.
const CUT_SHORT: f32 = 0.35;
/// The mask group of the bones below the waist, which a sequence played
/// for the body above it leaves alone.
const BELOW: u32 = 0;
/// How many times over the gaits a sequence played from the waist up is
/// weighed there: nodes are averaged by weight bone by bone, and the gaits
/// have the arms too.
const OVER: f32 = 16.0;
/// Seconds of a turn's sequence that are the step, and radians a second a
/// figure standing must be turning for its feet to take one.
const SHUFFLE: f32 = 0.53;
const TURNS_AT: f32 = 0.7;
/// Seconds going down onto the haunches or up off them takes, as measured
/// off the hips in the sample's.
const SHIFTS_IN: f32 = 0.9;
/// Seconds into the sample's getting up off a bench that the body leaves
/// the seat and that it is stood, and seconds sitting down or getting up
/// is given.
const RISES: (f32, f32) = (0.7, 2.1);
const SITS_IN: f32 = 1.4;
/// The gaits a weapon's holder goes other ways than ahead in.
const WAYS: [&str; 3] = ["walk", "jog", "crouch_walk"];

/// How a weapon is held, which is the set of sequences its holder plays: a
/// long arm at the shoulder, or a sidearm. An item's row names it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Firearm {
    #[default]
    Rifle,
    Pistol,
}

/// A sidearm's sequences by what each is played as: Lyra's pistol set for
/// what loops and what the arms do, the Game Animation Sample's for what
/// the rifle's are the sample's own of, the jump and the landings.
const SIDEARM: [(&str, &str); 34] = [
    ("idle", "lyra_pistol_idle_hipfire"),
    ("walk", "lyra_pistol_walk_f"),
    ("jog", "lyra_pistol_jog_f"),
    ("jump", "gasp_pistol_jump_start_stand"),
    ("land", "gasp_pistol_jump_land_stand_light"),
    ("crouch_idle", "lyra_pistol_crouch_idle"),
    ("crouch_walk", "lyra_pistol_crouch_walk_f"),
    ("walk_r", "lyra_pistol_walk_r"),
    ("walk_b", "lyra_pistol_walk_b"),
    ("walk_l", "lyra_pistol_walk_l"),
    ("jog_r", "lyra_pistol_jog_r"),
    ("jog_b", "lyra_pistol_jog_b"),
    ("jog_l", "lyra_pistol_jog_l"),
    ("crouch_walk_r", "lyra_pistol_crouch_walk_r"),
    ("crouch_walk_b", "lyra_pistol_crouch_walk_b"),
    ("crouch_walk_l", "lyra_pistol_crouch_walk_l"),
    ("land_heavy", "gasp_pistol_jump_land_stand_heavy"),
    ("land_roll", "gasp_pistol_jump_land_roll"),
    ("land_stumble", "gasp_pistol_jump_land_stumble"),
    ("crouch_down", "lyra_pistol_crouch_entry"),
    ("crouch_up", "lyra_pistol_crouch_exit"),
    ("fire", "lyra_pistol_fire"),
    ("aim", "lyra_pistol_idle_ads"),
    ("reload", "lyra_pistol_reload"),
    ("dryfire", "lyra_pistol_dry_fire"),
    ("melee", "lyra_pistol_melee"),
    ("equip", "lyra_pistol_equip"),
    ("idle_break_1", "lyra_pistol_idle_break_scan"),
    ("idle_break_2", "gasp_pistol_stand_idle_break_1"),
    ("idle_break_3", "gasp_pistol_stand_idle_break_2"),
    ("idle_break_4", "gasp_pistol_stand_idle_break_3"),
    ("idle_break_5", "gasp_pistol_stand_idle_break_4"),
    ("idle_break_6", "gasp_pistol_stand_idle_break_5"),
    ("idle_break_7", "gasp_pistol_stand_idle_break_6"),
];
/// What a drill may have beside the `rifle_` ones of [`ACTS`]: the weapon
/// brought up into the hands.
const DRAWN: &str = "equip";
/// What there is only a weapon's own sequence of, which a drill without
/// one borrows the rifle's of.
const BORROWED: [&str; 6] = ["fire", "melee", "toss", "reload", "dryfire", "aim"];
/// What the bake plays from where the feet leave the ground or reach it,
/// by its name, and leaves whole in a pack.
const TRIMMED: [&str; 5] = ["jump", "land", "land_heavy", "land_roll", "land_stumble"];

impl Firearm {
    /// As an item's row names it.
    pub fn named(name: &str) -> Option<Self> {
        match name {
            "rifle" => Some(Firearm::Rifle),
            "pistol" => Some(Firearm::Pistol),
            _ => None,
        }
    }

    /// The name of the sequence its holder plays as `role`, if it has one.
    fn sequence(self, role: &str) -> Option<std::borrow::Cow<'static, str>> {
        match self {
            Firearm::Rifle if role == DRAWN => None,
            Firearm::Rifle => Some(format!("rifle_{role}").into()),
            Firearm::Pistol => SIDEARM
                .iter()
                .find(|(played_as, _)| *played_as == role)
                .map(|(_, name)| (*name).into()),
        }
    }
}
/// Metres a second by which a jog has wholly become a sprint.
const SPRINTS_AT: f32 = 7.0;
/// Metres a second by which a figure has fully left its idle for its walk.
const START: f32 = 0.8;
/// How fast a figure's body goes over between standing and moving, as a rate
/// of closing the gap: about a third of a second. Following speed alone, a
/// jog halted in under a tenth of a second of idle blend and snapped to it.
const SETTLE: f32 = 9.0;

pub struct ModelsPlugin;

/// Where the figures are posed, after whatever sets what they do.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct Posing;

impl Plugin for ModelsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Unmipped>()
            .init_resource::<Models>()
            .init_resource::<Loading>()
            .init_resource::<Fuller>()
            .add_systems(Startup, load)
            .add_systems(
                Update,
                (loaded, attach, rest, rise, animate, settle_weights, mipmap)
                    .chain()
                    .in_set(Posing),
            )
            .add_systems(
                Update,
                (cast, carry, (draw, stow, sling, lie_dropped).chain()),
            )
            .add_systems(
                PostUpdate,
                (aim, support, gauge)
                    .chain()
                    .after(AnimationSystems)
                    .in_set(crate::base::Phase::Bend),
            )
            .add_systems(PostUpdate, copy_pose.in_set(crate::base::Phase::Copy));
    }
}

/// Whether there is a model to draw: the MetaHuman is licensed and stays out
/// of the repo, so a fresh checkout has none until it is exported.
pub fn exported() -> bool {
    exported_as(default_cast())
}

/// Whether a character of this [`Cast`] name has been exported.
pub fn exported_as(cast: &str) -> bool {
    crate::assets_dir().join(character(cast)).is_file()
}

/// Every character in, by its [`Cast`] name.
#[derive(Resource, Default)]
pub struct Models(std::collections::HashMap<String, Model>);

struct Model {
    scene: Handle<WorldAsset>,
    graph: Handle<AnimationGraph>,
    idle: AnimationNodeIndex,
    /// The idle's cycle, short of the frames Unreal holds at its end.
    idle_cycle: Measure,
    walk: Gait,
    jog: Option<Gait>,
    /// A jump: leaving the ground, falling, and coming down, each played
    /// once but the fall, which loops. None until exported.
    jump: Option<Part>,
    fall: Option<Part>,
    land: Option<Part>,
    /// Getting up onto a prop, by `solid::Reach`: a step, a one- and a
    /// two-metre climb, each played once over the climb's own time. None until
    /// exported.
    climbs: [Option<Part>; 4],
    /// In deep water: stroking along, and treading water. None until
    /// exported, when a swimmer walks through the sea as it always did.
    swim: Option<Part>,
    tread: Option<Part>,
    /// What is played with a weapon up, by how it is held: see [`Firearm`].
    arms: [Drill; 2],
    /// Faster than a jog and lower than standing, without a weapon.
    bare: Stances,
    /// The crowd's own way of standing, walking and running, at its ease.
    relaxed: Option<[Part; 3]>,
    /// What a figure standing does now and then in place of standing still,
    /// each played once: for one with somewhere to be, for one at its ease
    /// (which also nods, shakes its head and beckons), and on its haunches.
    /// With a weapon held they are its drill's.
    breaks: [Vec<Part>; 3],
    /// Each of [`ACTS`] the model has.
    acts: std::collections::HashMap<&'static str, Part>,
    /// The hits taken from each side, front, back, left and right, lightest
    /// first.
    hits: [Vec<Part>; 4],
    /// Each of [`ABOVE`] again, for the body from the waist up alone: what
    /// the arms do while the legs are the gait's.
    above: std::collections::HashMap<&'static str, Part>,
    /// Each of [`KNOCKS`], the three of [`STUN`] if it has them all, and
    /// each of [`FALLS`] it has by name.
    knocks: [Option<Part>; 2],
    stun: Option<[Part; 3]>,
    falls: std::collections::HashMap<&'static str, Part>,
    /// The one for the body above the waist of each whole one that has it,
    /// the model's and its drills'.
    apart: std::collections::HashMap<AnimationNodeIndex, Part>,
    /// Every sequence in the file and its packs by its name, for the
    /// museum; and the pack each of the packs' came from.
    every: std::collections::BTreeMap<String, Part>,
    packed: std::collections::HashMap<String, String>,
    /// The pairs' sequences, by name.
    grips: std::collections::HashMap<String, Grip>,
    /// The packs' sequences nothing in play names, kept out of the graph until
    /// the museum asks: bevy weighs every bone of every figure against each
    /// node of its graph, playing or not.
    shelved: Vec<(String, Handle<AnimationClip>, Measure)>,
    /// Each [`Carriage`] it has any sequence of, by name.
    carried: std::collections::HashMap<String, Borne>,
}

impl Model {
    /// A sequence by name, the character's own or a pack's.
    fn part(&self, name: &str) -> Option<Part> {
        self.acts
            .get(name)
            .or_else(|| self.every.get(name))
            .copied()
    }

    /// What of a pack is played over the standing and the going.
    fn reels(&self) -> impl Iterator<Item = &Part> {
        (self.knocks.iter().flatten())
            .chain(self.stun.iter().flatten())
            .chain(self.falls.values())
    }
}

/// What a model plays with a weapon up, held one way.
#[derive(Clone, Default)]
struct Drill {
    /// Standing, walking and running with it, in place of the idle and the
    /// gaits. None until exported: its holder then goes as with empty hands.
    gaits: Option<[Part; 3]>,
    /// Off the ground with it: leaving, falling and coming down.
    air: [Option<Part>; 3],
    /// Faster than a jog and lower than standing with it.
    low: Stances,
    /// Going another way than it faces: the walk, the run and the crouched
    /// walk, each to the front right, the right, the back right, back, and
    /// round the left to the front left.
    ways: [[Option<Part>; 7]; 3],
    /// Its own of [`ACTS`], by the name of the bare-handed one (`rifle_fire`
    /// as `fire`), so none is looked up by a name made each frame.
    acts: std::collections::HashMap<&'static str, Part>,
    /// Those of them for the body above the waist that are not among the
    /// model's.
    above: Vec<Part>,
    /// What its holder does now and then in place of standing still.
    breaks: Vec<Part>,
}

impl Drill {
    fn nodes(&self) -> impl Iterator<Item = AnimationNodeIndex> + '_ {
        (self.gaits.into_iter().flatten())
            .chain(self.air.into_iter().flatten())
            .chain(self.low.sprint)
            .chain(self.low.crouch.into_iter().flatten())
            .chain(self.ways.into_iter().flatten().flatten())
            .chain(self.acts.values().copied())
            .chain(self.above.iter().copied())
            .chain(self.breaks.iter().copied())
            .map(|part| part.node)
    }

    /// A sequence baked in a pack is whole where the character's own is
    /// played from where the bake found the feet leave the ground or reach
    /// it: where `other` has the same take as the same role, cut as it is.
    fn trimmed_as(&mut self, other: &Drill) {
        let cut = |mine: &mut Part, theirs: Part| {
            let by = theirs.cycle.start - mine.cycle.start;
            if by > 0.0 && (mine.cycle.length - by - theirs.cycle.length).abs() < 0.1 {
                mine.cycle.start += by;
                mine.cycle.length -= by;
            }
        };
        for n in [0, 2] {
            if let (Some(mine), Some(theirs)) = (&mut self.air[n], other.air[n]) {
                cut(mine, theirs);
            }
        }
        for role in TRIMMED {
            if let (Some(mine), Some(theirs)) = (self.acts.get_mut(role), other.acts.get(role)) {
                cut(mine, *theirs);
            }
        }
    }

    /// What it has no sequence of its own for and `other` has, borrowed.
    fn borrowing(&mut self, other: &Drill) {
        for role in BORROWED {
            if let (false, Some(theirs)) = (self.acts.contains_key(role), other.acts.get(role)) {
                self.acts.insert(role, *theirs);
            }
        }
    }
}

fn held_as(arms: &[Drill; 2], wanted: Firearm) -> Firearm {
    match arms[wanted as usize].gaits {
        Some(_) => wanted,
        None => Firearm::Rifle,
    }
}

/// On a figure posed by real time rather than the world's clock, which the
/// museum stops.
#[derive(Component)]
pub struct OwnClock;

/// On a figure in the museum: the sequence it plays alone, held at `at`
/// seconds in, carried as far as its fall carries it when `carried`.
#[derive(Component, Clone, Debug, Default)]
pub struct Exhibit {
    pub sequence: String,
    pub at: f32,
    pub carried: bool,
    /// The sequence it is crossing over from: its name, held where, and how
    /// much of the body it still has.
    pub from: Option<(String, f32, f32)>,
}

/// What the museum shows of a sequence: what the bake measured of it.
#[derive(Clone, Debug)]
pub struct Shelf {
    pub name: String,
    pub length: f32,
    pub speed: f32,
    /// Metres on the ground its fall carries the body, if it is a death.
    pub carried: Option<Vec2>,
    /// Degrees the body lies at its start and its end, if it lies.
    pub heading: Option<[f32; 2]>,
    /// Least and most the left hand is on a weapon through it.
    pub held: (f32, f32),
    /// Degrees it turns the weapon from where it aims.
    pub swung: f32,
    /// The pack it came in, if not the character's own file.
    pub pack: Option<String>,
}

/// Where one of a pair's sequences has its figure: on the pair's ground from
/// its origin, as the model faces it, and radians turned from the origin's
/// facing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Carried {
    pub at: Vec2,
    pub turn: f32,
}

/// Of one of a pair's sequences: seconds long, seconds in that the body is
/// down if it falls, and whether it ends down.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Gripping {
    pub length: f32,
    pub lands: f32,
    pub falls: bool,
}

/// Metres over the ground a pelvis is under at the end of one of a pair's
/// sequences that ends down.
const ENDS_DOWN: f32 = 0.65;

impl Models {
    /// One of a pair's sequences, if the character has it.
    pub fn gripping(&self, cast: &str, name: &str) -> Option<Gripping> {
        let model = self.0.get(cast)?;
        let grip = model.grips.get(name)?;
        let cycle = model.every.get(name)?.cycle;
        Some(Gripping {
            length: cycle.length,
            lands: grip.lands,
            falls: cycle.high.is_some_and(|[_, end]| end < ENDS_DOWN),
        })
    }

    /// Where one of a pair's sequences has carried its figure `into` seconds in.
    pub fn carried(&self, cast: &str, name: &str, into: f32) -> Option<Carried> {
        let model = self.0.get(cast)?;
        let length = model.every.get(name)?.cycle.length;
        let (at, turn) = model.grips.get(name)?.at(into, length);
        Some(Carried { at, turn })
    }

    /// A character's shelved sequences put into its graph, for the museum.
    pub fn unshelve(&mut self, cast: &str, graphs: &mut Assets<AnimationGraph>) {
        let Some(model) = self.0.get_mut(cast).filter(|m| !m.shelved.is_empty()) else {
            return;
        };
        let Some(mut graph) = graphs.get_mut(&model.graph) else {
            return;
        };
        let root = graph.root;
        for (name, clip, cycle) in model.shelved.drain(..) {
            let node = graph.add_clip(clip, 1.0, root);
            model.every.insert(name, Part { node, cycle });
        }
    }

    /// How a character holds a weapon made to be held as `wanted`: so, if
    /// it has the sequences to, and as a rifle if not.
    pub fn held_as(&self, cast: &str, wanted: Firearm) -> Firearm {
        match self.0.get(cast) {
            Some(model) => held_as(&model.arms, wanted),
            None => Firearm::Rifle,
        }
    }

    /// Every sequence a character has, once it is in.
    pub fn shelves(&self, cast: &str) -> Option<Vec<Shelf>> {
        let model = self.0.get(cast)?;
        Some(
            model
                .every
                .iter()
                .map(|(name, part)| {
                    let m = part.cycle;
                    let end = m.drift.map(|_| m.drifted(m.length));
                    let held = m
                        .support
                        .iter()
                        .fold((f32::MAX, f32::MIN), |(lo, hi), &v| (lo.min(v), hi.max(v)));
                    Shelf {
                        name: name.clone(),
                        length: m.length,
                        speed: m.speed,
                        carried: end.map(|end| Vec2::new(end.x, end.z)),
                        heading: m.heading,
                        held,
                        swung: m.swung,
                        pack: model.packed.get(name).cloned(),
                    }
                })
                .collect(),
        )
    }
}

/// Which of the breaks a figure takes: the last are its drill's, not among
/// `Model::breaks`.
const WITH_PURPOSE: usize = 0;
const AT_EASE: usize = 1;
const ON_ITS_HAUNCHES: usize = 2;
const UNDER_ARMS: usize = 3;
/// Seconds a figure stands before it takes a break, at least and at most,
/// and seconds a break comes in and goes out over.
const BEFORE_A_BREAK: (f32, f32) = (7.0, 22.0);
const INTO_A_BREAK: f32 = 0.4;

/// How much of each of eight ways of going a figure stepping `to_right`
/// radians off the way it faces plays: ahead, then round by the right an
/// eighth of a turn each, the two nearest sharing it.
fn spread(to_right: f32) -> [f32; 8] {
    let eighth = std::f32::consts::FRAC_PI_4;
    std::array::from_fn(|way| {
        let off = to_right - way as f32 * eighth;
        (1.0 - off.sin().atan2(off.cos()).abs() / eighth).max(0.0)
    })
}

/// A sequence of going ahead and its seven others, each with its share of
/// `weight` and where through it is: a way with no sequence of its own
/// gives its share to the ways either side of it that have one, and with
/// neither to going ahead.
fn fanned(
    ahead: Part,
    others: [Option<Part>; 7],
    weight: f32,
    through: f32,
    shares: [f32; 8],
) -> Vec<(Part, f32, f32)> {
    let has = |way: usize| way.is_multiple_of(8) || others[way % 8 - 1].is_some();
    let mut given = shares;
    for way in (1..8).filter(|way| !has(*way)) {
        let beside = [way - 1, way + 1].map(|at| has(at).then_some(at % 8));
        let among = beside.iter().flatten().count().max(1) as f32;
        for at in beside.into_iter().flatten() {
            given[at] += shares[way] / among;
        }
        if beside == [None, None] {
            given[0] += shares[way];
        }
    }
    let mut found = Vec::with_capacity(8);
    for (part, share) in others.into_iter().zip(&given[1..]) {
        if let Some(part) = part {
            found.push((part, weight * share, through * part.cycle.length));
        }
    }
    found.push((ahead, weight * given[0], through * ahead.cycle.length));
    found
}

/// Ways of going on the ground beside the idle and the gaits, each None
/// until exported: a sprint, and a crouch standing and moving.
#[derive(Clone, Copy, Default)]
struct Stances {
    sprint: Option<Part>,
    crouch: Option<[Part; 2]>,
}

/// A sequence played by time rather than by stride: its node and its cycle.
#[derive(Clone, Copy)]
struct Part {
    node: AnimationNodeIndex,
    cycle: Measure,
}

/// A sequence a figure moves to: its node in the graph, its length, and the
/// metres a second it covers as authored, from `character.json`.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Gait {
    node: AnimationNodeIndex,
    start: f32,
    length: f32,
    speed: f32,
}

impl Gait {
    /// Metres covered in one play through.
    fn reach(&self) -> f32 {
        self.speed * self.length
    }
}

#[derive(serde::Deserialize, Default)]
struct Measures {
    sequences: std::collections::HashMap<String, Measure>,
}

#[derive(serde::Deserialize, Clone, Copy)]
struct Measure {
    speed: f32,
    /// Seconds into the clip its first key falls: Unreal's start at frame 1.
    #[serde(default)]
    start: f32,
    length: f32,
    /// Of a sequence that holds a weapon: how far the left hand is on it,
    /// nought to one at even steps through the sequence, as the bake found
    /// it in the mannequin's own.
    #[serde(default = "held_throughout")]
    support: [f32; 16],
    /// Of the same, stepping aside or back: degrees it turns the weapon to
    /// the left of where its gait carries it going ahead.
    #[serde(default, rename = "turned")]
    swung: f32,
    /// Of a death: where its fall carried the pelvis, which the bake took
    /// out of it, at even steps, in metres on Blender's ground.
    #[serde(default)]
    drift: Option<[[f32; 2]; 16]>,
    /// Of a death or a getting up: degrees counter-clockwise from Blender's
    /// +X that the body lies, from pelvis to neck, at its start and its end.
    #[serde(default)]
    heading: Option<[f32; 2]>,
    /// Of the same: how far the chest faces up, one to minus one, at its
    /// start and its end.
    #[serde(default)]
    faced: Option<[f32; 2]>,
    /// Of a getting up: seconds in that the body stirs and that it is stood.
    #[serde(default)]
    rises: Option<[f32; 2]>,
    /// Of one of a pair: metres the pelvis is over the ground at its start
    /// and its end.
    #[serde(default)]
    high: Option<[f32; 2]>,
}

/// Of one of a pair, from the bake: what carries its figure at each frame,
/// Blender's metres on the ground and degrees about up from the pair's
/// origin, and the pelvis's height.
#[derive(serde::Deserialize, Default)]
struct Carriers {
    sequences: std::collections::HashMap<String, Carrying>,
}

#[derive(serde::Deserialize, Default)]
struct Carrying {
    #[serde(default)]
    carrier: Vec<[f32; 4]>,
}

/// One of a pair's sequences: where it carries its figure through it, and
/// seconds in that the body comes down, when it falls.
struct Grip {
    path: Vec<[f32; 4]>,
    lands: f32,
}

/// Metres over the ground a pelvis falling free is down at: a pair's
/// sequence goes on into the floor where the sample's own ragdoll took over.
const COMES_DOWN: f32 = 0.3;

impl Grip {
    fn of(path: Vec<[f32; 4]>, length: f32) -> Self {
        let last = path.len().saturating_sub(1).max(1) as f32;
        let lands = path
            .iter()
            .position(|at| at[3] < COMES_DOWN)
            .map_or(length, |n| n as f32 / last * length);
        Self { path, lands }
    }

    /// Where it has carried its figure `into` seconds through one `length`
    /// long, on the model's own ground, and radians turned.
    fn at(&self, into: f32, length: f32) -> (Vec2, f32) {
        let Some(last) = self.path.len().checked_sub(1) else {
            return (Vec2::ZERO, 0.0);
        };
        let along = (into / length.max(0.01)).clamp(0.0, 1.0) * last as f32;
        let (low, high) = (along.floor() as usize, (along.ceil() as usize).min(last));
        let [a, b] = [self.path[low], self.path[high]];
        let [x, y, turn] = [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * along.fract());
        (Vec2::new(x, -y), turn.to_radians())
    }
}

fn held_throughout() -> [f32; 16] {
    [1.0; 16]
}

impl Measure {
    /// How far the left hand is on the weapon `into` seconds through.
    fn supported(&self, into: f32) -> f32 {
        let at = (into / self.length.max(0.01)).clamp(0.0, 1.0) * 15.0;
        let (low, high) = (at.floor() as usize, (at.ceil() as usize).min(15));
        self.support[low] + (self.support[high] - self.support[low]) * at.fract()
    }

    /// Where a death's fall has carried the body `into` seconds through, on
    /// the model's own ground: Blender's (x, y) is glTF's (x, -z).
    fn drifted(&self, into: f32) -> Vec3 {
        let Some(drift) = self.drift else {
            return Vec3::ZERO;
        };
        let at = (into / self.length.max(0.01)).clamp(0.0, 1.0) * 15.0;
        let (low, high) = (at.floor() as usize, (at.ceil() as usize).min(15));
        let [x, y] = [0, 1].map(|i| drift[low][i] + (drift[high][i] - drift[low][i]) * at.fract());
        Vec3::new(x, 0.0, -y)
    }

    /// Of a getting up: seconds in it is played from, and seconds from there
    /// to stood.
    fn rising(&self) -> (f32, f32) {
        let [stirs, stood] = self.rises.unwrap_or([0.6, 2.2]);
        let from = (stirs - BEFORE_STIRRING).max(0.0);
        (from, (stood - from).min(GETS_UP))
    }
}

/// `now` eased toward `wanted` at [`SETTLE`], and set on it once within a
/// thousandth: bevy skips a clip only at a weight of exactly nought.
fn settled(now: f32, wanted: f32, dt: f32) -> f32 {
    let next = now + (wanted - now) * (1.0 - (-SETTLE * dt).exp());
    if (wanted - next).abs() < 1e-3 {
        wanted
    } else {
        next
    }
}

/// How much of each sequence a figure moving at `speed` plays, and how far
/// through one play its stride is: idle gives way to moving by `moving`, the
/// walk to the jog between their speeds, and walk and jog share one phase,
/// advanced by distance, so their feet fall together while they blend.
fn gaits(walk: Gait, jog: Option<Gait>, speed: f32, moving: f32) -> (f32, f32, f32, f32) {
    let (running, reach) = match jog {
        Some(jog) if jog.speed > walk.speed => {
            let t = ((speed - walk.speed) / (jog.speed - walk.speed)).clamp(0.0, 1.0);
            (t, walk.reach() + (jog.reach() - walk.reach()) * t)
        }
        _ => (0.0, walk.reach()),
    };
    (
        1.0 - moving,
        moving * (1.0 - running),
        moving * running,
        reach,
    )
}

/// On a figure: the model standing in for its card, and once the model is in,
/// what plays it and which face joints follow which body joints.
#[derive(Component)]
pub(crate) struct Worn {
    /// Which character it is drawn as, and that character's drawing.
    pub(crate) cast: String,
    pub(crate) model: Entity,
    player: Option<Entity>,
    /// Through one play of the moving sequences, nought to one.
    stride: f32,
    /// Seconds into the idle.
    resting: f32,
    /// How far from standing into moving the body has gone, nought to one,
    /// eased toward what the figure's speed asks at [`SETTLE`].
    moving: f32,
    started: bool,
    /// Too far from the eye to be posed.
    asleep: bool,
    /// How far from the gaits into swimming the body has gone, nought to one.
    wet: f32,
    /// How far from empty hands into holding its weapon the body has gone,
    /// and through one play of the sequences that move with it.
    armed: f32,
    armed_stride: f32,
    /// How the weapon it last had up is held, whether that drill's
    /// sequences are started, whether it is up, and seconds since it came.
    firearm: Firearm,
    drilled: bool,
    up: bool,
    drew: f32,
    /// How far the sequences playing have the left hand on the weapon, and
    /// radians they turn the weapon to the left of where it aims.
    support: f32,
    swung: f32,
    /// Seconds until it next takes a break from standing, and the break it
    /// is taking: which of its kind, and seconds into it.
    calm: f32,
    fidget: Option<(usize, usize, f32)>,
    /// The way it last faced, and the step its feet are taking to turn on
    /// the spot: to the left or not, and seconds into it.
    faced: f32,
    turn: Option<(bool, f32)>,
    /// Whether it was last on its haunches, and its going down onto them or
    /// up off them: which, and seconds into it.
    was_low: bool,
    shift: Option<(bool, f32)>,
    /// How far into a slide the body has gone, and how far sat down.
    slid: f32,
    seat: f32,
    /// How far the body has gone into standing with its weapon up to the eye,
    /// and how far it has the weapon up with nothing else for the arms to do.
    sighted: f32,
    steady: f32,
    /// How far down into a crouch the body has gone, and through one play
    /// of the crouched walk and of the sprint.
    low: f32,
    creep: f32,
    dash: f32,
    /// Through one stroke, nought to one, and seconds into treading water.
    stroke: f32,
    treading: f32,
    /// Down, the death it fell by; and radians the body is turned from the
    /// figure's facing while it gets up, to lie as the fall left it.
    fell: Option<&'static str>,
    rose: Option<&'static str>,
    /// A getting up cut short by another fall: which, held where, how much
    /// of the body it had, and seconds since, while it fades under the fall.
    letting_go: Option<(&'static str, f32, f32, f32)>,
    turned_up: f32,
    risen: bool,
    /// Down by a pair's sequence rather than a death, which is landed from
    /// into its getting up.
    thrown: bool,
    /// Last shown in the museum, whose sequences are to be let go.
    exhibited: bool,
    /// Sequences played last frame that are not among [`ACTS`], to be let
    /// go of as those are.
    loose: Vec<AnimationNodeIndex>,
    /// The [`Carriage`] whose sequences it has been set playing.
    carriage: Option<String>,
}

impl Worn {
    /// As it was first worn, standing empty-handed at the start of its
    /// strides and with no break due, so a flow in the museum plays the same
    /// from the same start.
    pub(crate) fn rewind(&mut self) {
        (self.stride, self.armed_stride, self.creep, self.dash) = (0.0, 0.0, 0.0, 0.0);
        (self.moving, self.armed, self.low) = (0.0, 0.0, 0.0);
        (self.sighted, self.steady) = (0.0, 0.0);
        (self.was_low, self.shift) = (false, None);
        self.resting = 0.0;
        self.calm = BEFORE_A_BREAK.1;
    }
}

/// A part of a model and the glTF material it was given, by name.
type Painted = (
    &'static MeshMaterial3d<StandardMaterial>,
    &'static GltfMaterialName,
);

/// On a drawn part of a model: the figure it is part of, and whether it is
/// hair.
#[derive(Component)]
struct PartOf {
    figure: Entity,
    hair: bool,
    /// Of hair: which thinning of it this is, the whole or one of the
    /// thinner copies `bake/hair_lods.py` leaves beside it.
    thin: Thin,
    /// Whether the model has those copies: one exported before them wears
    /// its whole hair at any distance, where it would otherwise go bald.
    thinned: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Thin {
    Whole,
    Third,
    Fifth,
}

impl Thin {
    fn of(mesh: &str) -> Self {
        match mesh.rsplit_once(".thin") {
            Some((_, "3")) => Thin::Third,
            Some((_, "5")) => Thin::Fifth,
            _ => Thin::Whole,
        }
    }

    /// The alpha a strand is cut out at. Fewer cards are each cut fuller,
    /// or thinned hair is as much paler as it is thinner: a fifth of the
    /// cards at the whole's cut turned a dark head fair.
    fn cut(self) -> f32 {
        match self {
            Thin::Whole => 0.5,
            Thin::Third => 0.3,
            Thin::Fifth => 0.2,
        }
    }

    /// Whether hair of this thinning is what a figure `away` metres from
    /// the eye wears. One `shown` already is kept a metre past its band, so
    /// a figure standing on the line does not flicker between two.
    fn worn(self, away: f32, shown: bool) -> bool {
        let slack = if shown { 1.0 } else { 0.0 };
        let (from, to) = match self {
            Thin::Whole => (0.0, HAIR_WHOLE),
            Thin::Third => (HAIR_WHOLE, HAIR_THIRD),
            Thin::Fifth => (HAIR_THIRD, f32::INFINITY),
        };
        away >= from - slack && away < to + slack
    }
}

/// A hair material cut fuller for a thinning, made once for all who wear it.
#[derive(Resource, Default)]
struct Fuller(
    std::collections::HashMap<(AssetId<StandardMaterial>, Thin), Handle<StandardMaterial>>,
);

/// Metres from the eye a figure wears all its hair's cards to, and a third
/// of them to; past that, a fifth. The whole reaches past where the eye
/// starts from its own figure.
const HAIR_WHOLE: f32 = 14.0;
const HAIR_THIRD: f32 = 45.0;

/// Metres from the eye within which a figure's hair casts shadows; its body
/// casts at any distance, so no one stands ungrounded. Hair is three fifths of a figure's triangles and cut out by its
/// alpha, and the light draws every caster again for each cascade it stands
/// in: forty figures' hair was most of what the shadows cost, to shade faces
/// too far off to see it on.
const HAIR_SHADOWS: f32 = 7.0;
/// Seconds between looks at who is near enough.
const CAST_EVERY: f32 = 0.2;

/// Whether a part `away` metres from the eye casts a shadow.
fn casts(away: f32, hair: bool, followed: bool) -> bool {
    followed || !hair || away < HAIR_SHADOWS
}

/// What of a figure says whether it casts: where it is, and whether the eye
/// follows it.
type Shaded<'a> = (&'a GlobalTransform, Has<crate::actors::camera::Followed>);

type Casting<'a> = (
    Entity,
    &'a PartOf,
    &'a mut Visibility,
    Has<bevy::light::NotShadowCaster>,
);

fn cast(
    time: Res<Time>,
    mut commands: Commands,
    mut since: Local<f32>,
    eye: Query<&GlobalTransform, With<crate::actors::camera::Eye>>,
    figures: Query<Shaded, With<Figure>>,
    mut parts: Query<Casting, (Without<Covered>, Without<crate::actors::sight::Faint>)>,
) {
    *since += time.delta_secs();
    if *since < CAST_EVERY {
        return;
    }
    *since = 0.0;
    let Ok(eye) = eye.single() else {
        return;
    };
    for (part, of, mut visibility, dark) in &mut parts {
        let Ok((at, followed)) = figures.get(of.figure) else {
            continue;
        };
        let away = at.translation().distance(eye.translation());
        if of.hair && of.thinned {
            let shown = *visibility != Visibility::Hidden;
            let worn = of.thin.worn(away, shown);
            if worn != shown {
                *visibility = match worn {
                    true => Visibility::Inherited,
                    false => Visibility::Hidden,
                };
            }
        }
        match (casts(away, of.hair, followed), dark) {
            (true, true) => {
                commands
                    .entity(part)
                    .try_remove::<bevy::light::NotShadowCaster>();
            }
            (false, false) => {
                commands
                    .entity(part)
                    .try_insert(bevy::light::NotShadowCaster);
            }
            _ => {}
        }
    }
}

/// On a model: its face joints, each with the body joint it copies.
#[derive(Component, Default)]
struct Pairs(Vec<(Entity, Entity)>);

/// On a model: its body's skeleton by name, which gear is hung on.
#[derive(Component, Default)]
pub(crate) struct Joints(pub(crate) std::collections::HashMap<String, Entity>);

/// On a part of the model gear covers (hair under a helmet): not drawn,
/// whatever the distance would have it wear. See `gear`.
#[derive(Component)]
pub(crate) struct Covered;

/// What turns the exported model, which faces its own forward, to bevy's:
/// unturned, a figure facing the camera showed its back.
pub const FACING: f32 = std::f32::consts::PI;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::actors::people::{LANDING, SUBMERGED};

    fn gait(node: u32, speed: f32, length: f32) -> Gait {
        Gait {
            node: AnimationNodeIndex::new(node as usize),
            start: 0.0,
            length,
            speed,
        }
    }

    fn measure(start: f32, length: f32) -> Measure {
        Measure {
            speed: 0.0,
            start,
            length,
            support: [0.0; 16],
            swung: 0.0,
            drift: None,
            heading: None,
            faced: None,
            rises: None,
            high: None,
        }
    }

    /// Every sequence of `names` as a part, its node its place among them.
    fn found(names: &[String]) -> impl Fn(&str) -> Option<Part> + '_ {
        |name| {
            let at = names.iter().position(|known| known == name)?;
            Some(Part {
                node: AnimationNodeIndex::new(at),
                cycle: measure(0.0, 1.0),
            })
        }
    }

    /// The sequences the two sidearm packs are baked from.
    fn packed() -> Vec<String> {
        [
            include_str!("../../../../bake/anim_packs/pistol.txt"),
            include_str!("../../../../bake/anim_packs/pistol_moves.txt"),
        ]
        .iter()
        .flat_map(|list| list.lines())
        .filter(|line| !line.starts_with('#'))
        .filter_map(|line| Some(line.split_once('=')?.0.to_owned()))
        .collect()
    }

    /// The character's own, as its file names the rifle's.
    fn own() -> Vec<String> {
        let ways = WAYS.iter().flat_map(|gait| {
            ["fr", "r", "br", "b", "bl", "l", "fl"].map(|way| format!("rifle_{gait}_{way}"))
        });
        ["idle", "walk", "jog", "jump", "fall", "land", "sprint"]
            .iter()
            .chain(&["crouch_idle", "crouch_walk", "idle_break_1"])
            .map(|role| format!("rifle_{role}"))
            .chain(ways)
            .chain(ACTS.map(str::to_owned))
            .collect()
    }

    #[test]
    fn every_sidearm_sequence_is_in_its_packs() {
        let packed = packed();
        for (role, name) in SIDEARM {
            assert!(packed.iter().any(|known| known == name), "{role}: {name}");
        }
    }

    #[test]
    fn a_sidearm_plays_its_own_sequence_for_each_state() {
        let packed = packed();
        let drill = load::drilled(Firearm::Pistol, &found(&packed));
        let named = |part: Part| packed[part.node.index()].as_str();
        let [idle, walk, jog] = drill.gaits.expect("stood, walked and run with");
        assert_eq!(named(idle), "lyra_pistol_idle_hipfire");
        assert_eq!(named(walk), "lyra_pistol_walk_f");
        assert_eq!(named(jog), "lyra_pistol_jog_f");
        // Lyra's fall holds the hips well off the sample's jump and
        // landing: the fall is the empty-handed one.
        assert_eq!(
            drill.air.map(|part| part.map(named)),
            [
                Some("gasp_pistol_jump_start_stand"),
                None,
                Some("gasp_pistol_jump_land_stand_light")
            ]
        );
        let [still, creeping] = drill.low.crouch.expect("crouched with");
        assert_eq!(named(still), "lyra_pistol_crouch_idle");
        assert_eq!(named(creeping), "lyra_pistol_crouch_walk_f");
        for (gait, ways) in WAYS.iter().zip(drill.ways) {
            let gait = gait.trim_end_matches("_walk");
            let had: Vec<_> = ways.iter().map(|way| way.map(named)).collect();
            let of = |way: &str| match *gait == *"crouch" {
                true => format!("lyra_pistol_crouch_walk_{way}"),
                false => format!("lyra_pistol_{gait}_{way}"),
            };
            let (r, b, l) = (of("r"), of("b"), of("l"));
            let wanted = [None, Some(&*r), None, Some(&*b), None, Some(&*l), None];
            assert_eq!(had, wanted, "{gait}");
        }
        for (role, name) in [
            ("fire", "lyra_pistol_fire"),
            ("aim", "lyra_pistol_idle_ads"),
            ("reload", "lyra_pistol_reload"),
            ("dryfire", "lyra_pistol_dry_fire"),
            ("melee", "lyra_pistol_melee"),
            ("equip", "lyra_pistol_equip"),
            ("crouch_down", "lyra_pistol_crouch_entry"),
            ("crouch_up", "lyra_pistol_crouch_exit"),
            ("land_heavy", "gasp_pistol_jump_land_stand_heavy"),
            ("land_roll", "gasp_pistol_jump_land_roll"),
            ("land_stumble", "gasp_pistol_jump_land_stumble"),
        ] {
            assert_eq!(drill.acts.get(role).map(|part| named(*part)), Some(name));
        }
        assert_eq!(drill.breaks.len(), 7);
        assert_eq!(named(drill.breaks[0]), "lyra_pistol_idle_break_scan");
        // None of its own: the jog carries on past its pace, the feet turn
        // as with empty hands, and the hits and deaths are the model's.
        assert!(drill.low.sprint.is_none());
        for role in ["turn_l", "turn_r", "toss", "hit", "death"] {
            assert!(!drill.acts.contains_key(role), "{role}");
        }
    }

    #[test]
    fn the_rifle_plays_what_the_file_names_for_it() {
        let own = own();
        let drill = load::drilled(Firearm::Rifle, &found(&own));
        let named = |part: Part| own[part.node.index()].as_str();
        assert_eq!(
            drill.gaits.map(|gaits| gaits.map(named)),
            Some(["rifle_idle", "rifle_walk", "rifle_jog"])
        );
        assert_eq!(drill.low.sprint.map(named), Some("rifle_sprint"));
        assert_eq!(drill.ways[1][3].map(named), Some("rifle_jog_b"));
        assert_eq!(
            drill.acts.get("fire").map(|p| named(*p)),
            Some("rifle_fire")
        );
        assert_eq!(
            drill.acts.get("turn_l").map(|p| named(*p)),
            Some("rifle_turn_l")
        );
        assert!(!drill.acts.contains_key(DRAWN));
        assert_eq!(drill.breaks.len(), 1);
    }

    #[test]
    fn without_its_packs_a_sidearm_is_held_as_a_rifle() {
        let own = own();
        let arms = [
            load::drilled(Firearm::Rifle, &found(&own)),
            load::drilled(Firearm::Pistol, &found(&own)),
        ];
        assert!(arms[1].gaits.is_none() && arms[1].acts.is_empty());
        assert_eq!(arms[1].nodes().count(), 0);
        assert_eq!(held_as(&arms, Firearm::Pistol), Firearm::Rifle);
        assert_eq!(held_as(&arms, Firearm::Rifle), Firearm::Rifle);
        let all: Vec<String> = own.into_iter().chain(packed()).collect();
        let arms = [
            load::drilled(Firearm::Rifle, &found(&all)),
            load::drilled(Firearm::Pistol, &found(&all)),
        ];
        assert_eq!(held_as(&arms, Firearm::Pistol), Firearm::Pistol);
    }

    #[test]
    fn a_sidearm_borrows_the_toss_it_has_none_of() {
        let all: Vec<String> = own().into_iter().chain(packed()).collect();
        let rifle = load::drilled(Firearm::Rifle, &found(&all));
        let mut sidearm = load::drilled(Firearm::Pistol, &found(&all));
        sidearm.borrowing(&rifle);
        let named = |part: &Part| all[part.node.index()].as_str();
        assert_eq!(sidearm.acts.get("toss").map(named), Some("rifle_toss"));
        assert_eq!(
            sidearm.acts.get("fire").map(named),
            Some("lyra_pistol_fire")
        );
    }

    #[test]
    fn a_landing_from_a_pack_is_cut_where_the_rifles_is() {
        let part = |start, length| Part {
            node: AnimationNodeIndex::new(0),
            cycle: measure(start, length),
        };
        let mut rifle = Drill {
            air: [Some(part(0.4333, 2.0667)), None, Some(part(0.5, 2.2666))],
            ..default()
        };
        rifle.acts.insert("land_roll", part(1.0, 2.3666));
        rifle.acts.insert("land_heavy", part(1.0, 2.7666));
        let mut sidearm = Drill {
            air: [Some(part(0.0333, 2.5)), None, Some(part(0.0333, 2.7667))],
            ..default()
        };
        sidearm.acts.insert("land_roll", part(0.0333, 3.3667));
        // Another take, of another length: left whole.
        sidearm.acts.insert("land_heavy", part(0.0333, 1.2));
        sidearm.trimmed_as(&rifle);
        let cycle = |part: Option<&Part>| part.map(|p| (p.cycle.start, p.cycle.length)).unwrap();
        let near = |(start, length): (f32, f32), wanted: (f32, f32)| {
            assert!((start - wanted.0).abs() < 1e-3 && (length - wanted.1).abs() < 0.1);
        };
        near(cycle(sidearm.air[0].as_ref()), (0.4333, 2.1));
        near(cycle(sidearm.air[2].as_ref()), (0.5, 2.3));
        near(cycle(sidearm.acts.get("land_roll")), (1.0, 2.4));
        assert_eq!(cycle(sidearm.acts.get("land_heavy")), (0.0333, 1.2));
    }

    #[test]
    fn a_way_with_no_sequence_is_shared_by_the_ways_beside_it() {
        let part = |node| Part {
            node: AnimationNodeIndex::new(node),
            cycle: measure(0.0, 1.0),
        };
        let weight = |plays: &[(Part, f32, f32)], node: usize| -> f32 {
            (plays.iter())
                .filter(|(part, ..)| part.node.index() == node)
                .map(|(_, weight, _)| *weight)
                .sum()
        };
        let sides = [
            None,
            Some(part(2)),
            None,
            Some(part(4)),
            None,
            Some(part(6)),
            None,
        ];
        let eighth = std::f32::consts::FRAC_PI_4;
        // To the back right: half the right's, half the back's.
        let plays = fanned(part(0), sides, 1.0, 0.0, spread(3.0 * eighth));
        assert!((weight(&plays, 2) - 0.5).abs() < 1e-5 && (weight(&plays, 4) - 0.5).abs() < 1e-5);
        assert_eq!(weight(&plays, 0), 0.0);
        // To the front left: half ahead's, half the left's.
        let plays = fanned(part(0), sides, 1.0, 0.0, spread(-eighth));
        assert!((weight(&plays, 0) - 0.5).abs() < 1e-5 && (weight(&plays, 6) - 0.5).abs() < 1e-5);
        // With none but ahead, ahead has it all, whichever way.
        let plays = fanned(part(0), [None; 7], 1.0, 0.0, spread(4.0 * eighth));
        assert!((weight(&plays, 0) - 1.0).abs() < 1e-5);
        for way in 0..8 {
            let plays = fanned(part(0), sides, 1.0, 0.0, spread(way as f32 * eighth + 0.2));
            let whole: f32 = plays.iter().map(|(_, weight, _)| weight).sum();
            assert!((whole - 1.0).abs() < 1e-5, "{way}: {whole}");
        }
    }

    #[test]
    fn a_figure_wears_one_thinning_of_its_hair_by_how_far_off_it_is() {
        assert_eq!(Thin::of("Hair_Cards_LOD1"), Thin::Whole);
        assert_eq!(Thin::of("Hair_Cards_LOD1.thin3"), Thin::Third);
        assert_eq!(Thin::of("Hair_Cards_LOD1.thin5"), Thin::Fifth);
        for away in [0.0, 5.0, 13.9, 14.0, 20.0, 44.9, 45.0, 90.0] {
            let worn = [Thin::Whole, Thin::Third, Thin::Fifth]
                .iter()
                .filter(|thin| thin.worn(away, false))
                .count();
            assert_eq!(worn, 1, "at {away} m");
        }
        assert!(Thin::Whole.worn(14.5, true) && !Thin::Whole.worn(14.5, false));
    }

    #[test]
    fn far_hair_casts_no_shadow_and_the_players_always_does() {
        assert!(casts(3.0, true, false));
        assert!(!casts(12.0, true, false));
        assert!(casts(12.0, false, false));
        assert!(casts(200.0, false, false));
        assert!(casts(60.0, true, true));
    }

    #[test]
    fn an_ease_arrives() {
        let mut moving = 1.0;
        for _ in 0..120 {
            moving = settled(moving, 0.0, 1.0 / 60.0);
        }
        assert_eq!(moving, 0.0);
        let part = settled(0.0, 1.0, 1.0 / 60.0);
        assert!(part > 0.0 && part < 1.0);
    }

    #[test]
    fn gaits_blend_by_speed() {
        let (walk, jog) = (gait(1, 2.8, 1.5), Some(gait(2, 5.6, 1.8)));
        let (idle, w, j, _) = gaits(walk, jog, 0.0, 0.0);
        assert_eq!((idle, w, j), (1.0, 0.0, 0.0));
        let (idle, w, j, reach) = gaits(walk, jog, 2.8, 1.0);
        assert_eq!((idle, w, j), (0.0, 1.0, 0.0));
        assert!(
            (reach - 2.8 * 1.5).abs() < 1e-4,
            "at the walk's speed the stride is the walk's"
        );
        let (_, w, j, _) = gaits(walk, jog, 4.2, 1.0);
        assert!((w - 0.5).abs() < 1e-4 && (j - 0.5).abs() < 1e-4);
        let (_, w, j, reach) = gaits(walk, jog, 9.0, 1.0);
        assert_eq!((w, j), (0.0, 1.0));
        assert!((reach - 5.6 * 1.8).abs() < 1e-4);
    }

    #[test]
    fn without_a_jog_the_walk_carries_on() {
        let (_, w, j, _) = gaits(gait(1, 2.8, 1.5), None, 6.0, 1.0);
        assert_eq!((w, j), (1.0, 0.0));
    }
    use bevy::asset::RenderAssetUsages;
    use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

    #[test]
    fn a_mip_chain_halves_to_one_texel_and_averages() {
        let mut data = Vec::new();
        for y in 0..4u8 {
            for _ in 0..4 {
                data.extend_from_slice(&[y * 60, 0, 0, 255]);
            }
        }
        let mut image = Image::new(
            Extent3d {
                width: 4,
                height: 4,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            data,
            TextureFormat::Rgba8Unorm,
            RenderAssetUsages::RENDER_WORLD,
        );
        assert!(mipmapped(&mut image));
        assert_eq!(image.texture_descriptor.mip_level_count, 3);
        let data = image.data.as_ref().unwrap();
        assert_eq!(data.len(), (16 + 4 + 1) * 4);
        assert_eq!(data[64], 30, "rows 0 and 60 average to 30");
        assert_eq!(data[80], 90, "the last level averages everything");
        assert!(!mipmapped(&mut image), "an image with mips is left alone");
    }

    #[test]
    fn on_the_ground_the_gaits_have_it_all() {
        assert_eq!(
            in_the_air(None, None, 0.5, true, true, 0.0, LANDING),
            Air::default()
        );
    }

    #[test]
    fn a_jump_comes_on_over_a_tenth_of_a_second() {
        let start = in_the_air(Some(0.0), None, 0.5, true, true, 0.0, LANDING);
        assert_eq!(start.jump.0, 0.0);
        let up = in_the_air(Some(INTO_THE_AIR), None, 0.5, true, true, 0.0, LANDING);
        assert!((up.jump.0 - 1.0).abs() < 1e-6, "{up:?}");
    }

    #[test]
    fn a_long_jump_goes_over_to_the_fall_and_loops_it() {
        let air = in_the_air(Some(2.0), None, 0.5, true, true, 0.0, LANDING);
        assert_eq!(air.jump.0, 0.0);
        assert!((air.fall.0 - 1.0).abs() < 1e-6);
        assert!(air.fall.1 > 1.0, "the fall's clock stopped: {air:?}");
    }

    #[test]
    fn the_air_never_weighs_more_than_the_whole() {
        for i in 0..200 {
            let t = i as f32 * 0.01;
            for air in [
                in_the_air(Some(t), None, 0.5, true, true, 0.0, LANDING),
                in_the_air(None, Some((t, 0.8)), 0.5, true, true, 0.0, LANDING),
            ] {
                let sum = air.jump.0 + air.fall.0 + air.land.0;
                assert!((0.0..=1.0 + 1e-5).contains(&sum), "{t}: {air:?}");
            }
        }
    }

    #[test]
    fn the_jump_and_fall_cross_without_a_step() {
        let mut last = in_the_air(Some(INTO_THE_AIR), None, 0.5, true, true, 0.0, LANDING);
        for i in 1..=100 {
            let t = INTO_THE_AIR + i as f32 / 100.0;
            let now = in_the_air(Some(t), None, 0.5, true, true, 0.0, LANDING);
            assert!(
                (now.jump.0 - last.jump.0).abs() < 0.2,
                "jump stepped at {t}"
            );
            assert!(
                (now.fall.0 - last.fall.0).abs() < 0.2,
                "fall stepped at {t}"
            );
            last = now;
        }
    }

    #[test]
    fn a_landing_is_given_back_to_the_gaits_by_the_time_it_ends() {
        let landed = in_the_air(
            None,
            Some((INTO_THE_LANDING, 0.8)),
            0.5,
            true,
            true,
            0.0,
            LANDING,
        );
        assert!((landed.land.0 - 1.0).abs() < 1e-6, "{landed:?}");
        let done = in_the_air(None, Some((LANDING, 0.8)), 0.5, true, true, 0.0, LANDING);
        assert_eq!(done.land.0, 0.0);
    }

    #[test]
    fn with_no_fall_exported_the_jump_holds_to_the_ground() {
        let air = in_the_air(Some(2.0), None, 0.5, false, false, 0.0, LANDING);
        assert_eq!((air.jump.0, air.fall.0), (1.0, 0.0));
        let after = in_the_air(
            None,
            Some((INTO_THE_LANDING, 2.0)),
            0.5,
            false,
            false,
            0.0,
            LANDING,
        );
        assert_eq!(after.jump.0 + after.fall.0 + after.land.0, 0.0);
    }

    #[test]
    fn with_nothing_exported_the_gaits_go_on() {
        let air = in_the_air(Some(0.3), None, 0.0, false, false, 0.0, LANDING);
        assert_eq!(air.jump.0 + air.fall.0 + air.land.0, 0.0);
    }

    #[test]
    fn a_fall_carries_the_body_as_the_bake_measured_it() {
        let mut drift = [[0.0; 2]; 16];
        for (n, step) in drift.iter_mut().enumerate() {
            *step = [0.0, 2.0 * n as f32 / 15.0];
        }
        let death = Measure {
            speed: 0.0,
            start: 0.0,
            length: 3.0,
            support: [0.0; 16],
            swung: 0.0,
            drift: Some(drift),
            heading: None,
            faced: None,
            rises: None,
            high: None,
        };
        assert_eq!(death.drifted(0.0), Vec3::ZERO);
        assert!((death.drifted(1.5) - Vec3::new(0.0, 0.0, -1.0)).length() < 1e-5);
        assert!((death.drifted(9.0) - Vec3::new(0.0, 0.0, -2.0)).length() < 1e-5);
    }

    /// A fall that carries the body to `(x, y)` on Blender's ground.
    fn fall(x: f32, y: f32) -> Measure {
        let mut drift = [[0.0; 2]; 16];
        for (n, step) in drift.iter_mut().enumerate() {
            *step = [x * n as f32 / 15.0, y * n as f32 / 15.0];
        }
        Measure {
            speed: 0.0,
            start: 0.0,
            length: 2.0,
            support: [0.0; 16],
            swung: 0.0,
            drift: Some(drift),
            heading: None,
            faced: None,
            rises: None,
            high: None,
        }
    }

    /// The file's own two deaths as the bake measured them, and the hits
    /// pack's three falls.
    fn two_deaths() -> Vec<(&'static str, Measure)> {
        vec![
            ("rifle_death", fall(0.732, 1.831)),
            ("rifle_death_back", fall(-0.513, -1.951)),
        ]
    }

    fn all_falls() -> Vec<(&'static str, Measure)> {
        let mut falls = two_deaths();
        falls.extend([
            ("death_belica", fall(0.14, 1.12)),
            ("death_b_murdock", fall(0.06, -1.53)),
            ("death_b_gideon", fall(-0.03, -0.03)),
        ]);
        falls
    }

    #[test]
    fn a_death_falls_the_way_the_blow_pushed() {
        use std::f32::consts::{FRAC_PI_2, PI};
        let falls = all_falls();
        assert_eq!(thrown(&falls, 0.0), Some("death_belica"));
        assert_eq!(thrown(&falls, PI), Some("death_b_murdock"));
        for side in [FRAC_PI_2, -FRAC_PI_2] {
            assert_eq!(thrown(&falls, side), Some("death_b_gideon"), "{side}");
        }
        // The file's own fall aslant, and are a blow's from that quarter.
        assert_eq!(thrown(&falls, -0.45), Some("rifle_death"));
        assert_eq!(thrown(&falls, PI - 0.3), Some("rifle_death_back"));
    }

    #[test]
    fn without_the_pack_a_death_is_one_of_the_files_own_two() {
        use std::f32::consts::{FRAC_PI_2, PI};
        let falls = two_deaths();
        assert_eq!(thrown(&falls, 0.0), Some("rifle_death"));
        assert_eq!(thrown(&falls, PI), Some("rifle_death_back"));
        for from in [FRAC_PI_2, -FRAC_PI_2, 0.7, 2.0, -2.5] {
            assert_eq!(
                thrown(&falls, from),
                carried_from(&falls, from).map(|(name, _)| name),
                "{from}"
            );
        }
        assert_eq!(thrown(&[], 0.0), None);
    }

    #[test]
    fn a_blow_is_answered_by_what_the_model_has_to_play() {
        use crate::actors::figure::Force;
        for force in [Force::Light, Force::Hard] {
            assert_eq!(answered(force, true, true), force);
            assert_eq!(answered(force, false, false), force);
        }
        assert_eq!(answered(Force::Knock, true, true), Force::Knock);
        assert_eq!(answered(Force::Floor, true, true), Force::Floor);
        assert_eq!(answered(Force::Floor, true, false), Force::Knock);
        for force in [Force::Knock, Force::Floor] {
            assert_eq!(answered(force, false, false), Force::Light, "no pack");
        }
    }

    #[test]
    fn a_stun_goes_down_holds_and_comes_up_as_it_ends() {
        let lengths = [1.6, 4.0, 0.9];
        let lasts = 8.0;
        assert_eq!(reeling(0.5, lasts, lengths), [(0, 1.0, 0.5), (2, 0.0, 0.0)]);
        let [held, end] = reeling(6.6, lasts, lengths);
        assert_eq!((held.0, held.1, end.1), (1, 1.0, 0.0));
        assert!(
            (held.2 - 1.0).abs() < 1e-5,
            "the hold comes round: {held:?}"
        );
        let [held, end] = reeling(lasts - 0.4, lasts, lengths);
        assert_eq!((held.1, end.0, end.1), (0.0, 2, 1.0));
        assert!((end.2 - 0.5).abs() < 1e-5);
        for i in 0..=80 {
            let [held, end] = reeling(i as f32 * 0.1, lasts, lengths);
            assert!((held.1 + end.1 - 1.0).abs() < 1e-6);
        }
        // No longer than its start and end, it goes from one to the other.
        let [held, end] = reeling(2.0, 2.5, lengths);
        assert_eq!((held.0, end.1), (1, 1.0));
    }

    #[test]
    fn getting_up_is_played_from_just_before_it_stirs_until_stood() {
        let getup = Measure {
            speed: 0.0,
            start: 0.0,
            length: 5.0,
            support: [0.0; 16],
            swung: 0.0,
            drift: None,
            heading: None,
            faced: None,
            rises: Some([0.8, 2.2]),
            high: None,
        };
        let (from, stood) = getup.rising();
        assert!((from - 0.6).abs() < 1e-6 && (stood - 1.6).abs() < 1e-6);
    }

    #[test]
    fn a_landing_takes_over_from_the_pose_it_came_down_in() {
        let flew = 0.8;
        let up = in_the_air(Some(flew), None, 0.87, true, true, 0.0, LANDING);
        let down = in_the_air(None, Some((0.0, flew)), 0.87, true, true, 0.0, LANDING);
        assert_eq!(down.land.0, 0.0, "the landing was there at once");
        assert!((down.jump.0 - up.jump.0).abs() < 1e-6);
        assert!((down.fall.0 - up.fall.0).abs() < 1e-6);
        assert_eq!((down.jump.1, down.fall.1), (up.jump.1, up.fall.1));
    }

    #[test]
    fn touching_down_steps_no_weight() {
        let flew = 0.8;
        for moving in [0.0, 1.0] {
            let mut last = in_the_air(Some(flew), None, 0.87, true, true, moving, LANDING);
            for i in 0..=60 {
                let t = i as f32 / 60.0 * LANDING;
                let now = in_the_air(None, Some((t, flew)), 0.87, true, true, moving, LANDING);
                for (a, b) in [
                    (last.jump.0, now.jump.0),
                    (last.fall.0, now.fall.0),
                    (last.land.0, now.land.0),
                ] {
                    assert!((a - b).abs() < 0.25, "stepped {a} to {b} at frame {i}");
                }
                last = now;
            }
        }
    }

    #[test]
    fn a_figure_landing_on_its_way_keeps_most_of_its_stride() {
        let standing = in_the_air(None, Some((0.2, 0.8)), 0.87, true, true, 0.0, LANDING);
        let going = in_the_air(None, Some((0.2, 0.8)), 0.87, true, true, 1.0, LANDING);
        assert!(going.land.0 < standing.land.0);
        assert!(going.land.0 <= 1.0 - ON_THE_WAY + 1e-6, "{going:?}");
    }

    #[test]
    fn a_climb_comes_in_plays_through_and_gives_back() {
        let seconds = 1.3;
        assert_eq!(climbing(0.0, seconds).0, 0.0);
        assert!((climbing(seconds / 2.0, seconds).0 - 1.0).abs() < 1e-6);
        assert_eq!(climbing(seconds, seconds).0, 0.0);
        assert!((climbing(seconds / 2.0, seconds).1 - 0.5).abs() < 1e-6);
        assert_eq!(climbing(seconds * 2.0, seconds).1, 1.0);
    }

    #[test]
    fn a_swimmer_strokes_on_its_way_and_treads_water_still() {
        assert_eq!(swum(0.0, 1.0), (0.0, 0.0), "dry, it walks");
        assert_eq!(swum(1.0, 1.0), (1.0, 0.0));
        assert_eq!(swum(1.0, 0.0), (0.0, 1.0));
        let (s, t) = swum(0.5, 0.5);
        assert!(
            (s + t - 0.5).abs() < 1e-6,
            "half in the water, half its weight"
        );
    }

    #[test]
    fn a_swimmer_is_floated_to_the_surface_by_its_stroke() {
        assert_eq!(floated(0.0, 0.0), 0.0, "on its feet, it stands on them");
        assert!((floated(1.0, 0.0) - (SUBMERGED - STROKING)).abs() < 1e-6);
        assert!((floated(0.0, 1.0) - SUBMERGED).abs() < 1e-6);
    }
}
