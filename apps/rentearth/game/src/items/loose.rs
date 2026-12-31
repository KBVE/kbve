//! Things lying loose: an item let go off every panel of the bag's screen
//! falls at the player's feet, and the pan can be set down where a preview
//! shows (T with it out; the wheel turns it, a click puts it there, right
//! click or Esc gives up). A loose thing clicked within reach is picked up.

use avian3d::prelude::{
    Collider, ColliderDensity, CollisionLayers, LayerMask, RigidBody, SpatialQuery,
    SpatialQueryFilter,
};
use bevy::ecs::system::SystemParam;
use bevy::input::InputSystems;
use bevy::input::mouse::AccumulatedMouseScroll;
use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use bevy::world_serialization::WorldAssetRoot;

use crate::actors::camera::Eye;
use crate::actors::model::Weapon;
use crate::actors::people::Player;
use crate::actors::select::{Pointed, Press};
use crate::items::cooking::{
    Galley, Holding, PAN_ITEM, PAN_SCENE, REACH, Taken, count, put_away, take,
};
use crate::items::inventory::{Bag, stow};
use crate::items::kinds::{Item, ItemDefs};
use crate::places::scene::pieces::Part;
use crate::places::solid::Layer;
use crate::world::ocean::buoyancy::Buoyant;
use crate::world::ocean::waves;
use crate::world::terrain::shore::Shore;

/// Radians a notch of the wheel turns the preview.
const NOTCH: f32 = 0.26;
/// The steepest a surface may be and still have something set on it: the
/// least its normal's rise.
const FLAT: f32 = 0.8;
/// A pan's size, as the bake has it: its middle at the origin, the handle
/// out along +z.
const PAN_RADIUS: f32 = 0.197;
const PAN_DEEP: f32 = 0.058;
/// Where about the player things let go of fall, nearest first: metres
/// out and radians round from ahead; and how far apart two must lie.
const SPOTS: [(f32, f32); 10] = [
    (0.55, 0.0),
    (0.55, 0.6),
    (0.55, -0.6),
    (0.55, 1.2),
    (0.55, -1.2),
    (0.95, 0.0),
    (0.95, 0.4),
    (0.95, -0.4),
    (0.95, 0.8),
    (0.95, -0.8),
];
const APART: f32 = 0.42;
/// Anything else lies as a small bundle this size.
const BUNDLE: Vec3 = Vec3::new(0.24, 0.16, 0.18);
/// A bundle's kg/m³: light enough to ride high.
const BUNDLE_DENSITY: f32 = 450.0;

pub struct LoosePlugin;

impl Plugin for LoosePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Placing>()
            .add_message::<LetFall>()
            .add_message::<Shed>()
            .add_systems(PreUpdate, steer.after(InputSystems))
            .add_systems(
                Update,
                (aim, set_down, fall, shed, pick_up)
                    .chain()
                    .in_set(crate::base::Phase::React),
            );
    }
}

/// An item let go of: it falls in front of the player.
#[derive(Message, Clone, Debug)]
pub struct LetFall(pub Item);

/// An item dropped on the ground at `at`, as from a body that fell there.
#[derive(Message, Clone, Debug)]
pub struct Shed {
    pub item: Item,
    pub at: Vec3,
}

/// On a thing lying loose: what it is.
#[derive(Component, Clone, Debug)]
pub struct Loose(pub Item);

/// The pan being set down: where the preview stands and on what, whether it
/// may go there, and the turn the wheel has given it.
#[derive(Resource, Default)]
struct Placing {
    on: bool,
    yaw: f32,
    spot: Option<(Transform, Option<Entity>)>,
    fits: bool,
    put: bool,
    ghost: Option<(Entity, Handle<StandardMaterial>)>,
}

/// T starts and stops setting the pan down; while it is up the wheel turns
/// the preview, a click puts it there, and right click or Esc gives up. Its
/// clicks and scroll are its own, so the camera and the selection never see
/// them.
fn steer(
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut buttons: ResMut<ButtonInput<MouseButton>>,
    mut scroll: ResMut<AccumulatedMouseScroll>,
    mut placing: ResMut<Placing>,
    open: Res<crate::ui::inventory::Open>,
    player: Query<Has<Holding>, With<Player>>,
) {
    let holding = player.single().unwrap_or(false);
    if open.0 || !holding {
        placing.on = false;
        return;
    }
    if keys.just_pressed(KeyCode::KeyT) {
        placing.on = !placing.on;
        placing.yaw = 0.0;
        return;
    }
    if !placing.on {
        return;
    }
    placing.yaw += scroll.delta.y.signum() * NOTCH * f32::from(scroll.delta.y != 0.0);
    scroll.delta = Vec2::ZERO;
    if keys.just_pressed(KeyCode::Escape) || buttons.just_pressed(MouseButton::Right) {
        keys.reset(KeyCode::Escape);
        placing.on = false;
    } else if buttons.just_pressed(MouseButton::Left) {
        placing.put = placing.fits;
    }
    if buttons.just_pressed(MouseButton::Left)
        || buttons.just_released(MouseButton::Left)
        || buttons.just_pressed(MouseButton::Right)
    {
        buttons.reset_all();
    }
}

/// The preview follows the pointer onto whatever solid it is over, turned
/// with its handle toward the player: green where it may go, red where it is
/// too steep or out of reach.
#[allow(clippy::too_many_arguments)]
fn aim(
    mut commands: Commands,
    mut placing: ResMut<Placing>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    spatial: SpatialQuery,
    window: Query<&Window, With<PrimaryWindow>>,
    eye: Query<(&Camera, &GlobalTransform), With<Eye>>,
    bears: Bears,
    player: Query<&GlobalTransform, With<Player>>,
    mut ghosts: Query<(&mut Transform, &mut Visibility)>,
) {
    if !placing.on {
        if let Some((ghost, _)) = placing.ghost.take() {
            commands.entity(ghost).despawn();
        }
        placing.spot = None;
        return;
    }
    let (Ok(window), Ok((camera, from)), Ok(at)) = (window.single(), eye.single(), player.single())
    else {
        return;
    };
    let (ghost, paint) = match placing.ghost.clone() {
        Some(ghost) => ghost,
        None => {
            let paint = materials.add(StandardMaterial {
                base_color: Color::srgba(0.3, 0.9, 0.4, 0.45),
                alpha_mode: AlphaMode::Blend,
                unlit: true,
                ..default()
            });
            let ghost = commands
                .spawn((
                    Name::new("pan preview"),
                    Transform::default(),
                    Visibility::Hidden,
                ))
                .with_children(|ghost| {
                    ghost.spawn((
                        Mesh3d(meshes.add(Cylinder::new(PAN_RADIUS, PAN_DEEP))),
                        MeshMaterial3d(paint.clone()),
                        Transform::from_xyz(0.0, PAN_DEEP / 2.0, 0.0),
                    ));
                    ghost.spawn((
                        Mesh3d(meshes.add(Cuboid::new(0.03, 0.02, 0.21))),
                        MeshMaterial3d(paint.clone()),
                        Transform::from_xyz(0.0, 0.035, 0.3),
                    ));
                })
                .id();
            placing.ghost = Some((ghost, paint.clone()));
            (ghost, paint)
        }
    };
    let hit = window
        .cursor_position()
        .and_then(|cursor| camera.viewport_to_world(from, cursor).ok())
        .and_then(|ray| {
            let hit = spatial.cast_ray(
                ray.origin,
                ray.direction,
                40.0,
                true,
                &SpatialQueryFilter::from_mask(Layer::Prop),
            )?;
            Some((
                ray.origin + *ray.direction * hit.distance,
                hit.normal,
                hit.entity,
            ))
        });
    let Ok((mut place, mut shown)) = ghosts.get_mut(ghost) else {
        return;
    };
    let Some((point, normal, on)) = hit else {
        shown.set_if_neq(Visibility::Hidden);
        placing.spot = None;
        placing.fits = false;
        return;
    };
    let toward = (at.translation() - point).with_y(0.0);
    let face = toward.x.atan2(toward.z);
    let spot =
        Transform::from_translation(point).with_rotation(Quat::from_rotation_y(face + placing.yaw));
    place.set_if_neq(spot);
    shown.set_if_neq(Visibility::Visible);
    placing.fits = normal.y >= FLAT && at.translation().distance(point) <= REACH;
    placing.spot = Some((spot, bears.of(on)));
    let colour = match placing.fits {
        true => Color::srgba(0.3, 0.9, 0.4, 0.45),
        false => Color::srgba(0.95, 0.3, 0.25, 0.45),
    };
    if materials
        .get(&paint)
        .is_some_and(|p| p.base_color != colour)
        && let Some(mut paint) = materials.get_mut(&paint)
    {
        paint.base_color = colour;
    }
}

/// A click where the preview fits puts the pan down there, out of the bag
/// and the hand.
#[allow(clippy::too_many_arguments)]
fn set_down(
    mut commands: Commands,
    mut placing: ResMut<Placing>,
    mut galley: ResMut<Galley>,
    assets: Res<AssetServer>,
    defs: Res<ItemDefs>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    seen: Query<&GlobalTransform>,
    mut player: Query<(Entity, &mut Bag, Option<&Holding>), With<Player>>,
) {
    if !std::mem::take(&mut placing.put) {
        return;
    }
    let (Some((spot, bearer)), Ok((who, mut bag, holding))) = (placing.spot, player.single_mut())
    else {
        return;
    };
    if !take(&mut bag, PAN_ITEM, 1) {
        return;
    }
    put_away(&mut commands, who, holding);
    let lying = Lying {
        item: Item::new(PAN_ITEM),
        at: spot,
        bearer: bearer.and_then(|b| seen.get(b).ok().map(|g| (b, *g))),
        afloat: false,
    };
    lie(
        &mut commands,
        &assets,
        &defs,
        &mut meshes,
        &mut materials,
        lying,
    );
    placing.on = false;
    galley.say("Set the pan down.", false);
}

/// What bears a thing laid on a collider.
#[derive(SystemParam)]
struct Bears<'w, 's> {
    parts: Query<'w, 's, &'static Part>,
    parents: Query<'w, 's, &'static ChildOf>,
    loose: Query<'w, 's, (), With<Loose>>,
}

impl Bears<'_, '_> {
    /// What bears the piece `hit` is of; on another loose thing, what bears
    /// that, as that may be picked up first.
    fn of(&self, hit: Entity) -> Option<Entity> {
        let piece = self.parts.get(hit).map_or(hit, |part| part.0);
        let mut up = self.parents.get(piece).ok()?.parent();
        while self.loose.contains(up) {
            up = self.parents.get(up).ok()?.parent();
        }
        Some(up)
    }
}

/// Where a loose thing goes: in the world's frame, and what bears it there
/// (a ship's deck goes where the ship goes), or whether the sea carries it.
struct Lying {
    item: Item,
    at: Transform,
    bearer: Option<(Entity, GlobalTransform)>,
    afloat: bool,
}

/// A loose thing laid: the pan as itself, anything else as a bundle in its
/// rarity's colour, solid so it can be clicked.
fn lie(
    commands: &mut Commands,
    assets: &AssetServer,
    defs: &ItemDefs,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    lying: Lying,
) -> Entity {
    let local = match lying.bearer {
        Some((_, bearer)) => {
            Transform::from_matrix(bearer.to_matrix().inverse() * lying.at.to_matrix())
        }
        None => lying.at,
    };
    let pan = lying.item.key == PAN_ITEM;
    let afloat = lying.afloat && !pan;
    let (shape, middle) = match pan {
        true => (
            Collider::cylinder(PAN_RADIUS, PAN_DEEP),
            Vec3::Y * PAN_DEEP / 2.0,
        ),
        false if afloat => (Collider::cuboid(BUNDLE.x, BUNDLE.y, BUNDLE.z), Vec3::ZERO),
        false => (
            Collider::cuboid(BUNDLE.x, BUNDLE.y, BUNDLE.z),
            Vec3::Y * BUNDLE.y / 2.0,
        ),
    };
    let colour = defs
        .get(&lying.item.key)
        .map_or(Color::srgb(0.5, 0.45, 0.35), |d| d.rarity.colour());
    let name = Name::new(format!("loose {}", lying.item.key));
    let called = defs
        .get(&lying.item.key)
        .map_or(lying.item.key.clone(), |d| d.name.clone());
    let mut loose = commands.spawn((
        name,
        crate::actors::select::Usable(called),
        Loose(lying.item),
        local,
        Visibility::default(),
    ));
    match afloat {
        true => loose.insert((RigidBody::Dynamic, Buoyant::cuboid(BUNDLE))),
        false => loose.insert(RigidBody::Static),
    };
    if let Some((bearer, _)) = lying.bearer {
        loose.insert(ChildOf(bearer));
    }
    loose.with_children(|parts| {
        parts.spawn((
            shape,
            ColliderDensity(BUNDLE_DENSITY),
            CollisionLayers::new(Layer::Prop, LayerMask::ALL),
            Transform::from_translation(middle),
        ));
        match pan {
            true => {
                parts.spawn((
                    WorldAssetRoot(assets.load(GltfAssetLabel::Scene(0).from_asset(PAN_SCENE))),
                    Transform::default(),
                ));
            }
            false => {
                parts.spawn((
                    Mesh3d(meshes.add(Cuboid::from_size(BUNDLE))),
                    MeshMaterial3d(materials.add(StandardMaterial {
                        base_color: colour,
                        perceptual_roughness: 0.8,
                        ..default()
                    })),
                    Transform::from_translation(middle),
                ));
            }
        }
    });
    loose.id()
}

/// What is let go of falls on whatever is under the spot a pace ahead of the
/// player, or at their feet.
#[allow(clippy::too_many_arguments)]
fn fall(
    mut commands: Commands,
    mut fallen: MessageReader<LetFall>,
    mut galley: ResMut<Galley>,
    assets: Res<AssetServer>,
    defs: Res<ItemDefs>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    spatial: SpatialQuery,
    bears: Bears,
    seen: Query<&GlobalTransform>,
    player: Query<(&GlobalTransform, &crate::actors::figure::Figure), With<Player>>,
    lying_about: Query<&GlobalTransform, With<Loose>>,
) {
    let Ok((at, figure)) = player.single() else {
        fallen.clear();
        return;
    };
    let mut taken: Vec<Vec3> = lying_about
        .iter()
        .map(GlobalTransform::translation)
        .collect();
    for (nth, LetFall(item)) in fallen.read().enumerate() {
        let ahead = Vec3::new(-figure.yaw.sin(), 0.0, -figure.yaw.cos());
        let clear = |spot: Vec3| taken.iter().all(|t| t.xz().distance(spot.xz()) >= APART);
        let over = SPOTS
            .iter()
            .map(|(far, turn)| at.translation() + Quat::from_rotation_y(*turn) * ahead * *far)
            .find(|spot| clear(*spot))
            .unwrap_or(at.translation() + ahead * SPOTS[0].0)
            + Vec3::Y;
        taken.push(over);
        let hit = spatial.cast_ray(
            over,
            Dir3::NEG_Y,
            3.0,
            true,
            &SpatialQueryFilter::from_mask(Layer::Prop),
        );
        let (point, bearer) = match hit {
            Some(hit) => (over - Vec3::Y * hit.distance, bears.of(hit.entity)),
            None => (over.with_y(at.translation().y), None),
        };
        let name = defs
            .get(&item.key)
            .map_or(item.key.clone(), |d| d.name.clone());
        let lying = Lying {
            item: item.clone(),
            at: Transform::from_translation(point)
                .with_rotation(Quat::from_rotation_y(figure.yaw + 0.7 * nth as f32)),
            bearer: bearer.and_then(|b| seen.get(b).ok().map(|g| (b, *g))),
            afloat: false,
        };
        lie(
            &mut commands,
            &assets,
            &defs,
            &mut meshes,
            &mut materials,
            lying,
        );
        info!("loose: {name} dropped at {point:.2}");
        galley.say(format!("Dropped {name}."), false);
    }
}

/// What is shed lies about the spot it fell at, each a little apart; on
/// the sea it floats from the surface over that spot.
#[allow(clippy::too_many_arguments)]
fn shed(
    mut commands: Commands,
    mut shed: MessageReader<Shed>,
    time: Res<Time<Virtual>>,
    shore: Option<Res<Shore>>,
    assets: Res<AssetServer>,
    defs: Res<ItemDefs>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    for (nth, Shed { item, at }) in shed.read().enumerate() {
        let turn = nth as f32 * 2.4;
        let out = if nth == 0 { 0.0 } else { APART };
        let mut spot = *at + Vec3::new(turn.cos(), 0.0, turn.sin()) * out;
        let top = sea_over(shore.as_deref(), spot, time.elapsed_secs_wrapped());
        if let Some(top) = top {
            spot.y = top;
        }
        let lying = Lying {
            item: item.clone(),
            at: Transform::from_translation(spot).with_rotation(Quat::from_rotation_y(turn)),
            bearer: None,
            afloat: top.is_some(),
        };
        lie(
            &mut commands,
            &assets,
            &defs,
            &mut meshes,
            &mut materials,
            lying,
        );
    }
}

/// The sea's surface over `at`, when `at` lies under it.
fn sea_over(shore: Option<&Shore>, at: Vec3, t: f32) -> Option<f32> {
    let (top, sea) = waves::surface(shore?, at.xz(), t);
    (sea.depth > 0.0 && at.y < top).then_some(top)
}

/// A loose thing clicked within reach goes into the bag; the pan into the
/// hand as well.
#[allow(clippy::too_many_arguments)]
fn pick_up(
    mut commands: Commands,
    press: Res<Press>,
    defs: Res<ItemDefs>,
    mut galley: ResMut<Galley>,
    pointed: Res<Pointed>,
    parents: Query<&ChildOf>,
    mut loose: Query<(&mut Loose, &GlobalTransform), Without<Taken>>,
    mut player: Query<(Entity, &GlobalTransform, &mut Bag, Option<&mut Weapon>), With<Player>>,
) {
    let (Some(hit), Ok((who, at, mut bag, weapon))) =
        (pointed.clicked(&press), player.single_mut())
    else {
        return;
    };
    let thing = match loose.contains(hit) {
        true => hit,
        false => match parents.get(hit).map(ChildOf::parent) {
            Ok(up) if loose.contains(up) => up,
            _ => return,
        },
    };
    let Ok((mut lying, there)) = loose.get_mut(thing) else {
        return;
    };
    if there.translation().distance(at.translation()) > REACH {
        return;
    }
    let item = &lying.0;
    let pan = item.key == PAN_ITEM;
    if pan && count(&bag, PAN_ITEM) > 0 {
        galley.say("You already have a pan.", true);
        return;
    }
    let name = defs
        .get(&item.key)
        .map_or(item.key.clone(), |d| d.name.clone());
    match stow(&mut bag, item.clone(), &defs) {
        Ok(()) => {
            commands.entity(thing).despawn();
            if pan {
                if let Some(mut weapon) = weapon {
                    weapon.drawn = false;
                }
                commands.entity(who).insert(Holding::default());
            }
            galley.say(format!("Picked up {name}."), false);
        }
        Err(left) => {
            let words = match left.count < item.count {
                true => format!("No room in the bag for all of the {name}."),
                false => format!("No room in the bag for {name}."),
            };
            galley.say(words, true);
            lying.0 = left;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_shed_lies_loose_about_its_spot() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Mesh>()
            .init_asset::<StandardMaterial>()
            .insert_resource(ItemDefs::read())
            .add_message::<Shed>()
            .add_systems(Update, shed);
        let at = Vec3::new(3.0, 1.0, -4.0);
        for _ in 0..3 {
            app.world_mut().write_message(Shed {
                item: Item::many("scrap-metal", 2),
                at,
            });
        }
        app.update();
        let mut lying = app.world_mut().query::<(&Loose, &Transform, &RigidBody)>();
        let lying: Vec<_> = lying.iter(app.world()).collect();
        assert_eq!(lying.len(), 3);
        for (Loose(item), there, body) in &lying {
            assert_eq!(item.key, "scrap-metal");
            assert!(there.translation.distance(at) <= APART + 0.001);
            assert_eq!(**body, RigidBody::Static);
        }
    }

    #[test]
    fn what_the_bag_has_no_room_for_is_left_lying_and_no_more() {
        let defs = ItemDefs::read();
        let most = defs.get("scrap-metal").unwrap().max_stack;
        let mut bag = Bag::default();
        while stow(&mut bag, Item::many("scrap-metal", most), &defs).is_ok() {}
        let (id, _) = bag.0.iter().next().unwrap();
        bag.0.get_mut(id).unwrap().count -= 1;
        let held = count(&bag, "scrap-metal");
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(defs)
            .init_resource::<Galley>()
            .add_systems(Update, pick_up);
        let thing = app
            .world_mut()
            .spawn((
                Loose(Item::many("scrap-metal", 3)),
                GlobalTransform::default(),
            ))
            .id();
        let mut press = Press::default();
        press.clicked = true;
        app.insert_resource(press)
            .insert_resource(Pointed(Some(crate::actors::select::Prop {
                piece: thing,
                at: Vec3::ZERO,
                distance: 1.0,
            })));
        let who = app
            .world_mut()
            .spawn((Player, bag, GlobalTransform::default()))
            .id();
        app.update();
        let bag = app.world().get::<Bag>(who).unwrap();
        assert_eq!(count(bag, "scrap-metal"), held + 1);
        assert_eq!(app.world().get::<Loose>(thing).unwrap().0.count, 2);
    }

    #[test]
    fn a_thing_laid_on_a_loose_one_is_borne_by_what_bears_that() {
        use bevy::ecs::system::RunSystemOnce;
        let mut world = World::new();
        let deck = world.spawn_empty().id();
        let under = world
            .spawn((Loose(Item::new("scrap-metal")), ChildOf(deck)))
            .id();
        let on_deck = world.spawn(ChildOf(under)).id();
        let ground = world.spawn(Loose(Item::new("scrap-metal"))).id();
        let on_ground = world.spawn(ChildOf(ground)).id();
        world
            .run_system_once(move |bears: Bears| {
                assert_eq!(bears.of(on_deck), Some(deck));
                assert_eq!(bears.of(on_ground), None);
            })
            .unwrap();
    }

    #[test]
    fn what_is_shed_at_sea_floats_from_the_surface() {
        let shore = Shore::measure();
        let at = Vec3::new(200.0, -30.0, 10.0);
        let top = sea_over(Some(&shore), at, 0.0).expect("open sea there");
        assert!(sea_over(Some(&shore), Vec3::new(0.0, -30.0, 0.0), 0.0).is_none());
        assert!(sea_over(Some(&shore), at.with_y(top + 1.0), 0.0).is_none());
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Mesh>()
            .init_asset::<StandardMaterial>()
            .insert_resource(ItemDefs::read())
            .insert_resource(shore)
            .add_message::<Shed>()
            .add_systems(Update, shed);
        app.world_mut().write_message(Shed {
            item: Item::many("scrap-metal", 2),
            at,
        });
        app.update();
        let mut lying = app
            .world_mut()
            .query_filtered::<(&Transform, &RigidBody), (With<Loose>, With<Buoyant>)>();
        let (there, body) = lying.single(app.world()).unwrap();
        assert_eq!(*body, RigidBody::Dynamic);
        assert!(
            (there.translation.y - top).abs() < 1.5,
            "{} vs {top}",
            there.translation.y
        );
    }
}
