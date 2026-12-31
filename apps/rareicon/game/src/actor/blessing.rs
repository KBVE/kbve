//! Blessings: the good half of `ailment`. Every number a blessing gives is
//! lent and taken back by the same amount, never restored to a remembered
//! value, so gear changed mid-blessing survives it ending.

use crate::iso::Sprite;
use bevy::prelude::*;

use crate::GameSet;
use crate::actor::ailment::{Afflicted, Condition, Tinted, Ward};
use crate::actor::spell::Spell;
use crate::actor::vitals::{Armor, Dead, Health, Pool};

/// Eleven 64px frames in one row. The art is not in the repository (see
/// `assets/.gitignore`); without it the shield is invisible and still works.
pub(crate) const SHEET: &str = "effects/holy-shield.png";
pub(crate) const FRAME: UVec2 = UVec2::splat(64);
pub(crate) const COLUMNS: u32 = 11;
pub(crate) const ROWS: u32 = 1;
pub(crate) const SHIELD_FRAMES: usize = (COLUMNS * ROWS) as usize;

/// Seconds per shield frame.
pub(crate) const SHIELD_SECONDS: f32 = 0.06;

/// Matches `ailment::OVER_HEAD`: a 64px sigil centred on the body hid it.
pub(crate) const OVER_HEAD: f32 = 38.0;
const SHIELD_Z: f32 = 0.0006;
pub(crate) const SHIELD_SCALE: f32 = 0.6;

/// Real seconds, from the spell registry converted at the current day length,
/// hence a function.
fn shield_seconds() -> f32 {
    Spell::HolyShield.seconds()
}

use rareicon_world::spells::{blessed, shield_armor};

pub use rareicon_world::spells::SHIELD_HEALTH;

pub use rareicon_world::spells::WARDED_AGAINST;

const HALLOWED: Color = Color::srgb(1.0, 0.96, 0.78);

#[derive(Event, Message, Debug, Clone, Copy)]
pub struct Bless {
    pub target: Entity,
}

/// Carries what it lent rather than rereading the constants at the end, so a
/// strengthened spell cannot give twelve and take back ten.
#[derive(Component, Debug)]
pub struct Shielded {
    armor: u32,
    health: u32,
    left: Timer,
}

impl Shielded {
    /// Crate-visible so tests elsewhere (`duty::ward_themselves`) can ward a
    /// body without casting.
    pub(crate) fn new() -> Self {
        Self {
            armor: shield_armor(),
            health: SHIELD_HEALTH,
            left: Timer::from_seconds(shield_seconds(), TimerMode::Once),
        }
    }

    pub fn left_seconds(&self) -> f32 {
        self.left.remaining_secs()
    }
}

#[derive(Component, Debug)]
struct Sigil {
    step: usize,
    frame: Timer,
}

#[derive(Resource)]
struct SigilArt {
    sheet: Handle<Image>,
    grid: Handle<TextureAtlasLayout>,
}

pub struct BlessingPlugin;

impl Plugin for BlessingPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<Bless>()
            .add_systems(Startup, load_sigil)
            .add_systems(
                Update,
                (
                    (bestow, expire).chain().in_set(GameSet::Simulate),
                    shine.in_set(GameSet::Present),
                )
                    .chain(),
            );
    }
}

fn load_sigil(
    mut commands: Commands,
    assets: Res<AssetServer>,
    mut grids: ResMut<Assets<TextureAtlasLayout>>,
) {
    commands.insert_resource(SigilArt {
        sheet: assets.load(SHEET),
        grid: grids.add(TextureAtlasLayout::from_grid(
            FRAME, COLUMNS, ROWS, None, None,
        )),
    });
}

/// A second blessing restarts the hour without lending a second set of numbers.
fn bestow(
    mut commands: Commands,
    art: Option<Res<SigilArt>>,
    mut asked: MessageReader<Bless>,
    mut bodies: Query<(
        Option<&mut Shielded>,
        &mut Health,
        Option<&mut Armor>,
        Option<&Dead>,
    )>,
) {
    for blessing in asked.read() {
        let Ok((already, mut health, armor, dead)) = bodies.get_mut(blessing.target) else {
            continue;
        };
        // Nothing here revives the dead; what death costs is undecided.
        if dead.is_some() {
            continue;
        }
        // A downed body is warded but deliberately not got up: that is Heal's
        // job (see `docs/spelldb/holy-shield.mdx`).

        let (now, most) = blessed(health.now(), health.most(), already.is_none());
        health.0 = Pool::at(now, most);
        match already {
            Some(mut already) => {
                already.left.reset();
            }
            None => {
                match armor {
                    Some(mut armor) => armor.lend(shield_armor()),
                    None => {
                        let mut fresh = Armor::default();
                        fresh.lend(shield_armor());
                        commands.entity(blessing.target).insert(fresh);
                    }
                }
                commands.entity(blessing.target).insert((
                    Shielded::new(),
                    Tinted(HALLOWED),
                    Ward(WARDED_AGAINST),
                ));
            }
        }

        commands
            .entity(blessing.target)
            .queue(cleanse_if_weak_enough);
        raise_shield(&mut commands, art.as_deref(), blessing.target);
    }
}

/// A command rather than a query in [`bestow`]: the poison may have been
/// inserted earlier this frame and not be visible yet.
fn cleanse_if_weak_enough(mut body: EntityWorldMut) {
    let Some(mut afflicted) = body.get_mut::<Afflicted>() else {
        return;
    };
    let weak = afflicted
        .course(Condition::Venom)
        .is_some_and(|venom| venom.level <= WARDED_AGAINST);
    if weak {
        afflicted.cure(Condition::Venom);
        if afflicted.is_empty() {
            body.remove::<Afflicted>();
        }
    }
}

fn expire(
    time: Res<Time>,
    mut commands: Commands,
    mut blessed: Query<(
        Entity,
        &mut Shielded,
        &mut Health,
        Option<&mut Armor>,
        Option<&Dead>,
    )>,
) {
    for (who, mut shield, mut health, armor, dead) in &mut blessed {
        // A corpse keeps nothing, the same rule `ailment::fester` follows.
        let over = shield.left.tick(time.delta()).is_finished() || dead.is_some();
        if !over {
            continue;
        }
        if let Some(mut armor) = armor {
            armor.take_back(shield.armor);
        }
        health.narrow(shield.health);
        commands.entity(who).remove::<(Shielded, Tinted, Ward)>();
    }
}

fn raise_shield(commands: &mut Commands, art: Option<&SigilArt>, body: Entity) {
    let Some(art) = art else {
        return;
    };
    let sigil = commands
        .spawn((
            Sigil {
                step: 0,
                frame: Timer::from_seconds(SHIELD_SECONDS, TimerMode::Repeating),
            },
            Sprite {
                image: art.sheet.clone(),
                texture_atlas: Some(TextureAtlas {
                    layout: art.grid.clone(),
                    index: 0,
                }),
                ..default()
            },
            Transform::from_xyz(0.0, OVER_HEAD, SHIELD_Z).with_scale(Vec3::splat(SHIELD_SCALE)),
            Visibility::Inherited,
        ))
        .id();
    commands.entity(body).add_child(sigil);
}

fn shine(
    time: Res<Time>,
    mut commands: Commands,
    mut sigils: Query<(Entity, &mut Sigil, &mut Sprite)>,
) {
    for (entity, mut sigil, mut sprite) in &mut sigils {
        if !sigil.frame.tick(time.delta()).is_finished() {
            continue;
        }
        sigil.step += 1;
        if sigil.step >= SHIELD_FRAMES {
            commands.entity(entity).despawn();
            continue;
        }
        if let Some(atlas) = sprite.texture_atlas.as_mut() {
            atlas.index = sigil.step;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::actor::ailment::Ward;
    use crate::actor::vitals::{Hurt, Struck, strike};

    fn chapel(health: u32, worn: u32) -> (App, Entity) {
        let mut app = App::new();
        app.init_resource::<Time>();
        app.add_message::<Bless>()
            .add_systems(Update, (bestow, expire).chain());
        // Points in, pool units out. See `stats::SCALE`.
        let who = app
            .world_mut()
            .spawn((
                Health::new(health * crate::actor::stats::SCALE),
                Armor::new(worn * crate::actor::stats::SCALE),
            ))
            .id();
        (app, who)
    }

    /// Both halves asserted: either alone passes with the rule removed.
    #[test]
    fn a_ward_armours_the_fallen_without_getting_them_up() {
        use crate::actor::downed::Downed;

        let (mut app, who) = chapel(40, 0);
        app.world_mut()
            .entity_mut(who)
            .insert(Downed::at(rareicon_world::WorldTime::default()));

        app.world_mut().write_message(Bless { target: who });
        app.update();

        assert!(
            app.world().entity(who).contains::<Shielded>(),
            "a body on the ground could not be warded"
        );
        assert!(
            app.world().entity(who).get::<Armor>().unwrap().total() > 0,
            "the ward lent no armour to somebody who needs it most"
        );
        assert!(
            app.world().entity(who).contains::<Downed>(),
            "a ward got somebody off the ground, which is Heal's job"
        );
    }

    /// Steps small enough that a timer cannot be stepped clean over.
    fn wait(app: &mut App, seconds: f32) {
        let step = 0.1;
        let mut left = seconds;
        while left > 0.0 {
            app.world_mut()
                .resource_mut::<Time>()
                .advance_by(std::time::Duration::from_secs_f32(step));
            app.update();
            left -= step;
        }
    }

    #[test]
    fn a_blessing_lends_and_gives_back_exactly_what_it_lent() {
        let (mut app, who) = chapel(20, 3);
        app.world_mut().write_message(Bless { target: who });
        app.update();

        {
            let body = app.world().entity(who);
            let armor = body.get::<Armor>().unwrap();
            assert_eq!(
                armor.total(),
                3 * crate::actor::stats::SCALE + shield_armor(),
                "the armour was not lent"
            );
            let health = body.get::<Health>().unwrap();
            assert_eq!(
                health.most(),
                20 * crate::actor::stats::SCALE + SHIELD_HEALTH
            );
        }

        wait(&mut app, shield_seconds() + 1.0);

        let body = app.world().entity(who);
        assert_eq!(
            body.get::<Armor>().unwrap().total(),
            3 * crate::actor::stats::SCALE,
            "the blessing kept some of the armour it lent"
        );
        assert_eq!(
            body.get::<Health>().unwrap().most(),
            20 * crate::actor::stats::SCALE
        );
        assert!(!body.contains::<Shielded>(), "the hour never ended");
        assert!(!body.contains::<Ward>(), "the ward outlived the blessing");
    }

    #[test]
    fn armour_put_on_during_the_blessing_survives_it_ending() {
        let (mut app, who) = chapel(20, 1);
        app.world_mut().write_message(Bless { target: who });
        app.update();

        app.world_mut()
            .entity_mut(who)
            .insert(Armor::new(6))
            .get_mut::<Armor>()
            .unwrap()
            .lend(shield_armor());

        wait(&mut app, shield_seconds() + 1.0);
        assert_eq!(
            app.world().entity(who).get::<Armor>().unwrap().total(),
            6,
            "the breastplate went with the blessing"
        );
    }

    #[test]
    fn a_hurt_body_loses_nothing_more_when_the_ceiling_comes_down() {
        // Narrowing clamps rather than subtracting.
        let (mut app, who) = chapel(20, 0);
        app.world_mut()
            .entity_mut(who)
            .get_mut::<Health>()
            .unwrap()
            .take(18 * crate::actor::stats::SCALE);

        app.world_mut().write_message(Bless { target: who });
        app.update();
        let after_cast = app.world().entity(who).get::<Health>().unwrap().now();
        assert_eq!(
            after_cast,
            2 * crate::actor::stats::SCALE + SHIELD_HEALTH + rareicon_world::spells::shield_mends()
        );

        wait(&mut app, shield_seconds() + 1.0);
        let body = app.world().entity(who);
        let health = body.get::<Health>().unwrap();
        assert_eq!(health.most(), 20 * crate::actor::stats::SCALE);
        assert_eq!(
            health.now(),
            after_cast.min(20 * crate::actor::stats::SCALE),
            "the ceiling coming down took more than the room it lent"
        );
    }

    #[test]
    fn a_second_blessing_restarts_the_hour_without_stacking_it() {
        let (mut app, who) = chapel(20, 0);
        app.world_mut().write_message(Bless { target: who });
        app.update();
        let once = app.world().entity(who).get::<Armor>().unwrap().total();

        wait(&mut app, 5.0);
        app.world_mut().write_message(Bless { target: who });
        app.update();

        let body = app.world().entity(who);
        assert_eq!(
            body.get::<Armor>().unwrap().total(),
            once,
            "two blessings lent two sets of armour"
        );
        assert_eq!(
            body.get::<Health>().unwrap().most(),
            20 * crate::actor::stats::SCALE + SHIELD_HEALTH
        );
        assert!(
            body.get::<Shielded>().unwrap().left_seconds() > shield_seconds() - 1.0,
            "the second blessing did not restart the hour"
        );
    }

    #[test]
    fn the_armour_it_lends_blunts_a_blow_without_stopping_it() {
        let mut app = App::new();
        app.init_resource::<Time>();
        app.add_message::<Bless>()
            .add_message::<Hurt>()
            .add_message::<Struck>()
            .add_message::<crate::actor::vitals::Died>()
            .add_systems(Update, (bestow, strike).chain());
        let who = app.world_mut().spawn((Health::new(40), Armor::new(0))).id();

        app.world_mut().write_message(Bless { target: who });
        app.update();
        let before = app.world().entity(who).get::<Health>().unwrap().now();

        app.world_mut().write_message(Hurt {
            target: who,
            amount: 3,
            from: None,
            guarded: false,
            soaked: true,
        });
        app.update();

        let after = app.world().entity(who).get::<Health>().unwrap().now();
        assert_eq!(
            before - after,
            1,
            "a blow through ten armour should be worn down to one, not {}",
            before - after
        );
    }

    #[test]
    fn a_corpse_keeps_nothing() {
        let (mut app, who) = chapel(20, 2);
        app.world_mut().write_message(Bless { target: who });
        app.update();

        app.world_mut().entity_mut(who).insert(Dead);
        app.update();

        let body = app.world().entity(who);
        assert!(!body.contains::<Shielded>(), "a corpse is still blessed");
        assert_eq!(
            body.get::<Armor>().unwrap().total(),
            2 * crate::actor::stats::SCALE
        );
    }
}
