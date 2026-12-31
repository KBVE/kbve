//! What is set on what: a table's or a bar's top is a [`Surface`], and what
//! stands on it [`RestsOn`] it, kept at its spot in the surface's frame, so
//! the surface is reshaped or moved and what is on it goes along.

use std::collections::HashMap;

use avian3d::prelude::Collider;
use bevy::math::Affine3A;
use bevy::prelude::*;

use super::Placement;
use super::pieces::CollisionFile;

/// A piece things are set on.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq)]
pub struct Surface;

/// What stands on a surface: which, and where on it in its frame.
#[derive(Component, Clone, Copy, Debug)]
#[relationship(relationship_target = Holds)]
pub struct RestsOn {
    #[relationship]
    pub on: Entity,
    pub spot: Vec3,
}

/// Everything resting on a surface.
#[derive(Component, Debug, Default)]
#[relationship_target(relationship = RestsOn)]
pub struct Holds(Vec<Entity>);

impl Holds {
    pub fn all(&self) -> &[Entity] {
        &self.0
    }
}

/// Where a surface's tops are: on its own collision hulls, or, for a piece
/// with none, shelves at heights over a footprint, in its frame.
enum Tops {
    Hulls,
    Shelves {
        min: Vec2,
        max: Vec2,
        heights: &'static [f32],
    },
}

/// The pieces things are set on, and how each is reshaped where it stands:
/// the cantina's booth table was 0.18 m off its benches' edges, too near to
/// sit at, and is narrowed to 0.35 m. The back bar has no collision; its
/// counter and shelves are measured off its mesh.
const SURFACES: [(&str, Tops, Vec3); 4] = [
    ("table__sm_table", Tops::Hulls, Vec3::new(1.0, 1.0, 0.75)),
    ("table__sm_round_table", Tops::Hulls, Vec3::ONE),
    ("bar__sm_bar_02", Tops::Hulls, Vec3::ONE),
    (
        "bar__sm_bar_01",
        Tops::Shelves {
            min: Vec2::new(-2.64, -3.38),
            max: Vec2::new(2.64, 3.38),
            heights: &[1.005, 1.094, 1.348, 1.745, 2.14],
        },
        Vec3::ONE,
    ),
];

/// The pieces that are set on surfaces.
pub(crate) const SET: [&str; 1] = ["bottle__"];
/// Metres under and over a resting piece's foot its surface's top is
/// looked for (the bar counter's hulls stand 0.12 m proud of its drawn
/// top), and off a shelf's height it may stand.
const UNDER: f32 = 0.03;
const OVER: f32 = 0.2;
const SHELF: f32 = 0.03;
/// Metres off a surface beyond which nothing is looked for on it.
const NEAR: f32 = 12.0;

impl Surface {
    pub fn is(piece: &str) -> bool {
        tops_of(piece).is_some()
    }
}

fn tops_of(piece: &str) -> Option<&'static (&'static str, Tops, Vec3)> {
    SURFACES.iter().find(|(name, ..)| *name == piece)
}

/// A surface ready to be asked what stands on it: its placement, its tops,
/// and its hulls where those are its tops.
struct Laid<'a> {
    index: usize,
    at: Affine3A,
    tops: &'a Tops,
    hulls: Vec<Collider>,
}

impl Laid<'_> {
    /// Whether a piece with its foot at `spot`, in the surface's frame,
    /// stands on one of its tops.
    fn bears(&self, spot: Vec3) -> bool {
        match self.tops {
            Tops::Hulls => {
                let inside = |p: Vec3| {
                    self.hulls
                        .iter()
                        .any(|h| h.contains_point(Vec3::ZERO, Quat::IDENTITY, p))
                };
                inside(spot - Vec3::Y * UNDER) && !inside(spot + Vec3::Y * OVER)
            }
            Tops::Shelves { min, max, heights } => {
                let plan = spot.xz();
                plan.cmpge(*min).all()
                    && plan.cmple(*max).all()
                    && heights.iter().any(|h| (spot.y - h).abs() <= SHELF)
            }
        }
    }
}

/// A placement standing on another's top: the surface's index, and its spot
/// on it in the surface's frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rest {
    pub on: usize,
    pub spot: Vec3,
}

/// What each placement stands on, if anything: a surface solid by its hulls
/// before one known by its shelves. Surfaces are then reshaped as they are
/// wanted and what is on them carried to its spot.
pub fn settle(
    placements: &mut [Placement],
    collision: Option<&HashMap<String, CollisionFile>>,
) -> Vec<Option<Rest>> {
    let mut made: HashMap<&str, Vec<Collider>> = HashMap::new();
    let mut laid: Vec<Laid> = placements
        .iter()
        .enumerate()
        .filter_map(|(index, p)| {
            let (name, tops, _) = tops_of(&p.piece)?;
            let hulls = match tops {
                Tops::Hulls => made
                    .entry(name)
                    .or_insert_with(|| {
                        collision
                            .and_then(|c| c.get(*name))
                            .map(|file| file.hulls(Vec3::ONE))
                            .unwrap_or_default()
                    })
                    .clone(),
                Tops::Shelves { .. } => Vec::new(),
            };
            Some(Laid {
                index,
                at: p.at.compute_affine().inverse(),
                tops,
                hulls,
            })
        })
        .collect();
    laid.sort_by_key(|l| !matches!(l.tops, Tops::Hulls));
    let rests: Vec<Option<Rest>> = placements
        .iter()
        .map(|item| {
            if !SET.iter().any(|set| item.piece.starts_with(set)) {
                return None;
            }
            laid.iter()
                .filter(|l| {
                    placements[l.index]
                        .at
                        .translation
                        .distance(item.at.translation)
                        < NEAR
                })
                .find_map(|l| {
                    let spot = l.at.transform_point3(item.at.translation);
                    l.bears(spot).then_some(Rest { on: l.index, spot })
                })
        })
        .collect();
    for l in &laid {
        if let Some((.., shape)) = tops_of(&placements[l.index].piece) {
            placements[l.index].at.scale *= *shape;
        }
    }
    for (item, rest) in rests.iter().enumerate() {
        if let Some(rest) = rest {
            placements[item].at.translation = placements[rest.on].at.transform_point(rest.spot);
        }
    }
    rests
}

#[cfg(test)]
mod tests {
    use super::*;

    fn placed(piece: &str, at: Transform) -> Placement {
        Placement {
            piece: piece.into(),
            at,
            tags: Vec::new(),
            visible: true,
            shadow: true,
            collides: true,
        }
    }

    /// The booth table's top, as one hull: 2.14 by 1.38 and 0.61 up.
    fn collision() -> HashMap<String, CollisionFile> {
        let corners: Vec<f32> = [-1.07f32, 1.07]
            .into_iter()
            .flat_map(|x| {
                [0.0f32, 0.61]
                    .into_iter()
                    .flat_map(move |y| [-0.69f32, 0.69].into_iter().flat_map(move |z| [x, y, z]))
            })
            .collect();
        HashMap::from([(
            "table__sm_table".to_string(),
            CollisionFile {
                kind: "hulls".into(),
                cuboid: None,
                hulls: vec![corners],
                trimesh: None,
            },
        )])
    }

    /// A glass at a booth table's edge rests on it, and is drawn in with the
    /// table as it narrows; one on the floor beside, or a stool, rests on
    /// nothing.
    #[test]
    fn what_stands_on_a_table_goes_with_it_as_it_narrows() {
        let table = Transform::from_xyz(10.0, 1.7, -2.0).with_rotation(Quat::from_rotation_y(-1.2));
        let on = |x, y, z| Transform::from_translation(table.transform_point(Vec3::new(x, y, z)));
        let mut placements = vec![
            placed("table__sm_table", table),
            placed("bottle__sm_glass_01", on(0.4, 0.61, 0.6)),
            placed("bottle__sm_glass_01", on(0.0, 0.0, 1.0)),
            placed("table__sm_stool_01", on(0.0, 0.61, 0.0)),
        ];
        let rests = settle(&mut placements, Some(&collision()));
        assert_eq!(rests[0], None);
        assert_eq!(rests[2], None);
        assert_eq!(rests[3], None);
        let rest = rests[1].expect("on the table");
        assert_eq!(rest.on, 0);
        assert!((placements[0].at.scale.z - 0.75).abs() < 1e-5);
        let local = placements[1].at.translation - placements[0].at.translation;
        let along = (placements[0].at.rotation * Vec3::Z).dot(local);
        assert!((along - 0.45).abs() < 1e-3, "{along}");
    }

    /// The back bar, solid by nothing, bears what is on its shelves and not
    /// what floats between them, mirrored as one of the pair is.
    #[test]
    fn the_back_bar_bears_what_stands_on_its_shelves() {
        let bar = Transform::from_xyz(23.5, 1.7, -15.2).with_scale(Vec3::new(-1.0, 1.0, 1.0));
        let on = |x, y, z| Transform::from_translation(bar.transform_point(Vec3::new(x, y, z)));
        let mut placements = vec![
            placed("bar__sm_bar_01", bar),
            placed("bottle__sm_bottle_03", on(1.5, 1.348, -2.0)),
            placed("bottle__sm_bottle_03", on(1.5, 1.55, -2.0)),
            placed("bottle__sm_bottle_03", on(4.0, 1.348, -2.0)),
        ];
        let rests = settle(&mut placements, None);
        assert_eq!(rests[1].map(|r| r.on), Some(0));
        assert_eq!(rests[2], None);
        assert_eq!(rests[3], None);
    }
}
