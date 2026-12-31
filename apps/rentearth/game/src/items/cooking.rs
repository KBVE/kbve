//! The galley. A pan clicked on the ship's counter goes into the bag and the
//! right hand (a right-click in the bag puts it away or takes it out); the hob
//! clicked with it in hand opens the Cooking window: professiondb's cooking and
//! itemdb's recipes done at a hearth, each timed, paid and levelled as its row says, the pan
//! held over the hob and tossed while it cooks. One dish is taken off the heat
//! by hand, perfect or burnt by when; a batch is taken off as it is done.

use std::collections::HashMap;
use std::fmt::Display;

use avian3d::prelude::ColliderDisabled;
use bevy::input::InputSystems;
use bevy::input::mouse::AccumulatedMouseScroll;
use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use bevy::world_serialization::WorldAssetRoot;
use bevy_skills::{Practice, Standing, XpCurve};
use kbve_i18n::I18n;
use kbve_proto::kbve::profession::v1::CurveKind;

use crate::actors::camera::Eye;
use crate::actors::figure::Figure;
use crate::actors::model::{Joints, Weapon};
use crate::actors::people::Player;
use crate::actors::select::{Pointed, Press};
use crate::items::inventory::{Bag, stow};
use crate::items::kinds::{Item, ItemDefs};
use crate::items::loose::LetFall;
use crate::items::meals::{self, Eat, Fed};
use crate::places::scene::pieces::{Part, Placed};
use crate::ui;
use crate::ui::language::keys::galley as words;

const PAN: &str = "kitchen__sm_pan";
pub(crate) const HOB: &str = "kitchen__sm_kitchen_cooking_plate";
pub(crate) const PAN_ITEM: &str = "frying-pan";
pub(crate) const PAN_SCENE: &str = "ships/spaceship_kit/pieces/kitchen__sm_pan.gltf";
const PROFESSION: &str = "cooking";
const FACILITY: &str = "hearth";
/// The starship's mount the hob is fitted at, and how much a dish wears it.
pub(crate) const GALLEY: &str = "galley";
const DISH_WEAR: f32 = 0.01;
/// Metres off a pan or a hob may be clicked, and the window stays up within.
pub(crate) const REACH: f32 = 3.0;
/// Where a hand closes on the pan, in its own frame: the bake has the pan's
/// middle at its origin and the handle out along +z to 0.40 m.
const HANDLE: Vec3 = Vec3::new(0.0, 0.03, 0.31);
/// Where the sequences' right hand holds a thing, off its wrist, metres
/// (`model::WEAPON_R`).
const GRIP: Vec3 = Vec3::new(0.002, -0.034, -0.004);
/// The hob's top over its origin; how high over it the pan is held; how far
/// out from its middle the cook stands, and to its left, so the right hand
/// comes over it.
const HOB_TOP: f32 = 0.026;
const OVER: f32 = 0.08;
/// The way out from the counter, in the hob's own frame.
const FRONT: Vec3 = Vec3::Z;
const STANDS: f32 = 0.62;
const LEFT: f32 = 0.17;
/// Seconds the arm takes to come to the hob and to go back.
const BRINGS: f32 = 0.35;
/// Where the pan's middle is carried off the right shoulder, metres: out to
/// the right, down to the waist and ahead, past where a stride's knee comes.
const CARRY: Vec3 = Vec3::new(0.06, -0.38, 0.52);
const SAID_FOR: f32 = 3.0;
/// What a dish left on the heat becomes.
const BURNT: &str = "charred-dish";
/// Seconds a recipe that states no time takes, and more for each thing in it.
const COOKS: f32 = 3.0;
const COOKS_EACH: f32 = 0.8;
/// The perfect moment: how long after done it comes, of the dish's time, the
/// seconds it lasts, what each level past the dish's own adds, and at most.
const PERFECT_AFTER: f32 = 0.2;
const PERFECT_FOR: f32 = 0.6;
const PERFECT_LEVEL: f32 = 0.04;
const PERFECT_MOST: f32 = 1.2;
/// Seconds from the perfect moment's end until it is burnt.
const BURNS: f32 = 1.4;
const STEPS: [KeyCode; 9] = [
    KeyCode::KeyW,
    KeyCode::KeyA,
    KeyCode::KeyS,
    KeyCode::KeyD,
    KeyCode::ArrowUp,
    KeyCode::ArrowDown,
    KeyCode::ArrowLeft,
    KeyCode::ArrowRight,
    KeyCode::Space,
];

/// The player as each system wants them.
type Armed<'a> = (
    Entity,
    &'a Bag,
    Option<&'a Holding>,
    Option<&'a mut Weapon>,
    Has<Cooking>,
);
type Asking<'a> = (
    Entity,
    &'a Bag,
    &'a Skills,
    Has<Holding>,
    Option<&'a mut Cooking>,
);
type Tending<'a> = (
    Entity,
    &'a mut Transform,
    &'a mut Figure,
    &'a mut Bag,
    &'a mut Skills,
    &'a mut Cooking,
);
type Shown<'a> = (
    &'a Transform,
    Ref<'a, Bag>,
    &'a Skills,
    Option<&'a Cooking>,
    Option<&'a Fed>,
);

pub struct CookingPlugin;

impl Plugin for CookingPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(Recipes::read())
            .init_resource::<Galley>()
            .add_message::<Cook>()
            .add_message::<TakeUp>()
            .add_observer(usable)
            .add_systems(
                PreUpdate,
                (lift, handle)
                    .chain()
                    .after(InputSystems)
                    .run_if(crate::base::state::world_runs),
            )
            .add_systems(
                Update,
                (
                    trained, click, toggle, grip, asked, tend, plated, draw, fill, lasting, say,
                )
                    .chain()
                    .in_set(crate::base::Phase::React),
            )
            .add_systems(PostUpdate, toss.in_set(crate::base::Phase::Bend));
    }
}

/// A recipe the hob can cook: a cooking action done at a hearth, or an
/// itemdb row's own.
#[derive(Clone, Debug)]
pub struct Recipe {
    pub r#ref: String,
    pub name: String,
    pub inputs: Vec<(String, u32)>,
    pub outputs: Vec<(String, u32)>,
    pub xp: u32,
    pub secs: f32,
    pub practice: Practice,
}

/// Cooking's recipes at a hearth, easiest first, and its curve.
#[derive(Resource, Clone, Debug)]
pub struct Recipes {
    pub all: Vec<Recipe>,
    pub curve: XpCurve,
}

impl Recipes {
    fn read() -> Self {
        let cooking = crate::base::rows::professions()
            .professions
            .iter()
            .find(|p| p.r#ref == PROFESSION);
        let curve = cooking
            .and_then(|p| p.experience_curve.as_ref())
            .filter(|c| c.kind == CurveKind::Polynomial as i32)
            .map_or_else(XpCurve::default, |c| XpCurve::Polynomial {
                base_xp: u64::from(c.base_xp),
                growth_factor: f64::from(c.growth_factor.unwrap_or(1.5)),
                max_level: c.max_level,
            });
        let amounts = |list: &[kbve_proto::kbve::common::v1::ItemAmount]| {
            list.iter()
                .map(|a| (a.item_ref.clone(), a.quantity.max(1)))
                .collect()
        };
        let mut all: Vec<Recipe> = cooking
            .into_iter()
            .flat_map(|p| &p.actions)
            .filter(|a| a.facility_refs.iter().any(|f| f == FACILITY))
            .filter(|a| kbve_registry::professiondb::played_in(&a.tags, "rentearth"))
            .map(|a| Recipe {
                r#ref: a.r#ref.clone(),
                name: a.name.clone(),
                inputs: amounts(&a.inputs),
                outputs: amounts(&a.outputs),
                xp: a.xp_reward,
                secs: a.duration_ms.unwrap_or(2000) as f32 / 1000.0,
                practice: Practice {
                    required: a.required_level,
                    outgrown: a.outgrown_level,
                    haste: a.haste_per_level.unwrap_or(0.0),
                    spare: a.spare_per_level.unwrap_or(0.0),
                    care: a.care_per_level.unwrap_or(0.0),
                },
            })
            .collect();
        for row in &crate::base::rows::items().items {
            let cooked = all
                .iter()
                .any(|r| r.outputs.iter().any(|(key, _)| *key == row.r#ref));
            let recipe = row.recipes.iter().find(|r| {
                r.skill.as_deref() == Some(PROFESSION) && r.facility.as_deref() == Some(FACILITY)
            });
            let Some(recipe) = recipe.filter(|_| !cooked) else {
                continue;
            };
            let inputs: Vec<(String, u32)> = amounts(&recipe.ingredients);
            let things: u32 = inputs.iter().map(|(_, n)| n).sum();
            all.push(Recipe {
                r#ref: row.r#ref.clone(),
                name: row.name.clone(),
                inputs,
                outputs: vec![(
                    row.r#ref.clone(),
                    recipe.output_quantity.unwrap_or(1).max(1) as u32,
                )],
                xp: recipe.xp_reward.unwrap_or(0.0) as u32,
                secs: COOKS + COOKS_EACH * things as f32,
                practice: Practice {
                    required: recipe.skill_level.unwrap_or(0).max(0) as u32,
                    ..default()
                },
            });
        }
        all.sort_by(|a, b| (a.practice.required, &a.name).cmp(&(b.practice.required, &b.name)));
        Self { all, curve }
    }

    /// The recipes as listed: what can be cooked now, then the rest.
    fn listed(&self, bag: &Bag, level: u32) -> Vec<usize> {
        let mut order: Vec<usize> = (0..self.all.len()).collect();
        order.sort_by_key(|&at| {
            let recipe = &self.all[at];
            recipe.practice.standing(level) == Standing::Beyond || !stocked(bag, recipe)
        });
        order
    }
}

/// How far a dish on the heat has come.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Doneness {
    Raw,
    Done,
    Perfect,
    Over,
    Burnt,
}

/// When a dish on the heat comes to each [`Doneness`], in seconds.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Heat {
    done: f32,
    perfect: f32,
    over: f32,
    burnt: f32,
}

impl Heat {
    /// Of a dish done in `secs` by a cook `past` levels past it.
    fn of(secs: f32, past: u32) -> Self {
        let perfect = secs * (1.0 + PERFECT_AFTER);
        let over = perfect + (PERFECT_FOR + PERFECT_LEVEL * past as f32).min(PERFECT_MOST);
        Self {
            done: secs,
            perfect,
            over,
            burnt: over + BURNS,
        }
    }

    fn at(&self, t: f32) -> Doneness {
        match t {
            t if t < self.done => Doneness::Raw,
            t if t < self.perfect => Doneness::Done,
            t if t < self.over => Doneness::Perfect,
            t if t < self.burnt => Doneness::Over,
            _ => Doneness::Burnt,
        }
    }
}

/// What a dish comes off the heat as, and what is learnt of `xp`: nothing of
/// one raw, a helping more of one perfect, and charcoal of one burnt.
fn served(recipe: &Recipe, as_: Doneness, xp: u32) -> (Vec<(String, u32)>, u32) {
    match as_ {
        Doneness::Raw => (Vec::new(), 0),
        Doneness::Done | Doneness::Over => (recipe.outputs.clone(), xp),
        Doneness::Perfect => {
            let mut outputs = recipe.outputs.clone();
            if let Some((_, n)) = outputs.first_mut() {
                *n += 1;
            }
            (outputs, xp + xp.div_ceil(2))
        }
        Doneness::Burnt => (vec![(BURNT.to_owned(), 1)], 0),
    }
}

/// A figure's experience in each profession, by its ref.
#[derive(Component, Clone, Debug, Default)]
pub struct Skills(pub HashMap<String, u64>);

impl Skills {
    pub fn xp(&self, profession: &str) -> u64 {
        self.0.get(profession).copied().unwrap_or(0)
    }
}

/// On a figure with the pan out: the pan drawn in its right hand, once hung,
/// and how far the arm has come to carry it.
#[derive(Component, Debug, Default)]
pub struct Holding {
    pan: Option<Entity>,
    carry: f32,
}

/// On a pan taken off the counter: gone from it for good.
#[derive(Component)]
pub(crate) struct Taken;

/// On the player cooking: what and how far along, the hob and the way
/// from it to them in its own frame, and how far the arm has come.
#[derive(Component, Debug, Clone)]
pub struct Cooking {
    recipe: usize,
    heat: Heat,
    stage: Doneness,
    again: bool,
    hob: Entity,
    facing: Vec3,
    /// Seconds on the heat.
    t: f32,
    weight: f32,
    done: bool,
}

impl Cooking {
    /// The hob's middle and the level way from it to the cook, as it lies
    /// now: a ship under way carries both.
    fn at(&self, hob: &GlobalTransform) -> (Vec3, Vec3) {
        let (_, turn, middle) = hob.to_scale_rotation_translation();
        let toward = (turn * self.facing).with_y(0.0);
        (middle, toward.normalize_or(Vec3::Z))
    }

    /// How far the dish has come, as [`Doneness`] counts it; none once it is
    /// off the heat.
    pub(crate) fn stage(&self) -> Option<usize> {
        (!self.done).then_some(self.stage as usize)
    }

    pub(crate) fn burnt(&self) -> bool {
        self.stage == Doneness::Burnt
    }
}

fn stand(hob_at: Vec3, toward: Vec3) -> Vec3 {
    hob_at + toward * STANDS - Vec3::Y.cross(toward) * LEFT
}

/// Asked of the window: cook a recipe once, or for as long as there is
/// enough for it.
#[derive(Message, Clone, Copy, Debug)]
struct Cook {
    recipe: usize,
    again: bool,
}

/// Asked of the bag: the pan out in hand, or back in it.
#[derive(Message, Clone, Copy, Debug)]
pub(crate) struct TakeUp;

/// The window, the hob it is up for, and what was last said.
#[derive(Resource, Default)]
pub(crate) struct Galley {
    hob: Option<Entity>,
    said: Option<(String, f32, bool)>,
    stale: bool,
    /// The first recipe shown of those listed.
    from: usize,
    /// Asked: the dish off the heat.
    off: bool,
}

impl Galley {
    pub(crate) fn up(&self) -> bool {
        self.hob.is_some()
    }

    pub(crate) fn freshen(&mut self) {
        self.stale = true;
    }

    pub(crate) fn say(&mut self, words: impl Into<String>, warn: bool) {
        self.said = Some((words.into(), SAID_FOR, warn));
        self.stale = true;
    }
}

fn trained(mut commands: Commands, players: Query<Entity, (With<Player>, Without<Skills>)>) {
    for player in &players {
        commands.entity(player).insert(Skills::default());
    }
}

/// How many of `key` the bag holds.
pub(crate) fn count(bag: &Bag, key: &str) -> u32 {
    bag.0
        .iter()
        .filter(|(_, placed)| placed.item.key == key)
        .map(|(_, placed)| placed.item.count)
        .sum()
}

/// Takes `n` of `key` from the bag, if it holds that many.
pub(crate) fn take(bag: &mut Bag, key: &str, mut n: u32) -> bool {
    if count(bag, key) < n {
        return false;
    }
    let ids: Vec<_> = bag
        .0
        .iter()
        .filter(|(_, placed)| placed.item.key == key)
        .map(|(id, _)| id)
        .collect();
    for id in ids {
        if n == 0 {
            break;
        }
        let Some(item) = bag.0.get_mut(id) else {
            continue;
        };
        let from = item.count.min(n);
        item.count -= from;
        n -= from;
        if item.count == 0 {
            bag.0.take(id);
        }
    }
    true
}

/// Whether the bag holds enough for one go of `recipe`.
fn stocked(bag: &Bag, recipe: &Recipe) -> bool {
    recipe.inputs.iter().all(|(key, n)| count(bag, key) >= *n)
}

fn level(recipes: &Recipes, skills: &Skills) -> u32 {
    recipes.curve.level_for_xp(skills.xp(PROFESSION))
}

fn usable(add: On<Add<Placed>>, placed: Query<&Placed>, mut commands: Commands) {
    let Ok(placed) = placed.get(add.entity) else {
        return;
    };
    let name = match () {
        _ if placed.piece.contains(PAN) => "Frying Pan",
        _ if placed.piece.contains(HOB) => "Hob",
        _ => return,
    };
    commands
        .entity(add.entity)
        .insert(crate::actors::select::Usable(name.into()));
}

/// A pan clicked within reach is taken, into the bag and the hand; the hob
/// clicked opens the window, with the pan out.
#[allow(clippy::too_many_arguments)]
fn click(
    mut commands: Commands,
    press: Res<Press>,
    defs: Res<ItemDefs>,
    mut galley: ResMut<Galley>,
    menu: Res<I18n>,
    pointed: Res<Pointed>,
    keys: Res<ButtonInput<KeyCode>>,
    ships: Res<crate::craft::aboard::Ships>,
    pieces: Query<(Entity, &Placed, &GlobalTransform), Without<Taken>>,
    parts: Query<(Entity, &Part)>,
    fixtures: Query<&crate::craft::aboard::Fixture>,
    mut player: Query<(Entity, &GlobalTransform, &mut Bag, Has<Holding>), With<Player>>,
) {
    let (Some(piece), Ok((who, at, mut bag, holding))) =
        (pointed.clicked(&press), player.single_mut())
    else {
        return;
    };
    // The counter the hob is let into is clicked as the hob.
    let counter = fixtures.get(piece).is_ok_and(|f| f.0 == GALLEY);
    let hob = pieces
        .iter()
        .filter(|(_, placed, _)| counter && placed.piece.contains(HOB))
        .map(|(hob, _, there)| (hob, there.translation().distance(at.translation())))
        .min_by(|a, b| a.1.total_cmp(&b.1));
    let piece = hob.map_or(piece, |(hob, _)| hob);
    let Ok((_, placed, there)) = pieces.get(piece) else {
        return;
    };
    let near = there.translation().distance(at.translation()) <= REACH;
    let shifted = keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
    if placed.piece.contains(PAN) && near {
        if count(&bag, PAN_ITEM) > 0 {
            galley.say(menu.get(words::HAVE_PAN), true);
            return;
        }
        match stow(&mut bag, Item::new(PAN_ITEM), &defs) {
            Ok(()) => {
                commands
                    .entity(piece)
                    .insert((Taken, Visibility::Hidden, ColliderDisabled))
                    .remove::<crate::actors::select::Usable>();
                for (collider, _) in parts.iter().filter(|(_, part)| part.0 == piece) {
                    commands.entity(collider).insert(ColliderDisabled);
                }
                commands.entity(who).insert(Holding::default());
                galley.say(menu.get(words::TOOK_PAN), false);
            }
            Err(_) => galley.say(menu.get(words::NO_ROOM_PAN), true),
        }
    } else if placed.piece.contains(HOB) && near && !shifted {
        if let Err(why) = ships.serves(GALLEY) {
            galley.say(why, true);
            return;
        }
        if !holding && count(&bag, PAN_ITEM) == 0 {
            galley.say(menu.get(words::WANTS_PAN), true);
            return;
        }
        if !holding {
            commands.entity(who).insert(Holding::default());
        }
        galley.hob = Some(piece);
        galley.stale = true;
    }
}

/// The pan is taken out of the bag, or put back, as it is asked for; leaving
/// the hob or drawing a weapon puts it back, and it goes when the bag no
/// longer has it.
fn toggle(
    mut commands: Commands,
    mut asks: MessageReader<TakeUp>,
    mut galley: ResMut<Galley>,
    mut cooked: Local<bool>,
    mut player: Query<Armed, With<Player>>,
) {
    let Ok((who, bag, holding, weapon, cooking)) = player.single_mut() else {
        return;
    };
    let has = count(bag, PAN_ITEM) > 0;
    let drawn = weapon.as_ref().is_some_and(|w| w.drawn);
    let asked = asks.read().count() > 0;
    let left = std::mem::replace(&mut *cooked, galley.up()) && !galley.up();
    match holding {
        Some(_) if !has || ((drawn || left) && !cooking) => put_away(&mut commands, who, holding),
        Some(_) if asked && !cooking => {
            put_away(&mut commands, who, holding);
            galley.hob = None;
        }
        None if has && asked => {
            if let Some(mut weapon) = weapon {
                weapon.drawn = false;
            }
            commands.entity(who).insert(Holding::default());
        }
        _ => {}
    }
}

pub(crate) fn put_away(commands: &mut Commands, who: Entity, holding: Option<&Holding>) {
    if let Some(pan) = holding.and_then(|h| h.pan) {
        commands.entity(pan).despawn();
    }
    commands.entity(who).remove::<Holding>();
}

/// A pan wanted in hand is hung under the right hand's bone, at its handle.
fn grip(
    mut commands: Commands,
    time: Res<Time<Real>>,
    assets: Res<AssetServer>,
    models: Query<(&Joints, &ChildOf)>,
    seen: Query<&GlobalTransform>,
    mut holders: Query<(Entity, &mut Holding, &Figure)>,
) {
    for (who, mut holding, figure) in &mut holders {
        let free = !(figure.seated || figure.swimming || figure.climb.is_some());
        let step = time.delta_secs() / BRINGS;
        holding.carry = match free {
            true => (holding.carry + step).min(1.0),
            false => (holding.carry - step).max(0.0),
        };
        if holding.pan.is_some() {
            continue;
        }
        let Some(hand) = models
            .iter()
            .find(|(_, of)| of.parent() == who)
            .and_then(|(Joints(body), _)| body.get("hand_r").copied())
        else {
            continue;
        };
        let Ok(scale) = seen.get(hand).map(|g| g.compute_transform().scale.x.abs()) else {
            continue;
        };
        if scale < 1e-6 {
            continue;
        }
        let turn = in_hand();
        let pan = commands
            .spawn((
                Name::new("frying pan"),
                WorldAssetRoot(assets.load(GltfAssetLabel::Scene(0).from_asset(PAN_SCENE))),
                Transform {
                    translation: (GRIP - turn * HANDLE) / scale,
                    rotation: turn,
                    scale: Vec3::splat(1.0 / scale),
                },
                ChildOf(hand),
            ))
            .id();
        holding.pan = Some(pan);
        info!("cooking: the pan is in hand");
    }
}

/// The pan's turn in the right hand's frame. The hand's bone runs back from
/// its fingers along +x, its thumb's side is +z and its palm -y: the handle
/// lies across the fist and out its heel, the pan out past thumb and
/// knuckles, its top the back of the hand's way.
fn in_hand() -> Quat {
    let out = Vec3::new(-1.0, 0.0, 1.0).normalize();
    let top = Vec3::Y;
    let handle = -out;
    Quat::from_mat3(&Mat3::from_cols(top.cross(handle), top, handle))
}

/// Cooking asked of the window, if the player can: the pan out, the hob in
/// reach, the level for it and enough in the bag.
#[allow(clippy::too_many_arguments)]
fn asked(
    mut commands: Commands,
    mut asks: MessageReader<Cook>,
    recipes: Res<Recipes>,
    defs: Res<ItemDefs>,
    menu: Res<I18n>,
    mut galley: ResMut<Galley>,
    hobs: Query<&GlobalTransform>,
    mut player: Query<Asking, With<Player>>,
) {
    for ask in asks.read() {
        let Ok((who, bag, skills, holding, cooking)) = player.single_mut() else {
            continue;
        };
        let (Some(hob), Some(recipe)) = (galley.hob, recipes.all.get(ask.recipe)) else {
            continue;
        };
        if cooking.as_ref().is_some_and(|c| !c.done) {
            galley.say(menu.get(words::BUSY), true);
            continue;
        }
        let dish = dish_of(recipe, &defs);
        let refusal = if !holding {
            Some(menu.get(words::PAN_FIRST).to_owned())
        } else if recipe.practice.standing(level(&recipes, skills)) == Standing::Beyond {
            let wants = [
                ("dish", &dish as &dyn Display),
                ("level", &recipe.practice.required),
            ];
            Some(menu.fmt(words::BEYOND, &wants))
        } else if !stocked(bag, recipe) {
            Some(menu.fmt(words::SHORT, &[("dish", &dish)]))
        } else {
            None
        };
        if let Some(said) = refusal {
            info!("cooking: {said}");
            galley.say(said, true);
            continue;
        }
        if !hobs.contains(hob) {
            continue;
        }
        let heat = heat_of(recipe, level(&recipes, skills));
        galley.off = false;
        let weight = cooking.as_ref().map_or(0.0, |c| c.weight);
        commands.entity(who).insert(Cooking {
            recipe: ask.recipe,
            heat,
            stage: Doneness::Raw,
            again: ask.again,
            hob,
            facing: FRONT,
            t: 0.0,
            weight,
            done: false,
        });
        info!("cooking: {} begun", recipe.name);
        galley.stale = true;
    }
}

fn heat_of(recipe: &Recipe, level: u32) -> Heat {
    let past = level.saturating_sub(recipe.practice.required);
    Heat::of(recipe.practice.secs(recipe.secs, level), past)
}

/// What a recipe makes, by name.
fn dish_of(recipe: &Recipe, defs: &ItemDefs) -> String {
    recipe
        .outputs
        .first()
        .and_then(|(key, _)| defs.get(key))
        .map_or(recipe.name.clone(), |def| def.name.clone())
}

/// Space with one dish cooking takes it off the heat, and is nothing else's.
fn lift(
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut galley: ResMut<Galley>,
    player: Query<&Cooking, With<Player>>,
) {
    let by_hand = player.single().is_ok_and(|c| !c.done && !c.again);
    if by_hand && keys.just_pressed(KeyCode::Space) {
        keys.reset(KeyCode::Space);
        galley.off = true;
    }
}

/// The cook held at the hob, facing it, until the dish is off the heat: one
/// of a batch as it is done, a dish cooked by hand when asked, when a step is
/// taken or when it burns. Then the inputs are taken and what was made and
/// learnt is paid.
#[allow(clippy::too_many_arguments)]
fn tend(
    mut commands: Commands,
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    recipes: Res<Recipes>,
    defs: Res<ItemDefs>,
    mut galley: ResMut<Galley>,
    mut ships: ResMut<crate::craft::aboard::Ships>,
    (menu, mut fallen): (Res<I18n>, MessageWriter<LetFall>),
    mut places: ParamSet<(TransformHelper, Query<Tending, With<Player>>)>,
) {
    let Some(hob) = places.p1().single().ok().map(|(.., cooking)| cooking.hob) else {
        return;
    };
    let hob = places.p0().compute_global_transform(hob).ok();
    let mut player = places.p1();
    let Ok((who, mut at, mut figure, mut bag, mut skills, mut cooking)) = player.single_mut()
    else {
        return;
    };
    let dt = time.delta_secs();
    cooking.t += dt;
    let off = std::mem::take(&mut galley.off);
    if cooking.done {
        cooking.weight -= dt / BRINGS;
        if cooking.weight <= 0.0 {
            commands.entity(who).remove::<Cooking>();
        }
        return;
    }
    cooking.weight = (cooking.weight + dt / BRINGS).min(1.0);
    let (Some(recipe), Some(hob)) = (recipes.all.get(cooking.recipe), hob) else {
        cooking.done = true;
        return;
    };
    let stage = cooking.heat.at(cooking.t);
    let dish = dish_of(recipe, &defs);
    let step = keys.any_just_pressed(STEPS);
    if step && (cooking.again || stage == Doneness::Raw) {
        cooking.done = true;
        galley.say(menu.get(words::STOPPED), false);
        return;
    }
    let (hob_at, toward) = cooking.at(&hob);
    let stand = stand(hob_at, toward);
    at.translation.x = stand.x;
    at.translation.z = stand.z;
    figure.speed = 0.0;
    figure.yaw = toward.x.atan2(toward.z);
    if stage != cooking.stage {
        cooking.stage = stage;
        let cue = match stage {
            Doneness::Raw | Doneness::Burnt => None,
            Doneness::Done => Some((words::DONE, false)),
            Doneness::Perfect => Some((words::PERFECT, false)),
            Doneness::Over => Some((words::OVER, true)),
        };
        if let Some((key, warn)) = cue.filter(|_| !cooking.again) {
            galley.say(menu.fmt(key, &[("dish", &dish)]), warn);
        }
    }
    if off && stage == Doneness::Raw {
        galley.say(menu.fmt(words::UNDER, &[("dish", &dish)]), true);
    }
    let comes_off = match cooking.again {
        true => stage != Doneness::Raw,
        false => stage == Doneness::Burnt || (stage != Doneness::Raw && (off || step)),
    };
    if !comes_off {
        return;
    }
    // A batch is taken off as it is done, however long the frame was.
    let stage = match cooking.again {
        true => Doneness::Done,
        false => stage,
    };
    if let Err(why) = ships.serves(GALLEY) {
        cooking.done = true;
        galley.say(why, true);
        return;
    }
    if !stocked(&bag, recipe) {
        cooking.done = true;
        galley.say(menu.fmt(words::RAN_OUT, &[("dish", &dish)]), true);
        return;
    }
    for (key, n) in &recipe.inputs {
        take(&mut bag, key, *n);
    }
    let before = level(&recipes, &skills);
    let (outputs, learnt) = served(recipe, stage, recipe.practice.xp(recipe.xp, before));
    let mut lost = false;
    for (key, n) in &outputs {
        if let Err(left) = stow(&mut bag, Item::many(key, *n), &defs) {
            lost = true;
            fallen.write(LetFall(left));
        }
    }
    *skills.0.entry(PROFESSION.to_string()).or_default() += u64::from(learnt);
    let after = level(&recipes, &skills);
    let said = match (stage, after > before, lost) {
        (Doneness::Burnt, ..) => menu.fmt(words::BURNT, &[("dish", &dish)]),
        (_, _, true) => menu.fmt(words::NO_ROOM, &[("dish", &dish)]),
        (_, true, _) => format!("{dish} cooked, +{learnt} xp. Cooking is level {after}!"),
        (Doneness::Perfect, ..) => menu.fmt(words::PERFECTED, &[("dish", &dish), ("xp", &learnt)]),
        _ => format!("{dish} cooked, +{learnt} xp."),
    };
    info!("cooking: {said}");
    galley.say(said, lost || stage == Doneness::Burnt);
    ships.wear(GALLEY, DISH_WEAR);
    if cooking.again && stocked(&bag, recipe) {
        cooking.heat = heat_of(recipe, after);
        cooking.stage = Doneness::Raw;
        cooking.t = 0.0;
    } else {
        cooking.done = true;
    }
}

/// What is in the pan over the hob, and how far it has come.
#[derive(Component)]
struct InPan(Doneness);

struct Fare {
    mesh: Handle<Mesh>,
    looks: [Handle<StandardMaterial>; 5],
}

/// How big what is in the pan is, how high over the pan's middle it lies, and
/// how high a toss throws it.
const FARE: Vec3 = Vec3::new(0.1, 0.028, 0.085);
const FARE_LIES: f32 = 0.032;
const FARE_LEAPS: f32 = 0.09;
/// Radians a second the pan is tossed at.
const TOSSES: f32 = 6.5;

/// What cooks is seen in the pan: it browns as it comes on, and leaps as it
/// is tossed.
#[allow(clippy::too_many_arguments)]
fn plated(
    mut commands: Commands,
    mut fare: Local<Option<Fare>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    cooks: Query<(&Holding, &Cooking)>,
    mut foods: Query<(
        Entity,
        &mut InPan,
        &mut MeshMaterial3d<StandardMaterial>,
        &mut Transform,
    )>,
) {
    let cooking = cooks
        .iter()
        .find(|(_, cooking)| !cooking.done)
        .and_then(|(holding, cooking)| Some((holding.pan?, cooking)));
    let Some((pan, cooking)) = cooking else {
        for (food, ..) in &foods {
            commands.entity(food).despawn();
        }
        return;
    };
    let fare = fare.get_or_insert_with(|| Fare {
        mesh: meshes.add(Sphere::new(1.0).mesh().ico(3).expect("three is few enough")),
        looks: [
            (Color::srgb(0.78, 0.5, 0.42), 0.7),
            (Color::srgb(0.6, 0.34, 0.14), 0.5),
            (Color::srgb(0.75, 0.45, 0.1), 0.25),
            (Color::srgb(0.24, 0.12, 0.05), 0.7),
            (Color::srgb(0.03, 0.025, 0.02), 1.0),
        ]
        .map(|(base_color, perceptual_roughness)| {
            materials.add(StandardMaterial {
                base_color,
                perceptual_roughness,
                ..default()
            })
        }),
    });
    let look = |stage: Doneness| MeshMaterial3d(fare.looks[stage as usize].clone());
    let leap = FARE_LEAPS * (cooking.t * TOSSES - 0.5).sin().max(0.0).powi(2);
    let place = Transform {
        translation: Vec3::Y * (FARE_LIES + leap),
        rotation: Quat::from_rotation_x(leap * 9.0),
        scale: FARE,
    };
    if foods.is_empty() {
        commands.spawn((
            InPan(cooking.stage),
            Mesh3d(fare.mesh.clone()),
            look(cooking.stage),
            place,
            ChildOf(pan),
        ));
    }
    for (_, mut food, mut seen, mut at) in &mut foods {
        if food.0 != cooking.stage {
            food.0 = cooking.stage;
            *seen = look(cooking.stage);
        }
        at.set_if_neq(place);
    }
}

/// The window's parts, in the screen kit's pixels.
struct Layout {
    panel: Rect,
    level: Vec2,
    xp: Rect,
    rows: Vec<Rect>,
    progress: Rect,
    said: Vec2,
    off: Rect,
    meals: Rect,
    fed: Vec2,
    foods: Vec<Rect>,
}

const WIDE: f32 = 480.0;
const ROW: f32 = 44.0;
const BUTTON: Vec2 = Vec2::new(54.0, 26.0);
const OFF: Vec2 = Vec2::new(110.0, 26.0);
/// Recipes listed at once, and foods; the meals' panel's width.
const LISTED: usize = 8;
const FOODS: usize = 7;
const MEALS_WIDE: f32 = 330.0;

impl Layout {
    fn of(recipes: usize) -> Self {
        let recipes = recipes.min(LISTED);
        let panel_at = Vec2::new(40.0, 150.0);
        let top = panel_at.y + ui::PAD + ui::TITLE;
        let level = Vec2::new(panel_at.x + ui::PAD, top - 4.0);
        let xp = Rect::new(
            panel_at.x + ui::PAD,
            top + 18.0,
            panel_at.x + WIDE - ui::PAD,
            top + 24.0,
        );
        let first = top + 38.0;
        let rows: Vec<Rect> = (0..recipes)
            .map(|i| {
                let y = first + i as f32 * ROW;
                Rect::new(
                    panel_at.x + ui::PAD,
                    y,
                    panel_at.x + WIDE - ui::PAD,
                    y + ROW - 6.0,
                )
            })
            .collect();
        let after = first + recipes as f32 * ROW + 6.0;
        let progress = Rect::new(
            panel_at.x + ui::PAD,
            after,
            panel_at.x + WIDE - ui::PAD,
            after + 10.0,
        );
        let said = Vec2::new(panel_at.x + ui::PAD, after + 18.0);
        let panel = Rect::new(panel_at.x, panel_at.y, panel_at.x + WIDE, after + 50.0);
        let corner = Vec2::new(panel.max.x - ui::PAD, after + 42.0);
        let off = Rect::from_corners(corner - OFF, corner);
        let meals = Rect::new(
            panel.max.x + 12.0,
            panel.min.y,
            panel.max.x + 12.0 + MEALS_WIDE,
            panel.max.y,
        );
        let fed = Vec2::new(meals.min.x + ui::PAD, level.y);
        let foods = (0..FOODS)
            .map(|i| {
                let y = first - 10.0 + i as f32 * ROW;
                Rect::new(
                    meals.min.x + ui::PAD,
                    y,
                    meals.max.x - ui::PAD,
                    y + ROW - 6.0,
                )
            })
            .collect();
        Self {
            panel,
            level,
            xp,
            rows,
            progress,
            said,
            off,
            meals,
            fed,
            foods,
        }
    }

    /// A row's last button.
    fn button(row: Rect) -> Rect {
        Self::buttons(row).1
    }

    /// A row's two buttons: once, and for as long as there is enough.
    fn buttons(row: Rect) -> (Rect, Rect) {
        let y = row.min.y + (row.height() - BUTTON.y) * 0.5;
        let all = Rect::from_corners(
            Vec2::new(row.max.x - BUTTON.x, y),
            Vec2::new(row.max.x, y + BUTTON.y),
        );
        let once = Rect::from_corners(
            all.min - Vec2::X * (BUTTON.x + 6.0),
            all.max - Vec2::X * (BUTTON.x + 6.0),
        );
        (once, all)
    }
}

/// The window's clicks, before the world sees them: its x and Esc shut it,
/// a row's buttons cook, a food's eats it, and the wheel goes through the
/// recipes. A click anywhere on it is its own.
#[allow(clippy::too_many_arguments)]
fn handle(
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut buttons: ResMut<ButtonInput<MouseButton>>,
    mut scroll: ResMut<AccumulatedMouseScroll>,
    recipes: Res<Recipes>,
    mut galley: ResMut<Galley>,
    (mut asks, mut eats): (MessageWriter<Cook>, MessageWriter<Eat>),
    window: Query<&Window, With<PrimaryWindow>>,
    player: Query<(&Bag, &Skills, Option<&Cooking>), With<Player>>,
) {
    if galley.hob.is_none() {
        return;
    }
    if keys.just_pressed(KeyCode::Escape) {
        keys.reset(KeyCode::Escape);
        galley.hob = None;
        galley.stale = true;
        return;
    }
    let Ok((bag, skills, cooking)) = player.single() else {
        return;
    };
    let layout = Layout::of(recipes.all.len());
    let Some(at) = window
        .single()
        .ok()
        .and_then(|w| w.cursor_position())
        .map(ui::laid)
    else {
        return;
    };
    if !layout.panel.contains(at) && !layout.meals.contains(at) {
        return;
    }
    if scroll.delta.y != 0.0 {
        let last = recipes.all.len().saturating_sub(LISTED);
        let from = match scroll.delta.y < 0.0 {
            true => (galley.from + 1).min(last),
            false => galley.from.saturating_sub(1),
        };
        galley.stale |= from != galley.from;
        galley.from = from;
        scroll.delta = Vec2::ZERO;
    }
    if buttons.just_pressed(MouseButton::Left) {
        if ui::close(layout.panel).contains(at) {
            galley.hob = None;
            galley.stale = true;
        }
        let by_hand = cooking.is_some_and(|c| !c.done && !c.again);
        galley.off |= by_hand && layout.off.contains(at);
        let listed = recipes.listed(bag, level(&recipes, skills));
        for (&recipe, row) in listed.iter().skip(galley.from).zip(&layout.rows) {
            let (once, all) = Layout::buttons(*row);
            if once.contains(at) || all.contains(at) {
                asks.write(Cook {
                    recipe,
                    again: all.contains(at),
                });
            }
        }
        for ((key, _), row) in meals::larder(bag).into_iter().zip(&layout.foods) {
            if Layout::button(*row).contains(at) {
                eats.write(Eat(key));
            }
        }
    }
    if buttons.just_pressed(MouseButton::Left) || buttons.just_released(MouseButton::Left) {
        buttons.reset_all();
    }
}

/// On the window's root.
#[derive(Component)]
struct CookingWindow;

/// On the mark that goes along the bar as a dish cooks.
#[derive(Component)]
struct Fill;

/// On the line saying which meal lasts and how much longer.
#[derive(Component)]
struct Lasts;

const NEEDLE: f32 = 3.0;
const COOKED: Color = Color::srgb(0.2, 0.42, 0.24);
const PERFECT: Color = Color::srgb(0.95, 0.75, 0.2);
const OVERDONE: Color = Color::srgb(0.45, 0.16, 0.12);

/// The window drawn afresh whenever what it shows changed; shut when the
/// hob is out of reach.
#[allow(clippy::too_many_arguments)]
fn draw(
    mut commands: Commands,
    recipes: Res<Recipes>,
    defs: Res<ItemDefs>,
    mut galley: ResMut<Galley>,
    screens: Query<Entity, With<CookingWindow>>,
    eye: Query<Entity, With<Eye>>,
    hobs: Query<&GlobalTransform>,
    (menu, time): (Res<I18n>, Res<Time>),
    player: Query<Shown, With<Player>>,
) {
    let Ok((at, bag, skills, cooking, fed)) = player.single() else {
        return;
    };
    if let Some(hob) = galley.hob {
        let near = hobs
            .get(hob)
            .is_ok_and(|h| h.translation().distance(at.translation) <= REACH);
        if !near {
            galley.hob = None;
            galley.stale = true;
        }
    }
    if !galley.stale && !bag.is_changed() && !menu.is_changed() {
        return;
    }
    galley.stale = false;
    for screen in &screens {
        commands.entity(screen).despawn();
    }
    let (Some(_), Ok(eye)) = (galley.hob, eye.single()) else {
        return;
    };
    let layout = Layout::of(recipes.all.len());
    let root = commands
        .spawn((
            CookingWindow,
            UiTargetCamera(eye),
            GlobalZIndex(85),
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                ..default()
            },
            Pickable::IGNORE,
        ))
        .id();
    ui::panel(&mut commands, root, layout.panel, menu.get(words::TITLE));
    let xp = skills.xp(PROFESSION);
    let now = recipes.curve.level_for_xp(xp);
    let next = recipes.curve.xp_for_level(now + 1);
    ui::line(
        &mut commands,
        root,
        layout.level,
        WIDE,
        (
            &menu.fmt(words::LEVEL, &[("n", &now), ("xp", &xp), ("next", &next)]),
            14.0,
            ui::FAINT,
        ),
    );
    bar(
        &mut commands,
        root,
        layout.xp,
        recipes.curve.progress(xp),
        ui::EDGE,
    );
    let name = |key: &str| defs.get(key).map_or(key.to_string(), |d| d.name.clone());
    let listed = recipes.listed(&bag, now);
    for (&at, row) in listed.iter().skip(galley.from).zip(&layout.rows) {
        let recipe = &recipes.all[at];
        let able = recipe.practice.standing(now) != Standing::Beyond;
        let stocked = stocked(&bag, recipe);
        let ink = if able && stocked { ui::INK } else { ui::FAINT };
        ui::line(
            &mut commands,
            root,
            row.min,
            row.width() - BUTTON.x * 2.0 - 12.0,
            (&recipe.name, 16.0, ink),
        );
        let needs: Vec<String> = recipe
            .inputs
            .iter()
            .map(|(key, n)| format!("{} {}/{n}", name(key), count(&bag, key)))
            .collect();
        let gate = match able {
            true => {
                let secs = format!("{:.1}", recipe.practice.secs(recipe.secs, now));
                menu.fmt(words::SECS, &[("n", &secs)])
            }
            false => menu.fmt(words::GATE, &[("n", &recipe.practice.required)]),
        };
        let colour = if able && stocked { ui::FAINT } else { ui::WARN };
        ui::line(
            &mut commands,
            root,
            row.min + Vec2::Y * 20.0,
            row.width() - BUTTON.x * 2.0 - 12.0,
            (&format!("{}   {gate}", needs.join(", ")), 12.0, colour),
        );
        let (once, all) = Layout::buttons(*row);
        ui::button(&mut commands, root, once, menu.get(words::COOK), ink);
        ui::button(&mut commands, root, all, menu.get(words::EVERY), ink);
    }
    let cooking_now = cooking.filter(|c| !c.done);
    let track = layout.progress;
    bar(&mut commands, root, track, 0.0, ui::INK);
    if let Some(cooking) = cooking_now {
        let heat = &cooking.heat;
        let end = end_of(cooking);
        let x = |t: f32| track.min.x + track.width() * (t / end).min(1.0);
        for (from, to, colour) in [
            (heat.done, heat.perfect, COOKED),
            (heat.perfect, heat.over, PERFECT),
            (heat.over, heat.burnt, OVERDONE),
        ] {
            if x(to) > x(from) {
                let zone = ui::block(x(from), track.min.y, x(to) - x(from), track.height());
                ui::put(&mut commands, root, (zone, BackgroundColor(colour)), None);
            }
        }
        let needle = ui::block(
            x(cooking.t),
            track.min.y - 3.0,
            NEEDLE,
            track.height() + 6.0,
        );
        let needle = ui::put(
            &mut commands,
            root,
            (needle, BackgroundColor(ui::INK)),
            None,
        );
        commands.entity(needle).insert(Fill);
        if !cooking.again {
            let colour = match cooking.stage {
                Doneness::Raw => ui::FAINT,
                Doneness::Perfect => PERFECT,
                _ => ui::INK,
            };
            ui::button(
                &mut commands,
                root,
                layout.off,
                menu.get(words::OFF),
                colour,
            );
        }
    }
    let what = cooking_now
        .and_then(|c| recipes.all.get(c.recipe))
        .map(|r| match cooking_now.is_some_and(|c| c.again) {
            true => menu.fmt(words::COOKING, &[("dish", &dish_of(r, &defs))]),
            false => menu.fmt(words::RAW, &[("dish", &dish_of(r, &defs))]),
        });
    let (words, colour) = match (&galley.said, what) {
        (Some((said, _, warn)), _) => (said.clone(), if *warn { ui::WARN } else { ui::INK }),
        (None, Some(what)) => (what, ui::FAINT),
        (None, None) => (menu.get(words::PICK).to_owned(), ui::FAINT),
    };
    ui::line(
        &mut commands,
        root,
        layout.said,
        WIDE - ui::PAD * 2.0 - OFF.x - 8.0,
        (&words, 13.0, colour),
    );
    ui::panel(&mut commands, root, layout.meals, menu.get(words::MEALS));
    let lasts = fed.map_or_else(
        || menu.get(words::UNFED).to_owned(),
        |fed| lasts_of(fed, time.elapsed_secs_f64(), &defs, &menu),
    );
    commands.spawn((
        Lasts,
        ui::block(layout.fed.x, layout.fed.y, MEALS_WIDE - ui::PAD * 2.0, 18.0),
        ui::text(
            &lasts,
            13.0,
            if fed.is_some() { PERFECT } else { ui::FAINT },
        ),
        ChildOf(root),
    ));
    let larder = meals::larder(&bag);
    if larder.is_empty() {
        ui::line(
            &mut commands,
            root,
            layout.foods[0].min,
            layout.foods[0].width(),
            (menu.get(words::NOTHING), 13.0, ui::FAINT),
        );
    }
    for ((key, meal), row) in larder.iter().zip(&layout.foods) {
        let wide = row.width() - BUTTON.x - 8.0;
        ui::line(
            &mut commands,
            root,
            row.min,
            wide,
            (
                &format!("{}  x{}", name(key), count(&bag, key)),
                15.0,
                ui::INK,
            ),
        );
        ui::line(
            &mut commands,
            root,
            row.min + Vec2::Y * 20.0,
            wide,
            (&meal.gives(&menu), 11.0, ui::FAINT),
        );
        ui::button(
            &mut commands,
            root,
            Layout::button(*row),
            menu.get(words::EAT),
            ui::INK,
        );
    }
}

/// Seconds on the heat the bar's far end is.
fn end_of(cooking: &Cooking) -> f32 {
    match cooking.again {
        true => cooking.heat.done,
        false => cooking.heat.burnt,
    }
}

fn lasts_of(fed: &Fed, now: f64, defs: &ItemDefs, menu: &I18n) -> String {
    let secs = fed.left(now).ceil() as u32;
    let dish = defs
        .get(&fed.key)
        .map_or(fed.key.as_str(), |d| d.name.as_str());
    let left = format!("{}:{:02}", secs / 60, secs % 60);
    menu.fmt(words::FED, &[("dish", &dish), ("left", &left)])
}

/// The line on the meal that lasts counts down.
fn lasting(
    time: Res<Time>,
    defs: Res<ItemDefs>,
    menu: Res<I18n>,
    fed: Query<&Fed, With<Player>>,
    mut lines: Query<&mut Text, With<Lasts>>,
) {
    let (Ok(fed), Ok(mut line)) = (fed.single(), lines.single_mut()) else {
        return;
    };
    let said = lasts_of(fed, time.elapsed_secs_f64(), &defs, &menu);
    if line.0 != said {
        line.0 = said;
    }
}

/// A bar `filled` of the way across, its track behind it; the fill's entity.
fn bar(commands: &mut Commands, root: Entity, rect: Rect, filled: f32, colour: Color) -> Entity {
    let mut track = ui::block(rect.min.x, rect.min.y, rect.width(), rect.height());
    track.border_radius = BorderRadius::all(ui::px(2.0));
    ui::put(commands, root, (track, BackgroundColor(ui::CELL_BG)), None);
    let mut fill = ui::block(
        rect.min.x,
        rect.min.y,
        rect.width() * filled.clamp(0.0, 1.0),
        rect.height(),
    );
    fill.border_radius = BorderRadius::all(ui::px(2.0));
    ui::put(commands, root, (fill, BackgroundColor(colour)), None)
}

/// The mark follows the dish along the bar, between redraws.
fn fill(
    recipes: Res<Recipes>,
    player: Query<&Cooking, With<Player>>,
    mut fills: Query<&mut Node, With<Fill>>,
) {
    let Some(cooking) = player.single().ok().filter(|c| !c.done) else {
        return;
    };
    let Ok(mut node) = fills.single_mut() else {
        return;
    };
    let track = Layout::of(recipes.all.len()).progress;
    let along = (cooking.t / end_of(cooking)).min(1.0);
    let left = ui::px(track.min.x + track.width() * along);
    if node.left != left {
        node.left = left;
    }
}

/// On the line said with the window shut.
#[derive(Component)]
struct Toast;

/// What was said fades after a while; with the window shut it is said at the
/// foot of the screen.
fn say(
    mut commands: Commands,
    time: Res<Time<Real>>,
    mut galley: ResMut<Galley>,
    toasts: Query<Entity, With<Toast>>,
    eye: Query<Entity, With<Eye>>,
    mut shown: Local<Option<String>>,
) {
    if let Some((_, left, _)) = galley.said.as_mut() {
        *left -= time.delta_secs();
        if *left <= 0.0 {
            galley.said = None;
            galley.stale = true;
        }
    }
    let wanted = galley
        .said
        .as_ref()
        .filter(|_| galley.hob.is_none())
        .map(|(words, _, warn)| (words.clone(), *warn));
    if wanted.as_ref().map(|w| &w.0) == shown.as_ref() {
        return;
    }
    *shown = wanted.as_ref().map(|w| w.0.clone());
    for toast in &toasts {
        commands.entity(toast).despawn();
    }
    let (Some((words, warn)), Ok(eye)) = (wanted, eye.single()) else {
        return;
    };
    let colour = if warn { ui::WARN } else { ui::INK };
    let mut node = ui::block(340.0, 600.0, 600.0, 34.0);
    node.justify_content = JustifyContent::Center;
    node.align_items = AlignItems::Center;
    node.border_radius = BorderRadius::all(ui::px(4.0));
    let plate = commands
        .spawn((
            Toast,
            UiTargetCamera(eye),
            GlobalZIndex(84),
            node,
            BackgroundColor(ui::PLATE),
            Pickable::IGNORE,
        ))
        .id();
    commands.spawn((ui::text(&words, 15.0, colour), ChildOf(plate)));
}

/// The right arm carries the pan out in front at the waist, clear of the
/// legs whatever the gait swings, and cooking brings it over the hob and
/// tosses it: the pan's place is chosen, the hand's from it, and shoulder and
/// elbow turned to reach there.
fn toss(
    holders: Query<(Entity, &Holding, &Figure, Option<&Cooking>)>,
    models: Query<(&Joints, &ChildOf)>,
    parents: Query<&ChildOf>,
    mut places: ParamSet<(TransformHelper, Query<&mut Transform>)>,
) {
    for (who, holding, figure, cooking) in &holders {
        let weight = ease(holding.carry);
        if weight <= 0.0 || holding.pan.is_none() {
            continue;
        }
        let Some(body) = models
            .iter()
            .find(|(_, of)| of.parent() == who)
            .map(|(Joints(body), _)| body)
        else {
            continue;
        };
        let (Some(&upper), Some(&lower), Some(&hand)) = (
            body.get("upperarm_r"),
            body.get("lowerarm_r"),
            body.get("hand_r"),
        ) else {
            continue;
        };
        let Ok(above) = parents.get(upper).map(ChildOf::parent) else {
            continue;
        };
        let seen = places.p0();
        let (Ok(above), Ok(a), Ok(b), Ok(c)) = (
            seen.compute_global_transform(above),
            seen.compute_global_transform(upper),
            seen.compute_global_transform(lower),
            seen.compute_global_transform(hand),
        ) else {
            continue;
        };
        let ahead = Vec3::new(-figure.yaw.sin(), 0.0, -figure.yaw.cos());
        let right = ahead.cross(Vec3::Y);
        let carried = a.translation() + CARRY.x * right + CARRY.y * Vec3::Y + CARRY.z * ahead;
        let carried_toward = (-ahead + right * 0.25).normalize();
        let (middle, toward, lift) = match cooking {
            Some(cooking) => {
                let Ok(hob) = seen.compute_global_transform(cooking.hob) else {
                    continue;
                };
                let (hob_at, cooking_toward) = cooking.at(&hob);
                let t = cooking.t;
                // A toss: up and a little toward the cook, then down and away.
                let lift = 0.035 * (t * TOSSES).sin().max(0.0).powi(2);
                let slide = 0.025 * (t * TOSSES).sin();
                let over =
                    hob_at + Vec3::Y * (HOB_TOP + OVER + lift) + cooking_toward * (slide - 0.02);
                let k = ease(cooking.weight);
                (
                    carried.lerp(over, k),
                    carried_toward
                        .lerp(cooking_toward, k)
                        .normalize_or(cooking_toward),
                    lift * k,
                )
            }
            None => (carried, carried_toward, 0.0),
        };
        let tilt = Quat::from_axis_angle(Vec3::Y.cross(toward).normalize_or(Vec3::X), -lift * 3.0);
        let pan_turn =
            tilt * Quat::from_mat3(&Mat3::from_cols(Vec3::Y.cross(toward), Vec3::Y, toward));
        let hand_turn = pan_turn * in_hand().inverse();
        let wanted = middle + pan_turn * HANDLE - hand_turn * GRIP;
        let (shoulder, elbow, wrist) = (a.translation(), b.translation(), c.translation());
        let (first, second) = (shoulder.distance(elbow), elbow.distance(wrist));
        let Ok(to) = Dir3::new(wanted - shoulder) else {
            continue;
        };
        let far = shoulder
            .distance(wanted)
            .min(first + second - 1e-4)
            .max((first - second).abs() + 1e-4);
        // The elbow kept out and down, the side it was drawn on.
        let drawn = (elbow - shoulder) - *to * (elbow - shoulder).dot(*to);
        let Some(out) = (drawn + Vec3::NEG_Y * 0.05).try_normalize() else {
            continue;
        };
        let along = (first * first + far * far - second * second) / (2.0 * far);
        let bent = shoulder + *to * along + out * (first * first - along * along).max(0.0).sqrt();
        let reached = shoulder + *to * far;
        let (_, upper_turn, _) = a.to_scale_rotation_translation();
        let (_, lower_turn, _) = b.to_scale_rotation_translation();
        let (_, above_turn, _) = above.to_scale_rotation_translation();
        let swung = Quat::from_rotation_arc(
            (elbow - shoulder).normalize(),
            (bent - shoulder).normalize(),
        );
        let upper_now = swung * upper_turn;
        let folded = Quat::from_rotation_arc(
            (swung * (wrist - elbow)).normalize(),
            (reached - bent).normalize(),
        );
        let lower_now = folded * swung * lower_turn;
        let mut set = places.p1();
        for (bone, turn) in [
            (upper, above_turn.inverse() * upper_now),
            (lower, upper_now.inverse() * lower_now),
            (hand, lower_now.inverse() * hand_turn),
        ] {
            if let Ok(mut place) = set.get_mut(bone) {
                place.rotation = place.rotation.slerp(turn, weight);
            }
        }
    }
}

fn ease(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_counter_is_clicked_as_the_hob_let_into_it() {
        use crate::actors::select::Prop;
        use crate::craft::aboard::{Fixture, Ships};
        use crate::places::scene::pieces::Role;
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<Galley>()
            .insert_resource(ItemDefs::read())
            .insert_resource(crate::ui::language::words("en"))
            .insert_resource(Ships::of(default()))
            .init_resource::<Press>()
            .add_systems(Update, click);
        app.world_mut().resource_mut::<Press>().clicked = true;
        let world = app.world_mut();
        let mut piece = |name: &str| {
            let placed = Placed {
                piece: name.into(),
                role: Role::City,
            };
            let at = GlobalTransform::from_xyz(1.0, 0.0, 0.0);
            world.spawn((placed, Fixture(GALLEY.into()), at)).id()
        };
        let mut bag = Bag::default();
        stow(&mut bag, Item::new(PAN_ITEM), &ItemDefs::read()).unwrap();
        let (counter, hob) = (piece("kitchen__sm_kitchen_01"), piece(HOB));
        world.spawn((Player, GlobalTransform::IDENTITY, bag));
        app.insert_resource(Pointed(Some(Prop {
            piece: counter,
            at: Vec3::ZERO,
            distance: 2.0,
        })));
        app.update();
        assert_eq!(app.world().resource::<Galley>().hob, Some(hob));
        assert!(
            app.world_mut()
                .query::<&Holding>()
                .single(app.world())
                .is_ok()
        );
    }

    #[test]
    fn a_pan_taken_off_the_counter_is_clicked_through() {
        use crate::actors::select::Prop;
        use crate::places::scene::pieces::Role;
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<Galley>()
            .insert_resource(ItemDefs::read())
            .insert_resource(crate::ui::language::words("en"))
            .insert_resource(crate::craft::aboard::Ships::of(default()))
            .init_resource::<Press>()
            .add_systems(Update, click);
        app.world_mut().resource_mut::<Press>().clicked = true;
        let world = app.world_mut();
        let placed = Placed {
            piece: format!("kitchen__{PAN}_01"),
            role: Role::City,
        };
        let pan = world.spawn((placed, GlobalTransform::IDENTITY)).id();
        let collider = world.spawn(Part(pan)).id();
        let other = world.spawn(Part(collider)).id();
        let who = world
            .spawn((Player, GlobalTransform::IDENTITY, Bag::default()))
            .id();
        app.insert_resource(Pointed(Some(Prop {
            piece: pan,
            at: Vec3::ZERO,
            distance: 1.0,
        })));
        app.update();
        let world = app.world();
        let off = |e: Entity| world.entity(e).contains::<ColliderDisabled>();
        assert!(off(collider) && !off(other));
        let bag = world.get::<Bag>(who).expect("a bag");
        assert_eq!(count(bag, PAN_ITEM), 1);
    }

    #[test]
    fn the_cook_stands_before_the_counter_dish_after_dish() {
        let mut app = App::new();
        app.insert_resource(Recipes::read())
            .insert_resource(ItemDefs::read())
            .insert_resource(crate::ui::language::words("en"))
            .add_message::<Cook>()
            .add_systems(Update, asked);
        let world = app.world_mut();
        let hob = world.spawn(GlobalTransform::IDENTITY).id();
        world.insert_resource(Galley {
            hob: Some(hob),
            ..default()
        });
        let mut bag = Bag::default();
        let defs = ItemDefs::read();
        stow(&mut bag, Item::many("egg", 4), &defs).unwrap();
        let beside = Transform::from_xyz(2.0, 0.0, 0.3);
        let who = (Player, beside, bag, Skills::default(), Holding::default());
        let who = world.spawn(who).id();
        let recipes = world.resource::<Recipes>();
        let egg = |r: &Recipe| r.practice.required == 0 && r.inputs[0].0 == "egg";
        let recipe = recipes.all.iter().position(egg).unwrap();
        for _ in 0..3 {
            let ask = Cook {
                recipe,
                again: false,
            };
            app.world_mut().write_message(ask);
            app.update();
            let mut cooking = app.world_mut().get_mut::<Cooking>(who).unwrap();
            cooking.done = true;
            let (hob_at, toward) = cooking.at(&GlobalTransform::IDENTITY);
            let stand = stand(hob_at, toward);
            app.world_mut()
                .get_mut::<Transform>(who)
                .unwrap()
                .translation = stand;
            assert!(stand.z > 0.5 && stand.x.abs() < 0.3, "{stand}");
        }
    }

    #[test]
    fn the_pan_comes_out_when_asked_and_goes_as_the_hob_is_left() {
        let mut app = App::new();
        app.init_resource::<Galley>()
            .add_message::<TakeUp>()
            .add_systems(Update, toggle);
        let mut bag = Bag::default();
        stow(&mut bag, Item::new(PAN_ITEM), &ItemDefs::read()).unwrap();
        let who = app.world_mut().spawn((Player, bag)).id();
        let held = |app: &mut App| {
            app.update();
            app.world().get::<Holding>(who).is_some()
        };
        for out in [true, false, true] {
            app.world_mut().write_message(TakeUp);
            assert_eq!(held(&mut app), out);
        }
        app.world_mut().resource_mut::<Galley>().hob = Some(who);
        assert!(held(&mut app));
        app.world_mut().resource_mut::<Galley>().hob = None;
        assert!(!held(&mut app), "the hob left");
    }

    #[test]
    fn the_hob_cooks_what_a_hearth_does() {
        let recipes = Recipes::read();
        let names: Vec<&str> = recipes.all.iter().map(|r| r.r#ref.as_str()).collect();
        assert!(names.contains(&"fry-egg"), "{names:?}");
        assert!(names.contains(&"cook-salmon"), "{names:?}");
        assert!(!names.contains(&"bake-bread"), "an oven's, not a hob's");
        assert_eq!(recipes.all[0].practice.required, 0, "easiest first");
        assert_eq!(recipes.curve.level_for_xp(0), 0);
        assert_eq!(recipes.curve.level_for_xp(40), 1);
    }

    #[test]
    fn the_galley_cooks_the_itemdb_recipes_of_a_hearth() {
        let recipes = Recipes::read();
        let defs = ItemDefs::read();
        let of = |key: &str| recipes.all.iter().find(|r| r.r#ref == key);
        for key in [
            "spacers-hash",
            "shrimp-skillet",
            "pilots-breakfast",
            "captains-plate",
        ] {
            let recipe = of(key).expect(key);
            assert!(recipe.inputs.iter().all(|(k, _)| defs.get(k).is_some()));
            assert_eq!(recipe.outputs, [(key.to_owned(), 1)]);
        }
        assert!(of("rations").is_none(), "nothing says a hearth makes them");
        let mut made: Vec<_> = recipes.all.iter().map(|r| &r.outputs[0].0).collect();
        made.sort();
        made.dedup();
        assert_eq!(made.len(), recipes.all.len(), "each dish once");
    }

    #[test]
    fn a_dish_goes_from_raw_to_perfect_to_burnt() {
        let heat = Heat::of(5.0, 0);
        assert_eq!(heat.at(4.9), Doneness::Raw);
        assert_eq!(heat.at(5.0), Doneness::Done);
        assert_eq!(heat.at(6.1), Doneness::Perfect);
        assert_eq!(heat.at(heat.over), Doneness::Over);
        assert_eq!(heat.at(heat.burnt), Doneness::Burnt);
        let quick = Heat::of(0.1, 0);
        assert!(quick.over - quick.perfect >= 0.5, "a hand can hit it");
        let window = |past| {
            let heat = Heat::of(5.0, past);
            heat.over - heat.perfect
        };
        assert!(window(5) > window(0), "a better cook has longer");
        assert!((window(99) - PERFECT_MOST).abs() < 1e-3);
    }

    #[test]
    fn a_perfect_dish_is_a_helping_more_and_a_burnt_one_charcoal() {
        let recipes = Recipes::read();
        let hash = recipes
            .all
            .iter()
            .find(|r| r.r#ref == "spacers-hash")
            .unwrap();
        assert_eq!(served(hash, Doneness::Done, 14), (hash.outputs.clone(), 14));
        let perfect = served(hash, Doneness::Perfect, 15);
        assert_eq!(perfect, (vec![("spacers-hash".to_owned(), 2)], 23));
        let burnt = served(hash, Doneness::Burnt, 14);
        assert_eq!(burnt, (vec![(BURNT.to_owned(), 1)], 0));
        assert!(ItemDefs::read().get(BURNT).is_some());
        assert_eq!(served(hash, Doneness::Raw, 14).1, 0);
    }

    #[test]
    fn what_can_be_cooked_is_listed_first() {
        let recipes = Recipes::read();
        let defs = ItemDefs::read();
        let mut bag = Bag::default();
        stow(&mut bag, Item::many("meat", 1), &defs).unwrap();
        stow(&mut bag, Item::many("egg", 1), &defs).unwrap();
        let listed = recipes.listed(&bag, 0);
        let names: Vec<&str> = (listed.iter())
            .map(|&at| recipes.all[at].r#ref.as_str())
            .collect();
        for key in ["fry-egg", "roast-meat", "spacers-hash"] {
            assert!(names[..3].contains(&key), "{names:?}");
        }
        assert_eq!(listed.len(), recipes.all.len());
    }

    #[test]
    fn a_dish_takes_its_inputs_from_the_bag() {
        let defs = ItemDefs::read();
        let mut bag = Bag::default();
        stow(&mut bag, Item::many("egg", 3), &defs).unwrap();
        assert!(take(&mut bag, "egg", 2));
        assert_eq!(count(&bag, "egg"), 1);
        assert!(!take(&mut bag, "egg", 2));
        assert!(take(&mut bag, "egg", 1));
        assert_eq!(bag.0.iter().count(), 0);
    }

    #[test]
    fn the_pan_lies_level_in_the_hand_turned_over_the_hob() {
        let toward = Vec3::Z;
        let pan_turn = Quat::from_mat3(&Mat3::from_cols(Vec3::Y.cross(toward), Vec3::Y, toward));
        let hand_turn = pan_turn * in_hand().inverse();
        let pan = hand_turn * in_hand();
        assert!(
            (pan * Vec3::Y).distance(Vec3::Y) < 1e-4,
            "the pan's top is up"
        );
        assert!(
            (pan * Vec3::Z).distance(toward) < 1e-4,
            "its handle toward the cook"
        );
    }

    #[test]
    fn the_cook_stands_where_the_hob_has_been_carried() {
        let cooking = Cooking {
            recipe: 0,
            heat: Heat::of(1.0, 0),
            stage: Doneness::Raw,
            again: false,
            hob: Entity::PLACEHOLDER,
            facing: Vec3::Z,
            t: 0.0,
            weight: 0.0,
            done: false,
        };
        let was = GlobalTransform::from(Transform::from_xyz(1.0, 2.0, 3.0));
        let (hob_at, toward) = cooking.at(&was);
        assert_eq!((hob_at, toward), (Vec3::new(1.0, 2.0, 3.0), Vec3::Z));
        let ship = Transform::from_xyz(40.0, 5.0, -7.0)
            .with_rotation(Quat::from_rotation_y(std::f32::consts::FRAC_PI_2));
        let carried = GlobalTransform::from(ship.mul_transform(Transform::from_xyz(1.0, 2.0, 3.0)));
        let (hob_now, toward_now) = cooking.at(&carried);
        let by = |p: Vec3| ship.transform_point(p);
        assert!(hob_now.distance(by(hob_at)) < 1e-4);
        assert!(toward_now.distance(Vec3::X) < 1e-4, "{toward_now}");
        assert!(
            stand(hob_now, toward_now).distance(by(stand(hob_at, toward))) < 1e-4,
            "the cook's place turns and moves with the ship"
        );
    }
}
