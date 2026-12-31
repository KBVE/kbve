//! While the player mines: what vein it is, what is left in it, how far the
//! go is through, and how skilled they are.

use bevy::prelude::*;
use kbve_i18n::I18n;

use super::lode::{Kinds, PROFESSION};
use super::work::{Mining, Vein, Veins, named, now};
use crate::actors::camera::Eye;
use crate::actors::people::Player;
use crate::items::cooking::Skills;
use crate::items::kinds::ItemDefs;
use crate::places::solid::Solids;
use crate::ui;
use crate::ui::language::keys::mining as words;

const AT: Rect = Rect {
    min: Vec2::new(500.0, 530.0),
    max: Vec2::new(780.0, 590.0),
};
const INNER: f32 = 256.0;
/// How far the eye may be from the miner for it to be read, and how high
/// over their feet they are looked for.
const READ_TO: f32 = 20.0;
const CHEST: f32 = 1.2;

#[derive(Component)]
pub struct Plate;

#[derive(Component)]
pub enum Bar {
    Go,
    Level,
}

/// What the plate says: the vein, what it has left, its whole, the level.
type Said = (usize, u32, u32);

#[allow(clippy::too_many_arguments)]
pub fn plate(
    mut commands: Commands,
    defs: Res<ItemDefs>,
    tongue: Res<I18n>,
    worked: Res<Veins>,
    veins: Query<&Vein>,
    player: Query<(&Mining, &Skills, &Transform), With<Player>>,
    plates: Query<Entity, With<Plate>>,
    eye: Query<(Entity, &Transform), With<Eye>>,
    solids: Solids,
    mut bars: Query<(&Bar, &mut Node)>,
    mut shown: Local<Option<Said>>,
) {
    let kinds = Kinds::get();
    let seen = |at: &Transform| {
        let Ok((_, eye)) = eye.single() else {
            return false;
        };
        let chest = at.translation + Vec3::Y * CHEST;
        eye.translation.distance(chest) <= READ_TO && !solids.between(eye.translation, chest)
    };
    let mined = (player.single().ok())
        .filter(|(mining, _, at)| !mining.done && seen(at))
        .map(|(mining, skills, _)| (mining, skills));
    let said = mined.and_then(|(mining, skills)| {
        let vein = veins.get(mining.vein).ok()?;
        let kind = &kinds.all[vein.kind];
        Some((
            vein.kind,
            worked.left(vein.key, kind, now()),
            kinds.curve.level_for_xp(skills.xp(PROFESSION)),
        ))
    });
    if let Some((mining, skills)) = mined {
        for (bar, mut node) in &mut bars {
            let filled = match bar {
                Bar::Go => mining.through,
                Bar::Level => kinds.curve.progress(skills.xp(PROFESSION)),
            };
            let width = ui::px(INNER * filled.clamp(0.0, 1.0));
            if node.width != width {
                node.width = width;
            }
        }
    }
    if *shown == said {
        return;
    }
    *shown = said;
    for plate in &plates {
        commands.entity(plate).despawn();
    }
    let (Some((kind, left, level)), Ok((eye, _))) = (said, eye.single()) else {
        return;
    };
    let kind = &kinds.all[kind];
    let node = ui::block(AT.min.x, AT.min.y, AT.width(), AT.height());
    let root = commands
        .spawn((
            Plate,
            UiTargetCamera(eye),
            GlobalZIndex(83),
            node,
            Pickable::IGNORE,
        ))
        .id();
    ui::frame(&mut commands, root, ui::Framed::new(ui::PLATE, ui::EDGE));
    let holds: [(&str, &dyn std::fmt::Display); 2] = [("left", &left), ("holds", &kind.holds)];
    let skilled: [(&str, &dyn std::fmt::Display); 1] = [("level", &level)];
    let lines = [
        (12.0, 6.0, named(&defs, &kind.ore), 18.0, ui::INK),
        (
            12.0,
            35.0,
            tongue.fmt(words::LEVEL, &skilled),
            14.0,
            ui::FAINT,
        ),
    ];
    for (x, y, said, size, colour) in lines {
        commands.spawn((
            ui::block(x, y, 200.0, size + 4.0),
            ui::heading(&said, size, colour),
            ChildOf(root),
        ));
    }
    let mut beside = ui::block(12.0, 8.0, INNER, 18.0);
    beside.justify_content = JustifyContent::FlexEnd;
    let beside = commands.spawn((beside, ChildOf(root))).id();
    commands.spawn((
        ui::heading(&tongue.fmt(words::LEFT, &holds), 14.0, ui::FAINT),
        ChildOf(beside),
    ));
    let bars = [
        (
            Bar::Go,
            Rect::new(12.0, 29.0, 12.0 + INNER, 34.0),
            ui::ACCENT,
        ),
        (
            Bar::Level,
            Rect::new(12.0, 54.0, 12.0 + INNER, 56.0),
            ui::EDGE,
        ),
    ];
    for (bar, rect, colour) in bars {
        let mut track = ui::block(rect.min.x, rect.min.y, rect.width(), rect.height());
        track.border_radius = BorderRadius::all(ui::px(2.0));
        ui::put(
            &mut commands,
            root,
            (track, BackgroundColor(ui::CELL_BG)),
            None,
        );
        let mut fill = ui::block(rect.min.x, rect.min.y, 0.0, rect.height());
        fill.border_radius = BorderRadius::all(ui::px(2.0));
        let fill = ui::put(&mut commands, root, (fill, BackgroundColor(colour)), None);
        commands.entity(fill).insert(bar);
    }
}
