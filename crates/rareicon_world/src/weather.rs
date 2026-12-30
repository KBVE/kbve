//! The world's weather, as a function of its clock: both ends that keep the
//! clock agree on it without being sent it, and a restart changes nothing. A
//! match may hold one weather instead, and says so with the hour.

use bevy_math::IVec2;
use once_cell::race::OnceBox;

use crate::WorldTime;
use crate::rule::Rule;

/// A weather with a part in the rules.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Weather {
    /// Nothing in the sky.
    #[default]
    Clear,
    /// Cloud, and nothing falling from it.
    Overcast,
    /// Rain, which makes damp ground mud.
    Rain,
    /// Fog, which closes in how far a body notices and sees.
    Fog,
}

impl Weather {
    /// Every weather, in the order the forecast weighs them.
    pub const ALL: [Weather; 4] = [
        Weather::Clear,
        Weather::Overcast,
        Weather::Rain,
        Weather::Fog,
    ];
}

/// What sky a world is under: the forecast's, or one weather held.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Sky {
    /// As docs/battledb's forecast rolls it from the clock.
    #[default]
    Forecast,
    /// One weather, whatever the clock.
    Held(Weather),
}

impl Sky {
    /// The weather at `now`.
    pub fn at(self, now: WorldTime) -> Weather {
        match self {
            Sky::Forecast => forecast(now),
            Sky::Held(weather) => weather,
        }
    }
}

/// Keeps the forecast's rolls off every other hash of a lattice cell.
const SALT: i32 = 0x5EA7;

/// The forecast row, read once: seconds a spell lasts and each weather's weight.
fn row() -> &'static (f64, [f32; Weather::ALL.len()]) {
    static ROW: OnceBox<(f64, [f32; Weather::ALL.len()])> = OnceBox::new();
    ROW.get_or_init(|| {
        let row = crate::stance::battles()
            .forecast
            .as_ref()
            .expect("docs/battledb has a forecast row");
        Box::new((
            f64::from(row.spell),
            [row.clear, row.overcast, row.rain, row.fog],
        ))
    })
}

/// Seconds one of the forecast's weathers holds for.
pub fn spell() -> f64 {
    row().0
}

/// The weather the forecast rolls for the spell `now` falls in: each spell's
/// own hash of its count, weighed by the row.
pub fn forecast(now: WorldTime) -> Weather {
    let (spell, weights) = row();
    let count = (now.elapsed / spell).floor() as i64;
    let cell = IVec2::new(count as i32, (count >> 32) as i32 ^ SALT);
    let whole: f32 = weights.iter().sum();
    let mut roll = crate::noise::unit(crate::noise::hash(cell)) * whole;
    for (weather, weight) in Weather::ALL.into_iter().zip(weights) {
        if roll < *weight {
            return weather;
        }
        roll -= weight;
    }
    Weather::Clear
}

/// How hard a spell's weather comes down: a drizzle or a storm, a haze or a
/// fog nobody sees through. Rolled from the clock as the weather is, so both
/// ends agree on it unsent, and a held sky is held at whatever its spell
/// rolls.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Strength {
    /// A drizzle, a haze.
    Light,
    /// Rain, a fog.
    #[default]
    Steady,
    /// A thunderstorm, a fog nobody sees far through.
    Heavy,
}

impl Strength {
    /// Every strength, lightest first.
    pub const ALL: [Strength; 3] = [Strength::Light, Strength::Steady, Strength::Heavy];

    /// How much of its weather's effect a spell this strong has, a steady
    /// one's whole.
    pub fn share(self) -> f32 {
        match self {
            Strength::Light => 0.5,
            Strength::Steady => 1.0,
            Strength::Heavy => 1.5,
        }
    }
}

/// Keeps the strength's rolls off the weather's own.
const STRENGTH_SALT: i32 = 0x5703;

/// Light, steady and heavy, weighed: a storm or a thick fog is the rarer.
const STRENGTHS: [f32; 3] = [0.4, 0.4, 0.2];

/// How hard the weather of the spell `now` falls in comes down.
pub fn strength(now: WorldTime) -> Strength {
    let count = (now.elapsed / spell()).floor() as i64;
    let cell = IVec2::new(count as i32, (count >> 32) as i32 ^ STRENGTH_SALT);
    let mut roll = crate::noise::unit(crate::noise::hash(cell)) * STRENGTHS.iter().sum::<f32>();
    for (strength, weight) in Strength::ALL.into_iter().zip(STRENGTHS) {
        if roll < weight {
            return strength;
        }
        roll -= weight;
    }
    Strength::Steady
}

/// [`sight_share`] as hard as the weather at `now` comes down: a haze takes
/// half what a fog does from sight, a thick fog half again more.
pub fn sight_share_at(weather: Weather, now: WorldTime) -> f32 {
    let lost = (1.0 - sight_share(weather)) * strength(now).share();
    (1.0 - lost).max(0.1)
}

/// How far bodies notice and see in `weather`, as a share of a clear day's:
/// [`Rule::Fog`]'s `less` in a fog.
pub fn sight_share(weather: Weather) -> f32 {
    match weather {
        Weather::Fog => Rule::Fog.share().less,
        _ => 1.0,
    }
}

/// What a body walks at on damp ground in `weather`, as a share of its pace:
/// [`Rule::Rain`]'s `less` in the rain, where the ground is mud.
pub fn mud_share(weather: Weather) -> f32 {
    match weather {
        Weather::Rain => Rule::Rain.share().less,
        _ => 1.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(seconds: f64) -> WorldTime {
        WorldTime { elapsed: seconds }
    }

    #[test]
    fn the_forecast_holds_for_a_spell_and_is_the_same_on_every_end() {
        let (spell, _) = *row();
        for n in 0..200 {
            let start = spell * f64::from(n);
            let weather = forecast(at(start));
            assert_eq!(forecast(at(start + spell * 0.5)), weather);
            assert_eq!(forecast(at(start + spell * 0.999)), weather);
        }
    }

    /// Over a long while every weather with a weight comes up about as often
    /// as its row weighs it.
    #[test]
    fn every_weather_comes_up_by_its_weight() {
        let (spell, weights) = *row();
        let whole: f32 = weights.iter().sum();
        let rolls = 20_000;
        let mut seen = [0usize; Weather::ALL.len()];
        for n in 0..rolls {
            let weather = forecast(at(spell * (f64::from(n) + 0.5)));
            seen[Weather::ALL.iter().position(|w| *w == weather).unwrap()] += 1;
        }
        for (weather, (count, weight)) in Weather::ALL.iter().zip(seen.iter().zip(weights)) {
            let share = *count as f32 / rolls as f32;
            assert!(
                (share - weight / whole).abs() < 0.02,
                "{weather:?} came up {share} against {}",
                weight / whole
            );
        }
    }

    #[test]
    fn a_held_sky_is_the_same_whatever_the_clock() {
        for n in 0..50 {
            assert_eq!(
                Sky::Held(Weather::Fog).at(at(f64::from(n) * 97.0)),
                Weather::Fog
            );
        }
    }

    #[test]
    fn fog_shortens_sight_and_rain_slows_on_mud_only_in_their_weather() {
        assert!(sight_share(Weather::Fog) < 1.0);
        assert!(mud_share(Weather::Rain) < 1.0);
        for weather in [Weather::Clear, Weather::Overcast, Weather::Rain] {
            assert_eq!(sight_share(weather), 1.0);
        }
        for weather in [Weather::Clear, Weather::Overcast, Weather::Fog] {
            assert_eq!(mud_share(weather), 1.0);
        }
    }

    #[test]
    fn a_spell_holds_one_strength_and_a_storm_is_the_rarest() {
        let spell = spell();
        let mut seen = [0usize; 3];
        for n in 0..6_000 {
            let start = spell * f64::from(n);
            let strength = super::strength(at(start + spell * 0.1));
            assert_eq!(super::strength(at(start + spell * 0.9)), strength);
            seen[Strength::ALL.iter().position(|s| *s == strength).unwrap()] += 1;
        }
        assert!(seen[2] < seen[0] && seen[2] < seen[1], "{seen:?}");
        assert!(seen.iter().all(|count| *count > 0));
    }

    #[test]
    fn a_thick_fog_shortens_sight_more_than_a_haze() {
        let spell = spell();
        let mut by = std::collections::HashMap::new();
        for n in 0..200 {
            let now = at(spell * (f64::from(n) + 0.5));
            by.insert(strength(now), sight_share_at(Weather::Fog, now));
            assert_eq!(sight_share_at(Weather::Clear, now), 1.0);
        }
        assert!(by[&Strength::Light] > by[&Strength::Steady]);
        assert!(by[&Strength::Steady] > by[&Strength::Heavy]);
        assert_eq!(by[&Strength::Steady], sight_share(Weather::Fog));
    }
}
