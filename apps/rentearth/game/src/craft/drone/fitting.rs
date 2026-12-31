//! The drone's case and what is fitted on it, summed as a ship's are.

use crate::actors::vitals::Pool;
use crate::combat::shield::Shield;
use crate::craft::aboard::Ships;
use crate::ui::language::keys::drone::{self as words, stats};
use kbve_i18n::I18n;
use kbve_proto::kbve::vehicle::v1::{Fit, Fitted, ModuleKind, Vehicle, VehicleStat, fitted::At};
use kbve_registry::fit::Misfit;

use super::*;

/// The player's drone as its case in the bag has it: whether it is wanted
/// out, its health if there is a drone, and whether it is in the case.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq)]
pub struct Case {
    pub out: bool,
    pub health: Option<Pool>,
    pub inside: bool,
}

impl Case {
    /// Whether it is sound enough to be sent out.
    pub fn flies(&self) -> bool {
        self.health.is_some_and(|health| health.share() >= FLIES)
    }

    /// Recalls it if it is out; sends it out if it is in and sound enough.
    pub fn toggle(&mut self) {
        if self.out {
            self.out = false;
        } else if self.flies() {
            self.out = true;
        }
    }

    /// The word of the catalogue for where it is.
    pub fn status(&self) -> &'static str {
        let gone = self.health.is_some_and(|health| health.now <= 0.0);
        match (self.out, self.inside) {
            (true, _) if gone => words::DISABLED,
            (true, _) => words::DEPLOYED,
            (false, false) => words::RETURNING,
            (false, true) if self.flies() => words::IN_CASE,
            (false, true) => words::MENDING,
        }
    }
}

/// The player's drone as fitted: its frame and the modules on it, checked
/// and summed as a ship's are (`kbve_registry::fit`).
#[derive(Resource)]
pub struct Fitting {
    pub(super) parts: Vec<Fitted>,
    /// What its shield holds as fitted, and with nothing on it.
    pub(super) shield: f32,
    pub(super) bare: f32,
}

impl Default for Fitting {
    fn default() -> Self {
        let mut fitting = Self {
            parts: Vec::new(),
            shield: 0.0,
            bare: 0.0,
        };
        match fitting.flies(&[]) {
            Ok(shield) => (fitting.shield, fitting.bare) = (shield, shield),
            Err(misfit) => warn!("drone: its frame does not fly bare: {misfit}"),
        }
        for part in crate::base::dev::get("RENTEARTH_DRONE_FIT")
            .unwrap_or_default()
            .split(',')
            .filter_map(part_named)
        {
            let item = part.item.clone();
            if let Err(misfit) = fitting.fit(part) {
                warn!("drone: RENTEARTH_DRONE_FIT {item}: {misfit}");
            }
        }
        fitting
    }
}

/// `item@mount` or `item@bay:x:y`, as `RENTEARTH_DRONE_FIT` writes a part.
pub(super) fn part_named(said: &str) -> Option<Fitted> {
    let (item, place) = said.trim().split_once('@')?;
    let mut place = place.split(':');
    let name = place.next()?.to_owned();
    let at = match (place.next(), place.next()) {
        (Some(x), Some(y)) => At::Cell(kbve_proto::kbve::vehicle::v1::BayCell {
            bay: name,
            x: x.parse().ok()?,
            y: y.parse().ok()?,
        }),
        _ => At::Mount(name),
    };
    Some(Fitted {
        item: item.to_owned(),
        at: Some(at),
        turned: false,
        wear: 0.0,
    })
}

impl Fitting {
    /// What its shield would hold with `parts` on it, if that fit flies.
    pub(super) fn flies(&self, parts: &[Fitted]) -> Result<f32, Misfit> {
        let fit = Fit {
            vehicle: FRAME.into(),
            parts: parts.to_vec(),
        };
        kbve_registry::fit::fit(
            crate::base::rows::vehicles(),
            crate::base::rows::items(),
            &fit,
        )
        .map(|ship| ship.stat(VehicleStat::Shield))
    }

    pub fn frame(&self) -> Option<&Vehicle> {
        crate::base::rows::vehicles()
            .vehicles
            .iter()
            .find(|frame| frame.r#ref == FRAME)
    }

    pub fn parts(&self) -> &[Fitted] {
        &self.parts
    }

    pub fn shield(&self) -> f32 {
        self.shield
    }

    /// Power its parts draw, and power it is supplied.
    pub fn power(&self) -> (f32, f32) {
        let power = VehicleStat::Power as i32;
        let own = self.frame().map_or(0.0, |frame| {
            let given = frame.stats.iter().find(|stat| stat.stat == power);
            given.map_or(0.0, |stat| stat.value)
        });
        let changes = self
            .parts
            .iter()
            .filter_map(|part| self.module(&part.item))
            .flat_map(|module| module.stats.iter())
            .filter(|change| change.stat == power)
            .filter_map(|change| change.add);
        changes.fold((0.0, own), |(drawn, supplied), add| match add < 0.0 {
            true => (drawn - add, supplied),
            false => (drawn, supplied + add),
        })
    }

    pub(super) fn module(&self, item: &str) -> Option<&kbve_proto::kbve::vehicle::v1::ModuleInfo> {
        let row = crate::base::rows::items()
            .items
            .iter()
            .find(|row| row.r#ref == item)?;
        row.module.as_ref()
    }

    /// Whether an item is a part at all, and whether it goes on a mount
    /// rather than in a bay.
    pub fn mounted(&self, item: &str) -> Option<bool> {
        let kind = ModuleKind::try_from(self.module(item)?.kind).ok()?;
        Some(kbve_registry::vehicledb::outside(kind))
    }

    /// What a part does, in a line: `Shield +20  Power -2`.
    pub fn says(&self, item: &str, menu: &I18n) -> Option<String> {
        let changes = self.module(item)?.stats.iter().filter_map(|change| {
            let stat = VehicleStat::try_from(change.stat).ok()?;
            let name = menu.get(match stat {
                VehicleStat::Speed => stats::SPEED,
                VehicleStat::Acceleration => stats::ACCELERATION,
                VehicleStat::Turn => stats::TURN,
                VehicleStat::Hull => stats::HULL,
                VehicleStat::Shield => stats::SHIELD,
                VehicleStat::Power => stats::POWER,
                VehicleStat::Mass => stats::MASS,
                VehicleStat::Seats => stats::SEATS,
                VehicleStat::Unspecified => return None,
            });
            Some(match (change.add, change.mul) {
                (Some(add), _) => format!("{name} {add:+}"),
                (None, Some(mul)) => format!("{name} x{mul}"),
                (None, None) => return None,
            })
        });
        Some(changes.collect::<Vec<_>>().join("  "))
    }

    /// The part on a mount or over a bay's cell, by its place among the parts.
    pub fn holds(&self, spot: &At) -> Option<usize> {
        self.parts.iter().position(|part| match (&part.at, spot) {
            (Some(At::Mount(on)), At::Mount(mount)) => on == mount,
            (Some(At::Cell(corner)), At::Cell(cell)) => {
                let row = crate::base::rows::items()
                    .items
                    .iter()
                    .find(|row| row.r#ref == part.item);
                let (w, d) = row.map_or((1, 1), kbve_registry::vehicledb::footprint);
                corner.bay == cell.bay
                    && (corner.x..corner.x + w).contains(&cell.x)
                    && (corner.y..corner.y + d).contains(&cell.y)
            }
            _ => false,
        })
    }

    /// A part put on, if the drone still flies with it.
    pub fn fit(&mut self, part: Fitted) -> Result<(), Misfit> {
        let mut parts = self.parts.clone();
        parts.push(part);
        self.shield = self.flies(&parts)?;
        self.parts = parts;
        Ok(())
    }

    /// A part taken off, if the drone still flies without it; its item.
    pub fn take(&mut self, index: usize) -> Result<String, Misfit> {
        let mut parts = self.parts.clone();
        let part = parts.remove(index);
        self.shield = self.flies(&parts)?;
        self.parts = parts;
        Ok(part.item)
    }
}

/// The parts kept with the fleet put back on as the game starts; then kept
/// there as they change.
pub(super) fn keep(
    ships: Option<ResMut<Ships>>,
    mut fitting: ResMut<Fitting>,
    mut recalled: Local<bool>,
) {
    let Some(mut ships) = ships else {
        return;
    };
    if crate::base::dev::set("RENTEARTH_DRONE_FIT") {
        return;
    }
    let kept = ships.fit_of(FRAME).map_or(&[][..], |fit| &fit.parts);
    if !std::mem::replace(&mut *recalled, true) {
        for part in kept.iter().cloned() {
            let item = part.item.clone();
            if let Err(misfit) = fitting.fit(part) {
                warn!("drone: the {item} kept no longer fits: {misfit}");
            }
        }
    } else if fitting.is_changed() && fitting.parts != kept {
        ships.keep_fit(Fit {
            vehicle: FRAME.into(),
            parts: fitting.parts.clone(),
        });
    }
}

/// A drone's shield holds what its frame and its parts give: the player's
/// as it is fitted, an ally's bare.
pub(super) fn refit(fitting: Res<Fitting>, mut drones: Query<(&Drone, &mut Shield)>) {
    for (drone, mut shield) in &mut drones {
        let most = match drone.ally {
            None => fitting.shield,
            Some(_) => fitting.bare,
        };
        if shield.pool.most != most {
            shield.resize(most);
        }
    }
}
