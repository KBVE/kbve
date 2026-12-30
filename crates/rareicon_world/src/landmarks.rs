//! What a traveller goes to a place for, as a map marks it: its shops and its
//! crafting stations, and which of them a quest's step is done at.

use bevy_math::{IVec2, Vec2};
use kbve_proto::kbve::quest::v1::ObjectiveType;

use crate::TILE_SIZE;
use crate::craft::offered_by;
use crate::estate::Town;
use crate::generated::{Place, kept_site, laid};
use crate::items::{DRINKS, ItemKey, placed_as};
use crate::quests::{self, Underway, names_item};
use crate::settle_gen::Role;
use crate::settlement::{BuildingRow, Prop, settlements, standing};
use crate::structures::House;

/// What is done at a [`Landmark`].
#[derive(Clone, Debug, PartialEq)]
pub enum Errand {
    /// Something is made at the laid piece named.
    Craft(String),
    /// Something is bought.
    Shop {
        /// What it sells.
        wares: Vec<ItemKey>,
        /// Whether it buys them too: a stall does, a shop in a building not.
        buys: bool,
    },
}

/// A shop or a crafting station, where it stands.
#[derive(Clone, Debug, PartialEq)]
pub struct Landmark {
    /// Where, in world pixels.
    pub at: Vec2,
    /// What its row calls it.
    pub name: &'static str,
    /// What is done there.
    pub errand: Errand,
}

/// Every landmark of `town`. A generated place not laid out is laid out for
/// this and let go again, so ask on a worker.
pub fn of(town: Town) -> Vec<Landmark> {
    let mut found = Vec::new();
    match town {
        Town::Row(id) => {
            for row in settlements().iter().filter(|row| row.id == id) {
                outdoors(&row.props, &mut found);
            }
            for stood in standing().filter(|stood| stood.settlement.id == id) {
                let house = House {
                    id: stood.house,
                    corner: stood.lot.corner,
                    plan: stood.plan,
                };
                indoors(&house, stood.building, &mut found);
            }
        }
        Town::Region(region) => {
            let mut read = |place: &Place| {
                outdoors(&place.row.props, &mut found);
                for raised in &place.houses {
                    indoors(&raised.house, raised.building, &mut found);
                }
            };
            // Not kept by `generated::place`: that would push out the places
            // the world round the player is using.
            if let Some(place) = laid(region) {
                read(&place);
            } else if let Some(site) = kept_site(region) {
                read(&Place::lay(&site));
            }
        }
    }
    found
}

/// Roughly where `town` lies, in tiles, without laying anything out.
pub fn lies(town: Town) -> Option<Vec2> {
    match town {
        Town::Row(id) => settlements()
            .iter()
            .find(|row| row.id == id)
            .map(|row| row.origin.as_vec2() + row.extent.as_vec2() / 2.0),
        Town::Region(region) => {
            Some((region.as_vec2() + Vec2::splat(0.5)) * crate::settle::REGION as f32)
        }
    }
}

fn outdoors(props: &[Prop], found: &mut Vec<Landmark>) {
    found.extend(props.iter().filter_map(landmark));
}

/// A house's, one of a name: a smithy of two anvils is one place to go. A
/// dwelling's hearth is its household's own.
fn indoors(house: &House, building: &'static BuildingRow, found: &mut Vec<Landmark>) {
    if matches!(Role::of(building), Some(Role::House | Role::Farm)) {
        return;
    }
    let first = found.len();
    for piece in house.plan.furnish.iter().filter(|piece| piece.storey == 0) {
        let laid = Prop {
            piece: piece.piece.to_string(),
            at: (house.corner + piece.tile).as_vec2() + Vec2::splat(0.5),
            up: 0.0,
        };
        if let Some(mark) = landmark(&laid)
            && !found[first..].iter().any(|had| had.name == mark.name)
        {
            found.push(mark);
        }
    }
    // As the server keeps a shelf: an inn's larder, else a store's drinks.
    let wares = match (
        crate::stock::larder(&building.services),
        crate::stock::holds(&building.services),
    ) {
        (Some(_), _) => crate::stock::meals().to_vec(),
        (None, Some(_)) => DRINKS.to_vec(),
        (None, None) => return,
    };
    found.push(Landmark {
        at: crate::homes::front_step(house),
        name: building.name.as_str(),
        errand: Errand::Shop { wares, buys: false },
    });
}

fn landmark(laid: &Prop) -> Option<Landmark> {
    let (row, _) = placed_as(&laid.piece)?;
    let errand = if let Some((wares, _)) = crate::villagers::wares(laid) {
        Errand::Shop {
            wares: wares.to_vec(),
            buys: true,
        }
    } else if offered_by(&laid.piece).next().is_some() {
        Errand::Craft(laid.piece.clone())
    } else {
        return None;
    };
    Some(Landmark {
        at: laid.at * TILE_SIZE as f32,
        name: row.name.as_str(),
        errand,
    })
}

/// Where the step `open` is on is done, in world pixels: the place it says to
/// go, or the nearest of `known` to `from` that serves. None for a step done
/// anywhere, like gathering, or at a body that moves.
pub fn goal(open: &Underway, from: Vec2, known: &[Landmark]) -> Option<Vec2> {
    let step = quests::quest(&open.quest)?
        .steps
        .get(usize::from(open.step))?;
    step.objectives
        .iter()
        .zip(&open.counts)
        .filter(|(objective, have)| {
            !objective.hidden.unwrap_or(false) && **have < objective.required_amount.max(1) as u32
        })
        .find_map(|(objective, _)| {
            let kind = ObjectiveType::try_from(objective.r#type).ok()?;
            sought(kind, &objective.target_refs, from, known)
        })
}

fn sought(kind: ObjectiveType, targets: &[String], from: Vec2, known: &[Landmark]) -> Option<Vec2> {
    match kind {
        ObjectiveType::Visit | ObjectiveType::Explore => settlements()
            .iter()
            .filter(|row| targets.contains(&row.slug))
            .map(|row| (row.origin.as_vec2() + row.extent.as_vec2() / 2.0) * TILE_SIZE as f32)
            .min_by(|a, b| a.distance(from).total_cmp(&b.distance(from))),
        // The easiest made first, so a beginner is not sent to a lectern.
        ObjectiveType::Craft => known
            .iter()
            .filter_map(|mark| Some((asks(mark, targets)?, mark.at)))
            .min_by(|(a, at), (b, bt)| {
                a.cmp(b)
                    .then(at.distance(from).total_cmp(&bt.distance(from)))
            })
            .map(|(_, at)| at),
        ObjectiveType::Custom => known
            .iter()
            .filter(|mark| trades(mark, targets))
            .map(|mark| mark.at)
            .min_by(|a, b| a.distance(from).total_cmp(&b.distance(from))),
        _ => None,
    }
}

/// The lowest level at which `mark` makes one of `targets`, if it does.
fn asks(mark: &Landmark, targets: &[String]) -> Option<u32> {
    let Errand::Craft(piece) = &mark.errand else {
        return None;
    };
    offered_by(piece)
        .filter(|recipe| {
            crate::yields::sure(&recipe.action)
                .is_some_and(|(made, _)| targets.iter().any(|target| names_item(target, made)))
        })
        .map(|recipe| recipe.required_level)
        .min()
}

/// Whether one of `targets`, a `sell:` or a `buy:` of an item, is done at
/// `mark`.
fn trades(mark: &Landmark, targets: &[String]) -> bool {
    let Errand::Shop { wares, buys } = &mark.errand else {
        return false;
    };
    targets.iter().any(|target| {
        let item = match target.strip_prefix("sell:") {
            Some(item) if *buys => item,
            Some(_) => return false,
            None => match target.strip_prefix("buy:") {
                Some(item) => item,
                None => return false,
            },
        };
        wares.iter().any(|ware| names_item(item, *ware))
    })
}

/// Whether `tile` is in the reach of a place at `origin`, `extent` across and
/// deep: what being in it, and so coming to know it, means.
pub(crate) fn reaches(origin: IVec2, extent: IVec2, tile: IVec2) -> bool {
    let reach = tile - origin;
    reach.cmpge(IVec2::ZERO).all() && reach.cmplt(extent).all()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settle_gen::Tier;
    use crate::settlement::RowId;
    use crate::structures::Storey;

    fn rareford() -> Vec<Landmark> {
        of(Town::Row(RowId::of("rareford")))
    }

    fn first_steps(step: u16) -> Underway {
        Underway {
            quest: quests::FIRST.into(),
            step,
            counts: vec![0],
        }
    }

    fn by(known: &[Landmark], at: Vec2) -> &Landmark {
        known.iter().find(|mark| mark.at == at).expect("no mark")
    }

    #[test]
    fn a_town_marks_its_stations_and_shops_where_they_serve() {
        let known = rareford();
        let mut stations = 0;
        let mut stalls = 0;
        for mark in &known {
            match &mark.errand {
                Errand::Craft(piece) => {
                    let (near, _) = crate::craft::any_station_near(mark.at, Storey::GROUND)
                        .expect("a marked station none can work at");
                    assert_eq!(&near, piece);
                    stations += 1;
                }
                Errand::Shop { wares, buys } => {
                    assert!(!wares.is_empty(), "{} sells nothing", mark.name);
                    if *buys {
                        let tile = crate::world_to_tile(mark.at);
                        assert!(crate::furnished::stall_at(tile).is_some(), "{}", mark.name);
                        stalls += 1;
                    }
                }
            }
        }
        assert!(stations > 0 && stalls > 0, "{known:?}");
        assert!(known.len() > stations + stalls, "no shop in a building");
    }

    #[test]
    fn a_generated_place_marks_its_shops_and_stations_inside_its_bounds() {
        let region = (-6..6)
            .flat_map(|x| (-6..6).map(move |y| IVec2::new(x, y)))
            .find(|region| kept_site(*region).is_some_and(|site| site.tier == Tier::City))
            .expect("no generated city near the middle");
        let found = of(Town::Region(region));
        assert!(!found.is_empty(), "a city with no shop and no station");
        let (low, high) = kept_site(region).unwrap().bounds();
        for mark in found {
            assert!(reaches(low, high - low, crate::world_to_tile(mark.at)));
        }
    }

    #[test]
    fn the_first_quest_points_at_where_each_step_is_done() {
        let known = rareford();
        let from = Vec2::ZERO;
        for gathering in [0, 1] {
            assert_eq!(goal(&first_steps(gathering), from, &known), None);
        }
        let making = goal(&first_steps(2), from, &known).expect("nowhere to make");
        assert!(matches!(by(&known, making).errand, Errand::Craft(_)));
        let selling = goal(&first_steps(3), from, &known).expect("nowhere to sell");
        assert!(matches!(
            by(&known, selling).errand,
            Errand::Shop { buys: true, .. }
        ));
        let buying = goal(&first_steps(4), from, &known).expect("nowhere to buy");
        assert!(matches!(by(&known, buying).errand, Errand::Shop { .. }));
        assert_eq!(goal(&first_steps(3), from, &[]), None, "no place known");
    }

    #[test]
    fn a_visit_is_pointed_at_the_place_it_names() {
        let row = settlements()
            .iter()
            .find(|row| row.slug == "rareford")
            .unwrap();
        let at = sought(ObjectiveType::Visit, &["rareford".into()], Vec2::ZERO, &[])
            .expect("rareford is on the map");
        assert!(reaches(row.origin, row.extent, crate::world_to_tile(at)));
        assert_eq!(
            sought(ObjectiveType::Interact, &["x".into()], Vec2::ZERO, &[]),
            None
        );
    }
}
