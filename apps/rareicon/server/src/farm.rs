//! A farm working its fields: sowing them in their season from the seed in
//! the farmhouse's stores, and reaping them ripe into those stores. How far
//! a sown field has grown is the clock's (`rareicon_world::crop`); what is
//! decided here is when a field is sown and reaped, and by whom.
//!
//! A farmer up and about is given the work as a [`Job`]: walked along the
//! field's rows, a seed sown or a tile's harvest brought in for each spot
//! worked. A farm nobody is near, its farmer asleep or not raised, settles
//! by the clock, the whole field at once, as the rest of the world does.
//! What was sown is kept on a `Sown` entity of its own by the field.
//!
//! A player may lend a hand: a tile sown from their own bag with a hoe, or a
//! ripe one reaped for half of what it comes to, paid as work is.

use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use lightyear::prelude::*;
use mmorpg_net::dim2::{Deed, Driven};
use rareicon_world::WorldTime;
use rareicon_world::crop::{Crop, Growth};
use rareicon_world::farming::{Field, Sown, Wants, this_years, to_sow, wants};
use rareicon_world::items::Item;
use rareicon_world::structures::House;

use crate::dormant::Dormant;
use crate::hours::Hours;
use crate::job::{Job, JobKind, Worked};
use crate::pack::Carrying;
use crate::payout::{Earned, Reaped};
use crate::session::Fallen;
use crate::stow::Beds;
use crate::trips::Travelling;
use crate::villagers::Lives;

/// Ticks between a farm looking over its fields.
const LOOKS_EVERY: u32 = mmorpg_net::TICK_HZ as u32 * 5;

/// Tiles of a field one job walks: a stretch of rows, so a farmer called
/// away comes back to where it left off rather than to the field's start.
const STRETCH: usize = 24;

/// Blows a tile takes to sow or reap.
const BLOWS: u16 = 2;

/// The nodes a tile sown or reaped by hand is paid as.
const SOWING: &str = "field-fallow";
const REAPING: &str = "field-ripe";

/// A deed `deeds` has found in reach of a tile of a farm's field.
#[derive(Message, Clone, Copy, Debug)]
pub(crate) struct Hand {
    pub link: Entity,
    pub deed: Deed,
    pub tile: IVec2,
    pub at: Vec2,
}

pub struct FarmPlugin;

impl Plugin for FarmPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<Worked>()
            .add_message::<Hand>()
            .add_message::<Reaped>()
            .add_observer(replicate)
            .add_systems(FixedUpdate, (tend, worked).chain())
            .add_systems(Update, lend_a_hand.after(crate::deeds::hear_deeds));
    }
}

fn replicate(made: On<Add<Sown>>, mut commands: Commands) {
    commands
        .entity(made.entity)
        .insert(Replicate::to_clients(NetworkTarget::All));
}

/// The next `STRETCH` of `field`'s rows from the `done`th tile, each with
/// the point at its middle to stand at.
fn stretch(field: &Field, done: u32) -> Vec<(IVec2, Vec2)> {
    let tile = rareicon_world::TILE_SIZE as f32;
    field
        .rows()
        .into_iter()
        .skip(done as usize)
        .take(STRETCH)
        .map(|at| (at, (at.as_vec2() + Vec2::splat(0.5)) * tile))
        .collect()
}

/// A farmer up, in reach of its fields, and free: not travelling, not at
/// another job, not asleep or down.
type Farmhand = (
    Entity,
    &'static Lives,
    &'static mut mmorpg_net::dim2::Wearing,
);
type Free = (
    Without<Job>,
    Without<Travelling>,
    Without<Dormant>,
    Without<Fallen>,
);

/// Every field worked as its season and its farm's stores allow: by its
/// farmer where one is up and free, by the clock where none is raised.
#[allow(clippy::too_many_arguments)]
fn tend(
    mut commands: Commands,
    mut tick: Local<u32>,
    hours: Res<Hours>,
    mut beds: ResMut<Beds>,
    fields: Query<&Field>,
    mut sown: Query<(Entity, &mut Sown)>,
    mut free: Query<Farmhand, Free>,
    raised: Query<&Lives, Without<Dormant>>,
    busy: Query<&Job>,
) {
    *tick = tick.wrapping_add(1);
    if !(*tick).is_multiple_of(LOOKS_EVERY) {
        return;
    }
    let now = hours.0;
    let kept: HashMap<IVec2, Entity> = sown
        .iter()
        .map(|(entity, sowing)| (sowing.field, entity))
        .collect();
    let mut handed: Vec<Entity> = Vec::new();
    for field in &fields {
        let Some(farm) = field.farmhouse() else {
            continue;
        };
        let at = kept.get(&field.low).copied();
        let sowing = at.and_then(|entity| sown.get(entity).ok().map(|(_, sowing)| *sowing));
        let want = wants(&farm, field, sowing.as_ref(), now);
        if want == Wants::Nothing {
            continue;
        }
        let working = |kind: JobKind| busy.iter().any(|job| job.kind() == kind);
        let (kind, deed, done) = match want {
            Wants::Sow { done } => (JobKind::Sow { field: field.low }, Deed::Till, done),
            Wants::Reap { done } => (JobKind::Reap { field: field.low }, Deed::Harvest, done),
            Wants::Nothing => continue,
        };
        if working(kind) {
            continue;
        }
        let hand = free
            .iter()
            .find(|(body, lives, _)| lives.0.works_at(farm.key()) && !handed.contains(body))
            .map(|(body, ..)| body);
        if let Some((body, lives, mut wearing)) = hand.and_then(|body| free.get_mut(body).ok()) {
            let spots = stretch(field, done);
            // As a player turns ground only with a hoe in hand: taken from
            // the farmhouse, and with none there the field waits.
            if spots.is_empty() || !crate::tools::take_up(&mut beds, &farm, &mut wearing, deed, now)
            {
                continue;
            }
            handed.push(body);
            commands
                .entity(body)
                .insert(Job::new(kind, deed, spots, BLOWS, lives.0.speed));
            continue;
        }
        // Its farmer is raised but busy or down: the field waits for them.
        if raised.iter().any(|lives| lives.0.works_at(farm.key())) {
            continue;
        }
        // Nobody near: the clock does the whole field.
        settle(
            &mut commands,
            &mut beds,
            &farm,
            field,
            at,
            sowing,
            now,
            &mut sown,
        );
    }
}

/// `field` sown or reaped whole at `now`, as a farm nobody is near is.
#[allow(clippy::too_many_arguments)]
fn settle(
    commands: &mut Commands,
    beds: &mut Beds,
    farm: &House,
    field: &Field,
    at: Option<Entity>,
    sowing: Option<Sown>,
    now: WorldTime,
    sown: &mut Query<(Entity, &mut Sown)>,
) {
    let next = match sowing {
        Some(sowing) if !sowing.reaped => reap_all(beds, farm, sowing, now),
        _ => sow_all(beds, farm, field, now),
    };
    let Some(next) = next else {
        return;
    };
    match at.and_then(|entity| sown.get_mut(entity).ok()) {
        Some((_, mut kept)) => *kept = next,
        None => {
            commands.spawn(next);
        }
    }
}

/// `field` sown at `now` with this year's crop, if it is its season and the
/// farm has seed and a hoe: as many tiles as there is seed for and the hoe
/// lasts, worn by the blows sowing them takes.
fn sow_all(beds: &mut Beds, farm: &House, field: &Field, now: WorldTime) -> Option<Sown> {
    let crop = this_years(farm, field, now)?;
    if !crop.may_sow(now) {
        return None;
    }
    let want = u16::try_from(field.tiles()).unwrap_or(u16::MAX);
    let seeded = beds.take_from(farm, crop.seed, want, now);
    let struck = crate::tools::wear_in_store(
        beds,
        farm,
        Deed::Till,
        u32::from(seeded) * u32::from(BLOWS),
        now,
    );
    let tiles = u16::try_from(struck / u32::from(BLOWS))
        .unwrap_or(u16::MAX)
        .min(seeded);
    if tiles < seeded {
        beds.put_in_house(farm, crop.seed, seeded - tiles, now);
    }
    (tiles > 0).then_some(Sown {
        field: field.low,
        plant: crop.plant,
        at: now,
        tiles: u32::from(tiles),
        left: 0,
        reaped: false,
    })
}

/// `sowing` reaped at `now` if ripe: its harvest brought into the farm's
/// stores as far as they have room, the rest left for next time.
fn reap_all(beds: &mut Beds, farm: &House, sowing: Sown, now: WorldTime) -> Option<Sown> {
    let crop = rareicon_world::crop::of(sowing.plant)?;
    if crop.growth(sowing.at, now) != Growth::Ripe {
        return None;
    }
    let mut reaped = sowing;
    if reaped.left == 0 {
        reaped.left = sowing.tiles;
    }
    while reaped.left > 0 {
        let crop_load = crop.per_tile;
        if beds.put_in_house(farm, crop.yields, crop_load, now) > 0 {
            break;
        }
        reaped.left -= 1;
    }
    reaped.reaped = reaped.left == 0;
    Some(reaped)
}

/// A spot of a farm's field worked by its farmer: a seed sown in it, or its
/// harvest brought in. Out of seed, or with nowhere to put the harvest, the
/// farmer is stood down and the field waits.
fn worked(
    mut commands: Commands,
    hours: Res<Hours>,
    mut done: MessageReader<Worked>,
    mut beds: ResMut<Beds>,
    fields: Query<&Field>,
    mut sown: Query<(Entity, &mut Sown)>,
) {
    let now = hours.0;
    for work in done.read() {
        let (JobKind::Sow { field: low } | JobKind::Reap { field: low }) = work.kind else {
            continue;
        };
        let Some(field) = fields.iter().find(|field| field.low == low) else {
            continue;
        };
        let Some(farm) = field.farmhouse() else {
            continue;
        };
        let mut kept = sown.iter_mut().find(|(_, sowing)| sowing.field == low);
        let stood_down = match work.kind {
            JobKind::Sow { .. } => {
                let going = kept.as_ref().map(|(_, sowing)| &**sowing);
                let Some((crop, fresh)) = to_sow(&farm, field, going, now) else {
                    continue;
                };
                if beds.take_from(&farm, crop.seed, 1, now) == 0 {
                    true
                } else {
                    let kept = kept.map(|(_, sowing)| sowing);
                    sow_one(&mut commands, kept, low, crop, fresh, now);
                    false
                }
            }
            JobKind::Reap { .. } => {
                let Some((_, sowing)) = kept.as_mut() else {
                    continue;
                };
                let Some(crop) = rareicon_world::crop::of(sowing.plant) else {
                    continue;
                };
                sowing.begin_reaping();
                let load = crop.per_tile;
                match sowing.left > 0 && beds.put_in_house(&farm, crop.yields, load, now) == 0 {
                    true => {
                        sowing.one_reaped();
                        sowing.reaped
                    }
                    false => true,
                }
            }
            JobKind::Fell { .. } | JobKind::Mine { .. } | JobKind::Fish { .. } => continue,
        };
        if stood_down {
            commands.entity(work.body).remove::<Job>();
        }
    }
}

/// One more tile of the field at `low` sown with `crop`, going on with the
/// sowing in `kept` unless it is `fresh`.
fn sow_one(
    commands: &mut Commands,
    kept: Option<Mut<Sown>>,
    low: IVec2,
    crop: &Crop,
    fresh: bool,
    now: WorldTime,
) {
    let first = Sown {
        field: low,
        plant: crop.plant,
        at: now,
        tiles: 1,
        left: 0,
        reaped: false,
    };
    match (kept, fresh) {
        (Some(mut sowing), false) => sowing.tiles += 1,
        (Some(mut sowing), true) => *sowing = first,
        (None, _) => {
            commands.spawn(first);
        }
    }
}

/// A player's hand at a field, by what the field wants: a seed out of their
/// bag, or a tile reaped, half of it theirs and the rest the farm's. A field
/// that wants neither, or a bag with no seed, is left as it was.
#[allow(clippy::too_many_arguments)]
fn lend_a_hand(
    mut commands: Commands,
    hours: Res<Hours>,
    mut hands: MessageReader<Hand>,
    mut beds: ResMut<Beds>,
    fields: Query<&Field>,
    mut sown: Query<&mut Sown>,
    mut bags: Query<(&ControlledBy, &mut Carrying), With<Driven>>,
    mut reaped: MessageWriter<Reaped>,
) {
    let now = hours.0;
    for hand in hands.read() {
        let Some(field) = fields.iter().find(|field| field.holds(hand.tile)) else {
            continue;
        };
        let Some(farm) = field.farmhouse() else {
            continue;
        };
        let mut kept = sown.iter_mut().find(|sowing| sowing.field == field.low);
        let (node, items) = match (hand.deed, wants(&farm, field, kept.as_deref(), now)) {
            (Deed::Till, Wants::Sow { .. }) => {
                let Some((crop, fresh)) = to_sow(&farm, field, kept.as_deref(), now) else {
                    continue;
                };
                let seeded = bags
                    .iter_mut()
                    .find(|(by, _)| by.owner == hand.link)
                    .is_some_and(|(_, mut bag)| {
                        bag.spend_one(|held| held.item == Item::Thing(crop.seed))
                    });
                if !seeded {
                    continue;
                }
                sow_one(&mut commands, kept, field.low, crop, fresh, now);
                (SOWING, Vec::new())
            }
            (Deed::Harvest, Wants::Reap { .. }) => {
                let Some(sowing) = kept.as_mut() else {
                    continue;
                };
                let Some(crop) = rareicon_world::crop::of(sowing.plant) else {
                    continue;
                };
                sowing.begin_reaping();
                if sowing.left == 0 {
                    continue;
                }
                sowing.one_reaped();
                let theirs = crop.per_tile.div_ceil(2);
                beds.put_in_house(&farm, crop.yields, crop.per_tile - theirs, now);
                (REAPING, vec![(crop.yields, theirs)])
            }
            _ => continue,
        };
        reaped.write(Reaped {
            link: hand.link,
            earned: Earned::Practised {
                node,
                times: 1,
                items,
            },
            tile: hand.tile,
            at: hand.at,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rareicon_world::clock::DAYS_IN_YEAR;
    use rareicon_world::items::item::GRAIN;

    use crate::job::JobKind;

    /// The first year from the third whose crop for `farm`'s first field is
    /// wheat, as days to its start.
    fn a_wheat_year(farm: &House) -> f64 {
        let field = rareicon_world::farming::fields_of(farm)[0].clone();
        let field = Field {
            farm: farm.id,
            low: field.low,
            size: field.size,
            nth: 0,
        };
        (2..12)
            .map(|years| f64::from(DAYS_IN_YEAR) * f64::from(years))
            .find(|start| {
                this_years(farm, &field, WorldTime::from_days(*start))
                    .is_some_and(|crop| crop.plant == rareicon_world::items::item::WHEAT)
            })
            .expect("a year the farm grows wheat")
    }

    fn tick(app: &mut App) {
        for _ in 0..=LOOKS_EVERY {
            app.world_mut()
                .resource_mut::<Time<Fixed>>()
                .advance_by(std::time::Duration::from_secs_f32(0.05));
            app.world_mut().run_schedule(FixedUpdate);
        }
    }

    /// A farm with seed sows its field on a spring day, and in summer reaps
    /// it for more grain than it sowed.
    #[test]
    fn a_field_sown_in_spring_is_reaped_in_summer() {
        let farm = rareicon_world::structures::houses()
            .find(rareicon_world::farming::farms)
            .expect("a farm with a field");
        let ground = rareicon_world::farming::fields_of(&farm)[0].clone();
        let start = a_wheat_year(&farm);
        let year = |day: f64| WorldTime::from_days(start + day);
        let spring = year(0.4);
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<Time<Fixed>>()
            .insert_resource(Hours(spring))
            .init_resource::<Beds>()
            .add_plugins(FarmPlugin);
        app.world_mut().spawn(Field {
            farm: farm.id,
            low: ground.low,
            size: ground.size,
            nth: 0,
        });
        let before = {
            let mut beds = app.world_mut().resource_mut::<Beds>();
            beds.put_in_house(&farm, GRAIN, 40, spring);
            beds.held_in(&farm, GRAIN, spring)
        };
        tick(&mut app);
        let sown = *app
            .world_mut()
            .query::<&Sown>()
            .single(app.world())
            .expect("the field was sown");
        assert!(sown.tiles > 0 && !sown.reaped);
        let left = app
            .world_mut()
            .resource_mut::<Beds>()
            .held_in(&farm, GRAIN, spring);
        assert_eq!(left, before - sown.tiles as u16, "seed not taken");

        let summer = year(7.0);
        app.insert_resource(Hours(summer));
        for _ in 0..4 {
            tick(&mut app);
        }
        let reaped = *app
            .world_mut()
            .query::<&Sown>()
            .single(app.world())
            .expect("still the one sowing");
        assert!(reaped.reaped, "never reaped: {reaped:?}");
        let after = app
            .world_mut()
            .resource_mut::<Beds>()
            .held_in(&farm, GRAIN, summer);
        assert!(after > before, "reaped {after} after sowing from {before}");

        // Not sown again the same year.
        tick(&mut app);
        assert_eq!(
            app.world_mut().query::<&Sown>().iter(app.world()).count(),
            1
        );
    }

    /// A world with one wheat field, its bag holding `seed` grain, and the
    /// link and body of a player beside it.
    fn at_the_field(seed: u16) -> (App, Entity, Entity, Field, WorldTime) {
        let farm = rareicon_world::structures::houses()
            .find(rareicon_world::farming::farms)
            .expect("a farm with a field");
        let ground = rareicon_world::farming::fields_of(&farm)[0].clone();
        let field = Field {
            farm: farm.id,
            low: ground.low,
            size: ground.size,
            nth: 0,
        };
        let spring = WorldTime::from_days(a_wheat_year(&farm) + 0.4);
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<Time<Fixed>>()
            .insert_resource(Hours(spring))
            .init_resource::<Beds>()
            .add_plugins(FarmPlugin);
        app.add_message::<Hand>();
        app.world_mut().spawn(field);
        let link = app.world_mut().spawn_empty().id();
        let mut bag = Carrying::default();
        if seed > 0 {
            assert!(bag.take_in(rareicon_world::items::Stack::new(Item::Thing(GRAIN), seed)));
        }
        let body = app
            .world_mut()
            .spawn((
                ControlledBy {
                    owner: link,
                    lifetime: default(),
                },
                Driven,
                bag,
            ))
            .id();
        (app, link, body, field, spring)
    }

    fn lend(app: &mut App, link: Entity, deed: Deed, field: &Field) {
        app.world_mut().write_message(Hand {
            link,
            deed,
            tile: field.low,
            at: Vec2::ZERO,
        });
        app.update();
    }

    fn pay_of(app: &App) -> Vec<Earned> {
        let messages = app.world().resource::<Messages<Reaped>>();
        messages
            .iter_current_update_messages()
            .map(|reap| reap.earned.clone())
            .collect()
    }

    /// A player's seed and hoe sow a tile of a farm's field, and pay for it.
    #[test]
    fn a_hand_sows_a_tile_from_its_own_bag() {
        let (mut app, link, body, field, _) = at_the_field(2);
        lend(&mut app, link, Deed::Till, &field);
        let sown = *app
            .world_mut()
            .query::<&Sown>()
            .single(app.world())
            .expect("sown by hand");
        assert_eq!(sown.tiles, 1);
        let bag = app.world().get::<Carrying>(body).unwrap();
        assert_eq!(bag.count(|held| held.item == Item::Thing(GRAIN)), 1);
        assert!(matches!(
            pay_of(&app).as_slice(),
            [Earned::Practised { node: SOWING, .. }]
        ));
    }

    #[test]
    fn a_hand_with_no_seed_sows_nothing() {
        let (mut app, link, _, field, _) = at_the_field(0);
        lend(&mut app, link, Deed::Till, &field);
        assert!(
            app.world_mut()
                .query::<&Sown>()
                .iter(app.world())
                .next()
                .is_none()
        );
        assert!(pay_of(&app).is_empty());
    }

    /// A ripe tile reaped by hand pays the hand half, and the farm the rest,
    /// and the field is drawn a tile further along.
    #[test]
    fn a_hand_reaps_a_ripe_tile_for_half_of_it() {
        let (mut app, link, _, field, spring) = at_the_field(0);
        let wheat = rareicon_world::crop::of(rareicon_world::items::item::WHEAT).expect("wheat");
        app.world_mut().spawn(Sown {
            field: field.low,
            plant: wheat.plant,
            at: spring,
            tiles: 3,
            left: 0,
            reaped: false,
        });
        app.insert_resource(Hours(WorldTime::from_days(spring.days() + 7.0)));
        lend(&mut app, link, Deed::Harvest, &field);
        let sown = *app
            .world_mut()
            .query::<&Sown>()
            .single(app.world())
            .expect("the one sowing");
        assert_eq!((sown.left, sown.reaped), (2, false));
        let paid = pay_of(&app);
        let [Earned::Practised { node, items, .. }] = paid.as_slice() else {
            panic!("reaped for no work");
        };
        assert_eq!(*node, REAPING);
        assert_eq!(*items, [(wheat.yields, wheat.per_tile.div_ceil(2))]);
    }

    /// A farmer up and about is given its field to sow, walks the rows, and
    /// sows it a seed a spot from the farmhouse's stores.
    #[test]
    fn a_farmer_walks_the_rows_sowing_seed_from_the_farmhouse() {
        use crate::route::Headway;
        use mmorpg_net::dim2::{Position, Storey, Velocity};
        let farm = rareicon_world::structures::houses()
            .find(rareicon_world::farming::farms)
            .expect("a farm with a field");
        let ground = rareicon_world::farming::fields_of(&farm)[0].clone();
        let farmer = rareicon_world::villagers::villagers()
            .iter()
            .find(|villager| villager.works_in == Some(farm.id))
            .expect("the farm's farmer")
            .clone();
        let spring = WorldTime::from_days(a_wheat_year(&farm) + 0.4);
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_plugins(crate::route::RoutePlugin)
            .init_resource::<crate::ground::Ground>()
            .init_resource::<Time<Fixed>>()
            .insert_resource(Hours(spring))
            .init_resource::<Beds>()
            .add_plugins((
                crate::navigate::NavPlugin,
                crate::job::JobPlugin,
                FarmPlugin,
            ));
        app.world_mut().spawn(Field {
            farm: farm.id,
            low: ground.low,
            size: ground.size,
            nth: 0,
        });
        let tile = rareicon_world::TILE_SIZE as f32;
        let start = (ground.low.as_vec2() + Vec2::new(0.5, -1.0)) * tile;
        let body = app
            .world_mut()
            .spawn((
                Lives(farmer),
                mmorpg_net::dim2::Wearing(rareicon_world::items::Wardrobe::default()),
                Position(start),
                Velocity(Vec2::ZERO),
                Storey::GROUND,
                Headway::default(),
            ))
            .id();
        let before = {
            let mut beds = app.world_mut().resource_mut::<Beds>();
            beds.put_in_house(&farm, GRAIN, 40, spring);
            beds.held_in(&farm, GRAIN, spring)
        };
        tick(&mut app);
        let job = app
            .world()
            .get::<Job>(body)
            .expect("given the field to sow");
        assert!(matches!(job.kind(), JobKind::Sow { .. }));
        assert!(
            crate::tools::holds_tool(
                app.world().get::<mmorpg_net::dim2::Wearing>(body).unwrap(),
                Deed::Till
            ),
            "sent to sow with no hoe"
        );
        for _ in 0..8 {
            tick(&mut app);
        }
        let sown = *app
            .world_mut()
            .query::<&Sown>()
            .single(app.world())
            .expect("sown as it was walked");
        assert!(sown.tiles >= 2 && !sown.reaped, "{sown:?}");
        let left = app
            .world_mut()
            .resource_mut::<Beds>()
            .held_in(&farm, GRAIN, spring);
        assert_eq!(u32::from(before - left), sown.tiles, "a seed a tile");
    }
}
