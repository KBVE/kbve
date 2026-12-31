//! What gathering pays, by ProfessionDB, and to whom.
//!
//! Decided here and nowhere else. A stone this end has agreed is broken --
//! `ground` for a player's, `labour` for a companion's -- is a [`Reaped`],
//! and this turns it into experience and items for the player whose work it
//! was, and tells them.
//!
//! The tally is kept with the rest of a player by `saving`, so a player who
//! reconnects keeps what they have learned.

use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy_items::profession::ProfessionDb;
use lightyear::prelude::*;
use mmorpg_net::dim2::Driven;
use mmorpg_net::dim2::Gathered;
use mmorpg_net::{GameChannel, PlayerId};

/// Every profession, from the tables `kbve-registry` baked -- the same ones
/// the client reads. Not a resource: they are compiled in and never change.
pub fn professions() -> &'static ProfessionDb {
    static TABLES: std::sync::LazyLock<ProfessionDb> = std::sync::LazyLock::new(|| {
        ProfessionDb::from_bytes(kbve_registry::PROFESSIONDB)
            .expect("the baked professiondb decodes")
    });
    &TABLES
}

/// How many blows of a pick of `bite` break the stone on `tile`, by how long
/// its node's action takes -- the client's own `spoils::blows_at`, by the same
/// rule.
pub fn blows_at(tile: IVec2, bite: u32) -> u32 {
    rareicon_world::props::blows_to_break(
        rareicon_world::props::stone_node(tile)
            .and_then(|node| professions().at_node(node))
            .and_then(|action| action.duration_ms),
        bite,
    )
}

/// The node every water is fished as.
pub const FISHING: &str = "water";

/// The node every shell is skinned as.
const SKINNING: &str = "carcass";

/// The node a worm's run is turned as.
const TILLING: &str = "turned-earth";

/// A blow or a cast that landed with a weapon in hand, practising that
/// weapon's profession.
#[derive(Message, Clone, Copy, Debug)]
pub struct Fought {
    /// The body that struck: a player's, or a companion's, whose owner
    /// learns.
    pub body: Entity,
    pub skill: &'static str,
    /// What the blow took, in health.
    pub hurt: u16,
}

/// Where a blow is reported: absent in an app with no payout, so combat's
/// own tests need not add it.
pub(crate) type Fights<'w> = Option<ResMut<'w, Messages<Fought>>>;

/// `skill` practised by `body`'s blow that took `hurt`.
pub(crate) fn fought(fights: &mut Fights, body: Entity, skill: &'static str, hurt: u16) {
    if let Some(fights) = fights.as_deref_mut() {
        fights.write(Fought { body, skill, hurt });
    }
}

/// A gathering this end has decided happened.
#[derive(Message, Debug, Clone)]
pub struct Reaped {
    /// The link of the player it pays: whoever swung, or whose companion did.
    pub link: Entity,
    pub earned: Earned,
    /// The tile it stood on, which is what a node's pay is rolled off.
    pub tile: IVec2,
    pub at: Vec2,
}

/// What a gathering pays by.
#[derive(Debug, Clone, PartialEq)]
pub enum Earned {
    /// A ProfessionDB node, by mapdb ref: experience and a roll of items.
    Node(&'static str),
    /// Items by `rareicon_world::yields`, which no profession prices.
    Items(Vec<rareicon_world::yields::Item>),
    /// Items by `rareicon_world::yields`, and `times` the experience of the
    /// action at `node`: the world says what a tree comes to, the profession
    /// what the work is worth.
    Practised {
        node: &'static str,
        times: u32,
        items: Vec<rareicon_world::yields::Item>,
    },
}

impl Earned {
    /// What it comes to for a body that works for nobody's ledger.
    pub(crate) fn goods(
        self,
        tile: IVec2,
        dice: &mut crate::dice::Dice,
    ) -> Vec<rareicon_world::yields::Item> {
        match self {
            Earned::Node(node) => {
                let mut roll = rolled_off(node, tile, dice);
                let items = settle(professions(), node, &mut roll)
                    .map(|paid| paid.items)
                    .unwrap_or_default();
                spared(node, trade_level(node), items, roll)
            }
            Earned::Practised { node, items, .. } => spared(
                node,
                trade_level(node),
                items,
                rareicon_world::props::stone_roll(tile),
            ),
            Earned::Items(items) => items,
        }
    }
}

/// The dice for one go at `node` on `tile`. A stone is rolled off its tile, so
/// it pays the same at both ends and only once; water does not go, and a roll
/// off its tile alone would land one catch there for ever.
fn rolled_off(node: &str, tile: IVec2, dice: &mut crate::dice::Dice) -> impl FnMut() -> f32 {
    let cast = match node {
        FISHING => (dice.roll() >> 8) as i32,
        _ => 0,
    };
    rareicon_world::props::stone_roll(tile + IVec2::new(0, cast))
}

/// What finishing `deed` on `tile`, at `at`, earns -- asked before the world
/// forgets what stood there. `body` is the creature a pickup took.
pub fn earned_by(
    deed: mmorpg_net::dim2::Deed,
    tile: IVec2,
    at: Vec2,
    ground: &crate::ground::Ground,
    now: rareicon_world::WorldTime,
    body: Option<rareicon_world::sheet::NpcId>,
) -> Option<Earned> {
    use mmorpg_net::dim2::Deed;
    use rareicon_world::props::{grove_at, standing_at, stone_node, trunk_tile};
    use rareicon_world::sheet::Trait;
    use rareicon_world::yields;

    let items = match deed {
        Deed::Mine => return stone_node(tile).map(Earned::Node),
        Deed::Chop => {
            let size = rareicon_world::chunk::TILE_SIZE as f32;
            let cell = grove_at((tile.as_vec2() + Vec2::splat(0.5)) * size);
            let trunk = trunk_tile(cell);
            let drawing = standing_at(cell, now, ground.removed_on(trunk), ground.grown(trunk))?;
            let items = yields::wood(yields::bulk(drawing)).to_vec();
            // By the log, so a sapling's few blows are not the way to level.
            let times = items
                .iter()
                .filter(|(key, _)| *key == rareicon_world::items::item::LOG)
                .map(|(_, count)| u32::from(*count))
                .sum();
            return Some(Earned::Practised {
                node: yields::tree_node(drawing),
                times,
                items,
            });
        }
        Deed::Harvest => match fruit_tree(tile) {
            Some(cell) => yields::apples(cell).to_vec(),
            None => return flower_node(tile).map(Earned::Node),
        },
        Deed::Collect => {
            let npc = body?;
            match npc {
                npc if npc.has(Trait::Flies) => yields::fowl(npc.sheet().hp).to_vec(),
                npc if npc.has(Trait::Shell) => {
                    return Some(Earned::Practised {
                        node: SKINNING,
                        times: 1,
                        items: yields::shell(npc.sheet().hp).to_vec(),
                    });
                }
                // Anything else by its row's loot, rolled off where it lay and
                // the hour: the same body gives the same, another another.
                npc => {
                    let mut asked = 0;
                    let hour = (now.elapsed * 10.0) as i32;
                    let dropped = yields::loot(npc, || {
                        asked += 1;
                        rareicon_world::noise::unit(rareicon_world::noise::hash(
                            tile + IVec2::new(asked * 7919, hour),
                        ))
                    });
                    if dropped.is_empty() {
                        return None;
                    }
                    dropped
                }
            }
        }
        Deed::Till => {
            return Some(Earned::Practised {
                node: TILLING,
                times: 1,
                items: yields::grave(at).to_vec(),
            });
        }
        Deed::Fish => return Some(Earned::Node(FISHING)),
        Deed::Enter | Deed::Talk => return None,
    };
    Some(Earned::Items(items))
}

/// The cell of the apple tree whose trunk stands on `tile`, if one does.
fn fruit_tree(tile: IVec2) -> Option<IVec2> {
    rareicon_world::props::trunk_cell(tile).filter(|cell| rareicon_world::props::fruits(*cell))
}

/// The node of the flower on `tile`.
fn flower_node(tile: IVec2) -> Option<&'static str> {
    let row = rareicon_world::items::get(rareicon_world::yields::flower(tile)[0].0);
    let gathered = professions().gather(row.r#ref.as_str())?;
    Some(gathered.resource_node_ref.as_str())
}

/// The node `deed` is done against on `tile`, or `None` for a deed no
/// profession prices.
pub(crate) fn node_of(
    deed: mmorpg_net::dim2::Deed,
    tile: IVec2,
    ground: &crate::ground::Ground,
    now: rareicon_world::WorldTime,
) -> Option<&'static str> {
    use mmorpg_net::dim2::Deed;
    use rareicon_world::props::{grove_at, standing_at, stone_node, trunk_tile};
    match deed {
        Deed::Mine => stone_node(tile),
        Deed::Chop => {
            let size = rareicon_world::chunk::TILE_SIZE as f32;
            let cell = grove_at((tile.as_vec2() + Vec2::splat(0.5)) * size);
            let trunk = trunk_tile(cell);
            standing_at(cell, now, ground.removed_on(trunk), ground.grown(trunk))
                .map(rareicon_world::yields::tree_node)
        }
        Deed::Harvest if fruit_tree(tile).is_some() => None,
        Deed::Harvest => flower_node(tile),
        Deed::Fish => Some(FISHING),
        Deed::Till => Some(TILLING),
        _ => None,
    }
}

/// What each player has earned, by player.
#[derive(Resource, Default)]
pub struct Ledger(HashMap<u64, Tally>);

#[derive(Default, Debug)]
pub struct Tally {
    pub xp: HashMap<String, u64>,
}

#[cfg(feature = "sqlite")]
impl Ledger {
    pub(crate) fn tallies(&self) -> impl Iterator<Item = (u64, &Tally)> {
        self.0.iter().map(|(player, tally)| (*player, tally))
    }

    pub(crate) fn tally(&self, player: u64) -> Option<&Tally> {
        self.0.get(&player)
    }

    pub(crate) fn lay_back(&mut self, player: u64, xp: impl IntoIterator<Item = (String, u64)>) {
        self.0.entry(player).or_default().xp.extend(xp);
    }
}

pub struct PayoutPlugin;

impl Plugin for PayoutPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Ledger>()
            .init_resource::<crate::dice::Dice>()
            .add_message::<Reaped>()
            .add_message::<Fought>()
            .add_systems(Update, practise)
            // After the patch that took the stone away, on the same channel,
            // so what came out of it is not heard first.
            .add_systems(Update, pay_out.after(crate::ground::Telling));
    }
}

/// Experience for a weapon's blow: one for every point of health it took,
/// at least one, credited to the player who struck or whose companion did.
fn practise(
    mut fought: MessageReader<Fought>,
    mut ledger: ResMut<Ledger>,
    bodies: Query<(
        &ControlledBy,
        Option<&PlayerId>,
        Option<&mmorpg_net::dim2::Companion>,
        &mmorpg_net::dim2::Position,
    )>,
    mut senders: Query<&mut MessageSender<Gathered>>,
) {
    for blow in fought.read() {
        let Ok((by, id, companion, at)) = bodies.get(blow.body) else {
            continue;
        };
        let Some(player) = companion
            .map(|companion| companion.owner.0)
            .or(id.map(|id| id.0))
        else {
            continue;
        };
        let xp = (u32::from(blow.hurt) / rareicon_world::sheet::SCALE).max(1);
        let total = ledger.credit(player, blow.skill, xp);
        if let Ok(mut sender) = senders.get_mut(by.owner) {
            sender.send::<GameChannel>(Gathered {
                skill: blow.skill.to_string(),
                xp,
                total,
                items: Vec::new(),
                at: at.0,
            });
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn pay_out(
    mut reaped: MessageReader<Reaped>,
    mut ledger: ResMut<Ledger>,
    mut dice: ResMut<crate::dice::Dice>,
    players: Query<(&PlayerId, &ControlledBy)>,
    mut bags: Query<
        (
            &ControlledBy,
            &mmorpg_net::dim2::Position,
            Option<&mmorpg_net::dim2::Storey>,
            &mut crate::pack::Carrying,
        ),
        With<Driven>,
    >,
    mut spills: MessageWriter<crate::lying::Spill>,
    mut purses: Query<(&ControlledBy, &mut rareicon_world::money::Purse)>,
    mut senders: Query<&mut MessageSender<Gathered>>,
    mut did: crate::quests::Tell,
) {
    for reap in reaped.read() {
        let player = players
            .iter()
            .find(|(_, by)| by.owner == reap.link)
            .map(|(player, _)| player.0);
        let paid = match &reap.earned {
            Earned::Node(node) => {
                let mut roll = rolled_off(node, reap.tile, &mut dice);
                let Some(mut paid) = settle(professions(), node, &mut roll) else {
                    warn!("{node} has no action in professiondb");
                    continue;
                };
                let level = level_at(&ledger, player, node);
                paid.xp = practice(node).xp(paid.xp, level);
                paid.items = spared(node, level, paid.items, roll);
                paid
            }
            Earned::Items(items) => Gathered {
                skill: String::new(),
                xp: 0,
                total: 0,
                items: items
                    .iter()
                    .filter(|(_, count)| *count > 0)
                    .copied()
                    .collect(),
                at: Vec2::ZERO,
            },
            Earned::Practised { node, times, items } => {
                let Some(action) = professions().at_node(node) else {
                    warn!("{node} has no action in professiondb");
                    continue;
                };
                let level = level_at(&ledger, player, node);
                Gathered {
                    skill: action.skill_ref.clone(),
                    xp: practice(node).xp(action.xp_reward, level) * times,
                    total: 0,
                    items: spared(
                        node,
                        level,
                        items.clone(),
                        rareicon_world::props::stone_roll(reap.tile),
                    )
                    .into_iter()
                    .filter(|(_, count)| *count > 0)
                    .collect(),
                    at: Vec2::ZERO,
                }
            }
        };
        if paid.items.is_empty() && paid.xp == 0 {
            continue;
        }
        // Coin into the player's purse, the rest into the bag of the body
        // being driven, as offline; what a full bag has no room for lies at
        // its feet.
        let coin = rareicon_world::items::item::COIN;
        let coins: u64 = paid
            .items
            .iter()
            .filter(|(key, _)| *key == coin)
            .map(|(_, count)| u64::from(*count))
            .sum();
        if coins > 0
            && let Some((_, mut purse)) = purses.iter_mut().find(|(by, _)| by.owner == reap.link)
        {
            purse.take(coins);
        }
        if let Some((_, at, storey, mut bag)) =
            bags.iter_mut().find(|(by, ..)| by.owner == reap.link)
        {
            let storey = storey
                .copied()
                .unwrap_or_else(|| rareicon_world::structures::storey_at(at.0));
            for &(key, count) in paid.items.iter().filter(|(key, _)| *key != coin) {
                let stack = rareicon_world::items::Stack::new(
                    rareicon_world::items::Item::Thing(key),
                    count,
                );
                crate::lying::bag_or_spill(&mut bag.0, stack, at.0, storey, &mut spills);
            }
        }
        for &(key, count) in paid.items.iter().filter(|(key, _)| *key != coin) {
            let gathered = rareicon_world::quests::Deed::Gathered(key, u32::from(count));
            crate::quests::tell(&mut did, reap.link, gathered);
        }
        let total = player.map_or(u64::from(paid.xp), |player| {
            ledger.0.entry(player).or_default().add(&paid)
        });
        let Ok(mut sender) = senders.get_mut(reap.link) else {
            // Gone between the blow and the pay: the tally still has it.
            continue;
        };
        sender.send::<GameChannel>(Gathered {
            at: reap.at,
            total,
            ..paid
        });
    }
}

/// `node`'s numbers, or none for a node nothing is done to.
fn practice(node: &str) -> bevy_skills::Practice {
    professions()
        .at_node(node)
        .map(bevy_skills::Practice::from)
        .unwrap_or_default()
}

/// `items` with what a body of `level` may get over at `node`.
fn spared(
    node: &str,
    level: u32,
    items: Vec<rareicon_world::yields::Item>,
    roll: impl FnMut() -> f32,
) -> Vec<rareicon_world::yields::Item> {
    rareicon_world::yields::spare(items, practice(node).spare_chance(level), roll)
}

/// The level a hired hand works `node` at, by its trade's row.
fn trade_level(node: &str) -> u32 {
    professions()
        .at_node(node)
        .and_then(|action| professions().profession(&action.skill_ref))
        .map_or(0, |trade| trade.trade_level)
}

/// Whether a hired hand may take `deed` on `tile`, by the rule a player's held
/// to.
pub(crate) fn hand_may(
    deed: mmorpg_net::dim2::Deed,
    tile: IVec2,
    ground: &crate::ground::Ground,
    now: rareicon_world::WorldTime,
) -> bool {
    node_of(deed, tile, ground, now).is_none_or(|node| trade_level(node) >= practice(node).required)
}

/// The chance a hired hand's blow of `deed` on `tile` leaves its tool unworn.
pub(crate) fn hand_care(
    deed: mmorpg_net::dim2::Deed,
    tile: IVec2,
    ground: &crate::ground::Ground,
    now: rareicon_world::WorldTime,
) -> f32 {
    node_of(deed, tile, ground, now)
        .map_or(0.0, |node| practice(node).care_chance(trade_level(node)))
}

/// What one go at `node` pays, or `None` for a node nothing is done to.
fn settle(professions: &ProfessionDb, node: &str, roll: impl FnMut() -> f32) -> Option<Gathered> {
    let action = professions.at_node(node)?;
    Some(Gathered {
        skill: action.skill_ref.clone(),
        xp: action.xp_reward,
        total: 0,
        items: rareicon_world::yields::action(&action.action_ref, roll),
        at: Vec2::ZERO,
    })
}

impl Ledger {
    /// Adds `xp` in `skill` to `player`'s, and says their whole of it now.
    pub fn credit(&mut self, player: u64, skill: &str, xp: u32) -> u64 {
        let total = self
            .0
            .entry(player)
            .or_default()
            .xp
            .entry(skill.to_string())
            .or_default();
        *total += u64::from(xp);
        *total
    }

    /// A player's experience in a profession.
    pub fn xp(&self, player: u64, skill: &str) -> u64 {
        self.0
            .get(&player)
            .and_then(|tally| tally.xp.get(skill))
            .copied()
            .unwrap_or(0)
    }
}

/// `player`'s level in `skill`; nobody's is nought.
fn level_in(ledger: &Ledger, player: Option<u64>, skill: &str) -> u32 {
    player.map_or(0, |player| {
        bevy_skills::level_in(professions(), skill, ledger.xp(player, skill))
    })
}

/// `player`'s level in the skill `node` is worked by.
fn level_at(ledger: &Ledger, player: Option<u64>, node: &str) -> u32 {
    professions()
        .at_node(node)
        .map_or(0, |action| level_in(ledger, player, &action.skill_ref))
}

/// Whether `player` is levelled for `node`, by its action.
pub fn may_work(ledger: &Ledger, player: Option<u64>, node: &str) -> bool {
    professions()
        .short_of(node, |skill| level_in(ledger, player, skill))
        .is_none()
}

/// The chance `player`'s blow at `node` leaves the tool unworn.
pub(crate) fn care_of(ledger: &Ledger, player: Option<u64>, node: &str) -> f32 {
    practice(node).care_chance(level_at(ledger, player, node))
}

/// One player's levels, read once for a look over many tiles: a level is
/// counted up its curve, and a look asks for each tile it passes.
pub(crate) struct Levels(HashMap<&'static str, u32>);

impl Levels {
    pub(crate) fn of(ledger: &Ledger, player: u64) -> Self {
        Self(
            professions()
                .professions()
                .iter()
                .map(|trade| {
                    let skill = trade.r#ref.as_str();
                    let xp = ledger.xp(player, skill);
                    (skill, bevy_skills::level_in(professions(), skill, xp))
                })
                .collect(),
        )
    }

    /// Whether these levels may work `node`.
    pub(crate) fn may(&self, node: &str) -> bool {
        professions()
            .short_of(node, |skill| self.0.get(skill).copied().unwrap_or(0))
            .is_none()
    }
}

impl Tally {
    fn add(&mut self, paid: &Gathered) -> u64 {
        if paid.skill.is_empty() {
            return 0;
        }
        let total = self.xp.entry(paid.skill.clone()).or_default();
        *total += u64::from(paid.xp);
        *total
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A companion's blow teaches its owner, by the weapon's own skill.
    #[test]
    fn a_blow_is_practised_by_whoever_owns_the_hand() {
        let mut app = App::new();
        app.init_resource::<Ledger>()
            .add_message::<Fought>()
            .add_systems(Update, practise);
        let link = app.world_mut().spawn_empty().id();
        let controlled = || ControlledBy {
            owner: link,
            lifetime: Default::default(),
        };
        let at = mmorpg_net::dim2::Position(Vec2::ZERO);
        let player = app.world_mut().spawn((PlayerId(7), controlled(), at)).id();
        let companion = app
            .world_mut()
            .spawn((
                mmorpg_net::dim2::Companion {
                    owner: PlayerId(7),
                    slot: 1,
                },
                controlled(),
                at,
            ))
            .id();
        let sword = rareicon_world::items::SWORDSMANSHIP;
        let wand = rareicon_world::items::WANDCRAFT;
        app.world_mut().write_message(Fought {
            body: player,
            skill: sword,
            hurt: 45,
        });
        app.world_mut().write_message(Fought {
            body: companion,
            skill: wand,
            hurt: 3,
        });
        app.update();
        let ledger = app.world().resource::<Ledger>();
        assert_eq!(ledger.xp(7, sword), 4);
        assert_eq!(ledger.xp(7, wand), 1, "a scratch still teaches");
    }

    #[test]
    fn what_a_player_gathers_counts_toward_their_quests() {
        let mut app = App::new();
        app.init_resource::<Ledger>()
            .init_resource::<crate::dice::Dice>()
            .add_message::<Reaped>()
            .add_message::<crate::lying::Spill>()
            .add_message::<crate::quests::Did>()
            .add_systems(Update, pay_out);
        let link = app.world_mut().spawn_empty().id();
        app.world_mut().spawn((
            PlayerId(7),
            ControlledBy {
                owner: link,
                lifetime: Default::default(),
            },
            Driven,
            mmorpg_net::dim2::Position(Vec2::ZERO),
            crate::pack::Carrying::default(),
        ));
        let herb = rareicon_world::items::key_of("herb").unwrap();
        app.world_mut().write_message(Reaped {
            link,
            earned: Earned::Items(vec![(herb, 3)]),
            tile: IVec2::ZERO,
            at: Vec2::ZERO,
        });
        app.update();
        let did: Vec<_> = app
            .world_mut()
            .resource_mut::<Messages<crate::quests::Did>>()
            .drain()
            .map(|did| (did.link, did.deed))
            .collect();
        assert_eq!(
            did,
            [(link, rareicon_world::quests::Deed::Gathered(herb, 3))]
        );
    }

    /// Everything a player gathers is paid here, by the tables the offline
    /// game pays by.
    #[test]
    fn every_gathering_is_paid_by_the_shared_tables() {
        use mmorpg_net::dim2::Deed;
        use rareicon_world::props::{tree_at, trunk_tile};
        use rareicon_world::sheet::NpcId;
        use rareicon_world::yields;

        let ground = crate::ground::Ground::default();
        let now = Default::default();
        let earned = |deed, tile, body| earned_by(deed, tile, Vec2::ZERO, &ground, now, body);

        let cell = (0..400)
            .map(|x| IVec2::new(x, 7))
            .find(|cell| tree_at(*cell).is_some())
            .expect("no tree along four hundred cells");
        let Some(Earned::Practised {
            node, items: wood, ..
        }) = earned(Deed::Chop, trunk_tile(cell), None)
        else {
            panic!("a felled tree paid nothing");
        };
        assert_eq!(
            professions().at_node(node).unwrap().skill_ref,
            "woodcutting"
        );
        assert!(wood.iter().all(|(item, _)| {
            [
                kbve_registry::item::LOG,
                kbve_registry::item::BARK,
                kbve_registry::item::BRANCHES,
            ]
            .contains(item)
        }));

        let tile = IVec2::new(3, 9);
        let Some(Earned::Node(flower)) = earned(Deed::Harvest, tile, None) else {
            panic!("a flower paid nothing");
        };
        let paid = settle(professions(), flower, || 1.0).unwrap();
        assert_eq!(paid.skill, "foraging");
        assert!(paid.xp > 0);
        assert_eq!(paid.items, yields::flower(tile));
        let crow = NpcId::of("crow");
        assert_eq!(
            earned(Deed::Collect, tile, Some(crow)),
            Some(Earned::Items(yields::fowl(crow.sheet().hp).to_vec()))
        );
        assert_eq!(earned(Deed::Collect, tile, None), None, "paid for no body");
        assert_eq!(
            earned(Deed::Till, tile, None),
            Some(Earned::Practised {
                node: TILLING,
                times: 1,
                items: yields::grave(Vec2::ZERO).to_vec()
            })
        );
        assert_eq!(professions().at_node(TILLING).unwrap().skill_ref, "farming");
    }

    #[test]
    fn a_stone_pays_the_same_however_often_it_is_asked() {
        let tile = (0..400)
            .map(|x| IVec2::new(x, 11))
            .find(|tile| rareicon_world::props::stone_node(*tile).is_some())
            .expect("no stone along four hundred tiles");
        let node = rareicon_world::props::stone_node(tile).unwrap();
        let once = settle(professions(), node, rareicon_world::props::stone_roll(tile));
        let again = settle(professions(), node, rareicon_world::props::stone_roll(tile));
        assert_eq!(once.map(|paid| paid.items), again.map(|paid| paid.items));
    }

    /// The tables, not a copy of them: a stone pays what `gather-stone` says.
    #[test]
    fn a_boulder_pays_what_the_tables_say() {
        let paid = settle(professions(), "boulder", || 1.0).expect("a boulder is mined");
        assert_eq!(paid.skill, "mining");
        assert_eq!(paid.xp, 8);
        assert_eq!(paid.items, [(kbve_registry::item::STONE, 1)]);
    }

    /// The keyed outputs are the table's own, in its order, so a roll asks
    /// its dice of the same outputs either way.
    #[test]
    fn a_node_pays_the_outputs_its_action_lists() {
        for (node, _) in rareicon_world::props::STONE_NODES {
            let action = professions().at_node(node).unwrap();
            let keyed = rareicon_world::yields::action(&action.action_ref, || 0.0);
            let named: Vec<&str> = keyed
                .iter()
                .map(|(key, _)| rareicon_world::items::get(*key).r#ref.as_str())
                .collect();
            let listed: Vec<&str> = action
                .roll(|| 0.0)
                .into_iter()
                .map(|(item, _)| item)
                .collect();
            assert_eq!(named, listed, "{node}");
        }
    }

    #[test]
    fn every_stone_is_a_node_the_tables_know() {
        let tile = (-200..200)
            .flat_map(|y| (-200..200).map(move |x| IVec2::new(x, y)))
            .find(|tile| rareicon_world::props::stone_at(*tile).is_some())
            .expect("no stone");
        let node = rareicon_world::props::stone_node(tile).unwrap();
        assert!(professions().at_node(node).is_some(), "{node} pays nothing");
    }

    #[test]
    fn a_vein_waits_for_the_level_its_action_asks() {
        let find = |kind: &str| {
            (-300..300)
                .flat_map(|y| (-300..300).map(move |x| IVec2::new(x, y)))
                .find(|tile| rareicon_world::props::stone_node(*tile) == Some(kind))
                .unwrap_or_else(|| panic!("no {kind}"))
        };
        let may_mine = |ledger: &Ledger, _, tile| {
            may_work(
                ledger,
                Some(1),
                rareicon_world::props::stone_node(tile).unwrap(),
            )
        };
        let (iron, boulder) = (find("iron-vein"), find("boulder"));
        let mut ledger = Ledger::default();
        assert!(may_mine(&ledger, 1, boulder), "a boulder asks for a level");
        assert!(!may_mine(&ledger, 1, iron), "iron at mining nought");

        ledger
            .0
            .entry(1)
            .or_default()
            .xp
            .insert("mining".into(), 1_000_000);
        assert!(may_mine(&ledger, 1, iron));
    }

    fn ledger_at(skill: &str, level: u32) -> Ledger {
        let curve = professions().profession(skill).unwrap();
        let curve = bevy_skills::XpCurve::of(curve.curve.as_ref().unwrap()).unwrap();
        let mut ledger = Ledger::default();
        ledger.credit(1, skill, curve.xp_for_level(level) as u32);
        ledger
    }

    /// A level past what a boulder teaches pays no experience for it, and
    /// the same boulder is still worth breaking for what it gives.
    #[test]
    fn a_stone_outgrown_teaches_nothing_and_still_gives() {
        let row = practice("boulder");
        let outgrown = row.outgrown.expect("a boulder is outgrown");
        assert_eq!(row.xp(8, row.required), 8);
        assert_eq!(row.xp(8, outgrown), 0);
        let ledger = ledger_at("mining", outgrown);
        assert_eq!(level_at(&ledger, Some(1), "boulder"), outgrown);
        assert!(may_work(&ledger, Some(1), "boulder"));
    }

    /// Elm stands above oak, and a fresh axe is told no by the row.
    #[test]
    fn an_elm_waits_for_the_level_its_row_asks() {
        let required = practice("elm-tree").required;
        assert!(required > practice("oak-tree").required);
        assert!(may_work(&Ledger::default(), Some(1), "oak-tree"));
        assert!(!may_work(&Ledger::default(), Some(1), "elm-tree"));
        assert!(may_work(
            &ledger_at("woodcutting", required),
            Some(1),
            "elm-tree"
        ));
    }

    /// The flowers a field grows ask more the rarer, and the first is free.
    #[test]
    fn a_rarer_flower_asks_a_level() {
        let asked: Vec<u32> = rareicon_world::yields::FLOWERS
            .iter()
            .map(|key| {
                let row = rareicon_world::items::get(*key);
                professions()
                    .gather(row.r#ref.as_str())
                    .unwrap()
                    .required_level
            })
            .collect();
        assert!(
            asked.contains(&0),
            "nothing for a new hand to pick: {asked:?}"
        );
        assert!(asked.iter().any(|level| *level > 0), "{asked:?}");
    }

    /// What a read-once look says is what a single ask says.
    #[test]
    fn levels_read_once_rule_as_one_ask_does() {
        let fresh = Levels::of(&Ledger::default(), 1);
        assert!(fresh.may("flower-daisy"));
        assert!(
            !fresh.may("flower-clover"),
            "a companion picks above its owner"
        );
        let ledger = ledger_at("mining", 15);
        let levels = Levels::of(&ledger, 1);
        for (node, _) in rareicon_world::props::STONE_NODES {
            assert_eq!(levels.may(node), may_work(&ledger, Some(1), node), "{node}");
        }
    }

    /// A hired hand is held to its trade's level by the rule a player is,
    /// and today's trades reach what they always worked.
    #[test]
    fn a_trade_reaches_every_stone_and_tree_it_worked() {
        for (node, _) in rareicon_world::props::STONE_NODES {
            assert!(trade_level(node) >= practice(node).required, "{node}");
        }
        for node in ["oak-tree", "elm-tree", FISHING] {
            assert!(trade_level(node) >= practice(node).required, "{node}");
        }
    }

    /// The last rung of every gathering keeps teaching, or a level short of
    /// the cap has nothing left to learn from.
    #[test]
    fn no_gatherer_is_left_with_nothing_to_learn_from() {
        for nodes in [
            &[
                "boulder",
                "mossy-rock",
                "copper-vein",
                "tin-vein",
                "iron-vein",
                "ore-crystal",
            ][..],
            &["oak-tree", "elm-tree"],
            &[FISHING],
            &[TILLING],
            &[
                "flower-daisy",
                "flower-buttercup",
                "flower-cornflower",
                "flower-poppy",
                "flower-clover",
            ],
        ] {
            for level in 0..=99 {
                assert!(
                    nodes.iter().any(|node| {
                        let action = professions().at_node(node).unwrap();
                        practice(node).xp(action.xp_reward, level) > 0
                    }),
                    "{nodes:?} teach nothing at {level}"
                );
            }
        }
    }

    /// A catch pays as the tables say, the same for a player's cast and a
    /// fisher's.
    #[test]
    fn a_catch_pays_salmon_and_fishing() {
        let paid = settle(professions(), FISHING, || 0.0).expect("water is no node");
        assert_eq!(paid.skill, "fishing");
        assert!(paid.xp > 0);
        assert_eq!(paid.items[0], (rareicon_world::items::item::SALMON, 1));
        assert_eq!(
            settle(professions(), FISHING, || 0.99)
                .expect("water")
                .items,
            vec![(rareicon_world::items::item::SALMON, 1)],
            "a trout or a shrimp is luck on top of the salmon"
        );
        assert_eq!(
            rareicon_world::yields::sure(rareicon_world::villagers::CATCH),
            Some((rareicon_world::items::item::SALMON, 1)),
            "the trade's catch is not the player's"
        );
    }

    /// One tile of water lands trout at the row's odds, on a player's cast
    /// and a fisher's alike, and a stone still pays one thing for ever.
    #[test]
    fn casts_into_one_tile_land_what_the_row_says() {
        let tile = IVec2::new(11, 42);
        let trout = rareicon_world::items::item::RAW_TROUT;
        let mut dice = crate::dice::Dice::default();
        let mut by_fisher = 0;
        for _ in 0..400 {
            let caught = Earned::Node(FISHING).goods(tile, &mut dice);
            by_fisher += usize::from(caught.iter().any(|(item, _)| *item == trout));
        }
        assert!((50..=110).contains(&by_fisher), "{by_fisher} in 400");

        let mut app = App::new();
        app.init_resource::<Ledger>()
            .init_resource::<crate::dice::Dice>()
            .add_message::<Reaped>()
            .add_message::<crate::lying::Spill>()
            .add_systems(Update, pay_out);
        let link = app.world_mut().spawn_empty().id();
        let by = ControlledBy {
            owner: link,
            lifetime: default(),
        };
        let body = app
            .world_mut()
            .spawn((
                by,
                Driven,
                mmorpg_net::dim2::Position(Vec2::ZERO),
                crate::pack::Carrying::default(),
            ))
            .id();
        for _ in 0..400 {
            app.world_mut().write_message(Reaped {
                link,
                earned: Earned::Node(FISHING),
                tile,
                at: Vec2::ZERO,
            });
        }
        app.update();
        let spilt: usize = app
            .world()
            .resource::<Messages<crate::lying::Spill>>()
            .iter_current_update_messages()
            .filter(|spill| spill.stack.item.is(trout))
            .map(|spill| usize::from(spill.stack.count))
            .sum();
        let bagged = app
            .world()
            .get::<crate::pack::Carrying>(body)
            .unwrap()
            .count(|held| held.item.is(trout));
        let landed = spilt + usize::from(bagged);
        assert!((50..=110).contains(&landed), "{landed} in 400");

        let mut dice = crate::dice::Dice::default();
        let once: Vec<f32> = {
            let mut roll = rolled_off("boulder", tile, &mut dice);
            vec![roll(), roll()]
        };
        let mut roll = rolled_off("boulder", tile, &mut dice);
        assert_eq!(once, vec![roll(), roll()]);
    }

    #[test]
    fn a_tally_adds_up() {
        let mut tally = Tally::default();
        let paid = Gathered {
            skill: "mining".into(),
            xp: 8,
            total: 0,
            items: vec![(kbve_registry::item::STONE, 1)],
            at: Vec2::ZERO,
        };
        tally.add(&paid);
        assert_eq!(tally.add(&paid), 16);
        assert_eq!(tally.xp["mining"], 16);
    }
}
