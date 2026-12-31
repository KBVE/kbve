//! A part held out of the bag over the ship snaps to the mount it is pointed
//! at, drawn there in glass: green where it fits, amber where it leaves the
//! ship short of power, red where it does not go. Let go, it is fitted.

use bevy::camera::primitives::Aabb;
use bevy::camera::visibility::VisibilityRange;
use bevy::light::{NotShadowCaster, NotShadowReceiver};
use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use kbve_i18n::I18n;
use kbve_registry::fit::Misfit;

use super::board::named;
use super::{MILLI, Ships, Sockets, label, module, mount};
use crate::actors::camera::Eye;
use crate::actors::people::Player;
use crate::craft::landing::glass;
use crate::items::cooking::Galley;
use crate::items::kinds::{Item, ItemDefs};
use crate::items::loose::LetFall;
use crate::ui::inventory::Outside;
use crate::ui::language::keys::board as words;

/// Metres off the pointer's line a mount's middle may be and still be
/// snapped to.
const SNAP: f32 = 1.0;

pub struct SnapPlugin;

impl Plugin for SnapPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Snapped>()
            .add_message::<Put>()
            .add_systems(Startup, glaze)
            .add_systems(
                Update,
                (put, snap, ghost)
                    .chain()
                    .after(super::show)
                    .in_set(crate::base::Phase::React),
            );
    }
}

/// How a part would stand at a mount.
#[derive(Clone, Debug, PartialEq)]
pub enum Stands {
    Fits,
    /// It goes there, and leaves the ship without the power to fly.
    Short(String),
    Refused(String),
}

/// The mount a held part is snapped to, and how it would stand there.
#[derive(Clone, Debug, PartialEq)]
pub struct Aim {
    pub mount: String,
    pub stands: Stands,
}

#[derive(Resource, Default)]
pub struct Snapped(pub Option<Aim>);

/// A part let go of where it snapped.
#[derive(Message, Clone, Debug)]
pub struct Put {
    pub item: Item,
    pub mount: String,
}

#[derive(Resource)]
struct Glass {
    fits: Handle<StandardMaterial>,
    short: Handle<StandardMaterial>,
    refused: Handle<StandardMaterial>,
}

impl Glass {
    fn of(&self, stands: &Stands) -> &Handle<StandardMaterial> {
        match stands {
            Stands::Fits => &self.fits,
            Stands::Short(_) => &self.short,
            Stands::Refused(_) => &self.refused,
        }
    }
}

/// On a mesh of the preview.
#[derive(Component)]
pub(super) struct Ghost;

fn glaze(mut commands: Commands, mut materials: ResMut<Assets<StandardMaterial>>) {
    commands.insert_resource(Glass {
        fits: materials.add(glass(0.3, 1.0, 0.55)),
        short: materials.add(glass(1.0, 0.7, 0.2)),
        refused: materials.add(glass(1.0, 0.3, 0.25)),
    });
}

/// How `item` would stand at `mount`.
fn stands(ships: &Ships, defs: &ItemDefs, menu: &I18n, mount: &str, item: &Item) -> Stands {
    let at = label(mount);
    match ships.would_fit(mount, &item.key, item.wear as f32 / MILLI) {
        Ok(None) => Stands::Fits,
        Ok(Some(why)) => Stands::Short(why),
        Err(Misfit::MountTaken { .. }) => {
            Stands::Refused(menu.fmt(words::TAKEN, &[("mount", &at)]))
        }
        Err(Misfit::WrongPlace { .. }) => {
            let name = named(defs, &item.key);
            Stands::Refused(menu.fmt(words::WRONG_PLACE, &[("mount", &at), ("part", &name)]))
        }
        Err(why) => Stands::Refused(menu.fmt(words::REFUSED, &[("mount", &at), ("why", &why)])),
    }
}

/// Of the mounts within [`SNAP`] of the pointer's line (each with how far
/// off it is), the nearest that takes the part, or else the nearest.
fn pick(seen: impl Iterator<Item = (Aim, f32)>) -> Option<Aim> {
    let refused = |aim: &Aim| matches!(aim.stands, Stands::Refused(_));
    seen.filter(|(_, off)| *off <= SNAP)
        .min_by(|(a, near), (b, far)| {
            refused(a)
                .cmp(&refused(b))
                .then(near.total_cmp(far))
                .then_with(|| a.mount.cmp(&b.mount))
        })
        .map(|(aim, _)| aim)
}

/// Metres `point` is off the line `ray` goes along.
fn off(ray: Ray3d, point: Vec3) -> f32 {
    let along = (point - ray.origin).dot(*ray.direction).max(0.0);
    ray.get_point(along).distance(point)
}

type Parts<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static Mesh3d,
        &'static GlobalTransform,
        &'static Aabb,
        Option<&'static VisibilityRange>,
    ),
    Without<Ghost>,
>;

/// The part held over the ship snapped to a mount aboard within reach.
#[allow(clippy::too_many_arguments)]
fn snap(
    outside: Res<Outside>,
    ships: Res<Ships>,
    sockets: Res<Sockets>,
    (defs, menu): (Res<ItemDefs>, Res<I18n>),
    mut snapped: ResMut<Snapped>,
    mut galley: ResMut<Galley>,
    window: Query<&Window, With<PrimaryWindow>>,
    eye: Query<(&Camera, &GlobalTransform), With<Eye>>,
    player: Query<&GlobalTransform, With<Player>>,
    children: Query<&Children>,
    parts: Parts,
) {
    let aim = || {
        let item = outside.0.as_ref()?;
        module(&item.key)?;
        let (camera, from) = eye.single().ok()?;
        let cursor = crate::actors::select::cursor(window.single().ok()?)?;
        let ray = camera.viewport_to_world(from, cursor).ok()?;
        let at = player.single().ok()?.translation();
        pick(sockets.pieces.iter().filter_map(|(id, pieces)| {
            if !mount(id)?.inside {
                return None;
            }
            let nearest = pieces
                .iter()
                .flat_map(|&piece| children.iter_descendants(piece))
                .filter_map(|part| parts.get(part).ok())
                .map(|(_, _, place, bounds, _)| place.transform_point(bounds.center.into()))
                .filter(|middle| middle.distance(at) <= super::board::REACH)
                .map(|middle| off(ray, middle))
                .min_by(f32::total_cmp)
                .filter(|off| *off <= SNAP)?;
            let stands = stands(&ships, &defs, &menu, id, item);
            Some((
                Aim {
                    mount: id.clone(),
                    stands,
                },
                nearest,
            ))
        }))
    };
    let aim = aim();
    if snapped.0 == aim {
        return;
    }
    match aim.as_ref().map(|aim| &aim.stands) {
        Some(Stands::Refused(why)) => galley.say(why.clone(), true),
        Some(Stands::Short(why)) => galley.say(menu.fmt(words::WOULD_SHORT, &[("why", why)]), true),
        _ => {}
    }
    snapped.0 = aim;
}

/// The snapped mount's own pieces drawn again in glass, under each so they
/// ride with the ship.
fn ghost(
    mut commands: Commands,
    snapped: Res<Snapped>,
    glass: Res<Glass>,
    sockets: Res<Sockets>,
    children: Query<&Children>,
    parts: Parts,
    ghosts: Query<Entity, With<Ghost>>,
) {
    if !snapped.is_changed() {
        return;
    }
    for ghost in &ghosts {
        commands.entity(ghost).despawn();
    }
    let Some(aim) = &snapped.0 else {
        return;
    };
    let pieces = sockets.pieces.get(&aim.mount).into_iter().flatten();
    for (part, mesh, _, _, range) in pieces
        .flat_map(|&piece| children.iter_descendants(piece))
        .filter_map(|part| parts.get(part).ok())
    {
        let mut ghost = commands.spawn((
            Ghost,
            mesh.clone(),
            MeshMaterial3d(glass.of(&aim.stands).clone()),
            // An empty mount's pieces are hidden, and what is under them.
            Visibility::Visible,
            NotShadowCaster,
            NotShadowReceiver,
            ChildOf(part),
        ));
        if let Some(range) = range {
            ghost.insert(range.clone());
        }
    }
}

/// A part let go of goes in where it snapped, or falls if it no longer may.
fn put(
    mut puts: MessageReader<Put>,
    defs: Res<ItemDefs>,
    menu: Res<I18n>,
    mut ships: ResMut<Ships>,
    mut galley: ResMut<Galley>,
    mut fallen: MessageWriter<LetFall>,
) {
    for Put { item, mount } in puts.read() {
        let name = named(&defs, &item.key);
        match ships.fit_in(mount, &item.key, item.wear as f32 / MILLI) {
            Ok(()) => {
                let (words, warn) = ships.fitted(&name, &menu);
                galley.say(words, warn);
            }
            Err(why) => {
                galley.say(
                    menu.fmt(words::NO_FIT, &[("part", &name), ("why", &why)]),
                    true,
                );
                fallen.write(LetFall(item.clone()));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fresh() -> Ships {
        Ships::of(Default::default())
    }

    fn stands(ships: &Ships, mount: &str, item: &Item) -> Stands {
        let menu = crate::ui::language::words("en");
        super::stands(ships, &ItemDefs::default(), &menu, mount, item)
    }

    #[test]
    fn a_part_stands_green_only_at_a_free_mount_that_takes_it() {
        let mut ships = fresh();
        let berth = Item::new("ship-berth");
        let refused = |stands| matches!(stands, Stands::Refused(_));
        assert!(refused(stands(&ships, "berth-fore", &berth)), "taken");
        ships.take_out("berth-fore");
        assert_eq!(stands(&ships, "berth-fore", &berth), Stands::Fits);
        ships.take_out("galley");
        assert!(refused(stands(&ships, "galley", &berth)), "not a berth's");
        assert!(ships.at("berth-fore").is_none(), "only tried");
    }

    #[test]
    fn a_part_the_ship_cannot_power_is_shown_short() {
        let mut ships = fresh();
        ships.take_out("core");
        ships.take_out("galley");
        assert!(matches!(
            stands(&ships, "galley", &Item::new("galley-hob")),
            Stands::Short(_)
        ));
    }

    #[test]
    fn it_snaps_to_the_nearest_that_takes_it_and_else_the_nearest() {
        let aim = |mount: &str, stands| Aim {
            mount: mount.into(),
            stands,
        };
        let no = || Stands::Refused("no".into());
        let picked = |seen: Vec<(Aim, f32)>| pick(seen.into_iter()).map(|aim| aim.mount);
        let free = picked(vec![
            (aim("a", no()), 0.1),
            (aim("b", Stands::Fits), 0.8),
            (aim("c", Stands::Fits), 0.6),
        ]);
        assert_eq!(free.as_deref(), Some("c"));
        let none = picked(vec![(aim("a", no()), 0.7), (aim("b", no()), 0.2)]);
        assert_eq!(none.as_deref(), Some("b"));
        assert_eq!(picked(vec![(aim("a", Stands::Fits), SNAP + 0.1)]), None);
    }

    #[test]
    fn what_is_behind_the_eye_is_not_on_its_line() {
        let ray = Ray3d::new(Vec3::ZERO, Dir3::NEG_Z);
        assert!((off(ray, Vec3::new(0.5, 0.0, -4.0)) - 0.5).abs() < 1e-5);
        assert!((off(ray, Vec3::new(0.0, 0.0, 3.0)) - 3.0).abs() < 1e-5);
    }

    #[test]
    fn a_part_let_go_is_fitted_as_worn_and_one_refused_falls() {
        let mut ships = fresh();
        ships.take_out("berth-fore");
        let mut app = App::new();
        app.insert_resource(ships)
            .init_resource::<Galley>()
            .init_resource::<ItemDefs>()
            .insert_resource(crate::ui::language::words("en"))
            .add_message::<Put>()
            .add_message::<LetFall>()
            .add_systems(Update, put);
        let mut berth = Item::new("ship-berth");
        berth.wear = 400;
        for _ in 0..2 {
            app.world_mut().write_message(Put {
                item: berth.clone(),
                mount: "berth-fore".into(),
            });
        }
        app.update();
        let ships = app.world().resource::<Ships>();
        assert_eq!(ships.at("berth-fore"), Some(("ship-berth", 0.4)));
        assert_eq!(app.world().resource::<Messages<LetFall>>().len(), 1);
    }

    #[test]
    fn an_empty_mounts_pieces_show_in_glass_until_it_is_let_be() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<Assets<StandardMaterial>>()
            .init_resource::<Snapped>()
            .add_systems(Startup, glaze)
            .add_systems(Update, ghost);
        let piece = app.world_mut().spawn(Visibility::Hidden).id();
        let part = app
            .world_mut()
            .spawn((
                Mesh3d::default(),
                GlobalTransform::default(),
                Aabb::default(),
                ChildOf(piece),
            ))
            .id();
        let mut sockets = Sockets::default();
        sockets.pieces.insert("berth-fore".into(), vec![piece]);
        app.insert_resource(sockets);
        let aim = |stands| {
            Some(Aim {
                mount: "berth-fore".into(),
                stands,
            })
        };
        let mut ghosts = app
            .world_mut()
            .query_filtered::<(&ChildOf, &Visibility, &MeshMaterial3d<StandardMaterial>), With<Ghost>>();
        let mut drawn = |aim| {
            app.world_mut().resource_mut::<Snapped>().0 = aim;
            app.update();
            let all: Vec<_> = ghosts
                .iter(app.world())
                .map(|(on, seen, glass)| (on.parent(), *seen, glass.0.id()))
                .collect();
            all
        };
        let green = drawn(aim(Stands::Fits));
        assert_eq!(green.len(), 1);
        assert_eq!((green[0].0, green[0].1), (part, Visibility::Visible));
        let red = drawn(aim(Stands::Refused("no".into())));
        assert_eq!(red.len(), 1, "one in the other's place, none of a ghost");
        assert_ne!(red[0].2, green[0].2);
        assert!(drawn(None).is_empty());
    }
}
