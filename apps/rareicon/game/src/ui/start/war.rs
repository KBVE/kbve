//! War Sim's own page: the weather and the hour a war is fought under, set
//! before it is hosted. Apart from the Steam room, whose settings are the open
//! world's.

use bevy::prelude::*;
use kbve_i18n::I18n;
use rareicon_world::weather::{Sky, Weather};

use crate::front::{WarHour, WarSetup};
use crate::i18n::keys::front;

/// The value a setting's line shows under its name.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Setting {
    Sky,
    Hour,
}

fn sky_key(sky: Sky) -> &'static str {
    match sky {
        Sky::Forecast => front::WAR_SKY_FORECAST,
        Sky::Held(Weather::Clear) => front::WAR_SKY_CLEAR,
        Sky::Held(Weather::Overcast) => front::WAR_SKY_OVERCAST,
        Sky::Held(Weather::Rain) => front::WAR_SKY_RAIN,
        Sky::Held(Weather::Fog) => front::WAR_SKY_FOG,
    }
}

fn hour_key(hour: WarHour) -> &'static str {
    match hour {
        WarHour::Any => front::WAR_HOUR_ANY,
        WarHour::Dawn => front::WAR_HOUR_DAWN,
        WarHour::Noon => front::WAR_HOUR_NOON,
        WarHour::Dusk => front::WAR_HOUR_DUSK,
        WarHour::Midnight => front::WAR_HOUR_MIDNIGHT,
    }
}

pub(super) fn said(setting: Setting, setup: WarSetup) -> &'static str {
    match setting {
        Setting::Sky => sky_key(setup.sky),
        Setting::Hour => hour_key(setup.hour),
    }
}

pub(super) fn settings(
    setup: Res<WarSetup>,
    i18n: Res<I18n>,
    mut notes: Query<(&Setting, &mut Text)>,
) {
    for (setting, mut words) in &mut notes {
        let want = i18n.get(said(*setting, *setup));
        if words.0 != want {
            words.0 = want.to_string();
        }
    }
}
