//! What a new player is told once, at the foot of the screen: how to draw a
//! weapon, sit and get up. Each is gone for good once it has been done.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::time::Duration;

use bevy::prelude::*;
use bevy::time::common_conditions::on_real_timer;

use super::{Said, key, px};
use crate::actors::camera::Eye;
use crate::actors::model::Weapon;
use crate::actors::people::Player;
use crate::base::Screen;
use crate::base::{kept, save};
use crate::craft::seat::{Sitting, chair_of};
use crate::craft::ship::Aboard;
use crate::items::cooking::Galley;
use crate::places::scene::pieces::Placed;
use crate::ui::inventory::Open;
use crate::ui::language::keys::tips as words;
use crate::ui::story::Story;

/// Metres off a chair the player is told of sitting.
const NEAR: f32 = 4.0;
/// Pixels off the foot of the screen.
const OVER: f32 = 46.0;
const EVERY: Duration = Duration::from_millis(250);

pub struct TipsPlugin;

impl Plugin for TipsPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(Learnt::found())
            .add_systems(Update, tell.run_if(on_real_timer(EVERY)));
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Tip {
    Draw,
    Sit,
    Rise,
}

impl Tip {
    fn name(self) -> &'static str {
        match self {
            Self::Draw => "draw",
            Self::Sit => "sit",
            Self::Rise => "rise",
        }
    }

    fn shown(self) -> (Said, Said) {
        match self {
            Self::Draw => (Said::plain("X"), Said::key(words::DRAW)),
            Self::Sit => (Said::key(words::CLICK), Said::key(words::SIT)),
            Self::Rise => (Said::plain("W"), Said::key(words::RISE)),
        }
    }
}

/// What the player is doing, as the tips go by.
#[derive(Clone, Copy, Default, Debug)]
struct Doing {
    drawn: bool,
    sat: bool,
    flying: bool,
    by_chair: bool,
}

/// What the player has done once, by name.
#[derive(Resource, Default)]
struct Learnt {
    done: BTreeSet<String>,
    was_sat: bool,
}

impl Learnt {
    fn file() -> Option<PathBuf> {
        Some(save::folder()?.join("tips.json"))
    }

    fn found() -> Self {
        let done = Self::file().and_then(|file| kept::open_json(&file).held());
        Self {
            done: done.unwrap_or_default(),
            was_sat: false,
        }
    }

    fn knows(&self, tip: Tip) -> bool {
        self.done.contains(tip.name())
    }

    /// Marks what `doing` shows has been learnt, and whether any was new.
    fn learn(&mut self, doing: Doing) -> bool {
        let rose = std::mem::replace(&mut self.was_sat, doing.sat) && !doing.sat;
        let learnt = [
            (doing.drawn, Tip::Draw),
            (doing.sat, Tip::Sit),
            (rose, Tip::Rise),
        ];
        let before = self.done.len();
        let new = learnt.into_iter().filter(|(done, _)| *done);
        self.done.extend(new.map(|(_, tip)| tip.name().to_owned()));
        self.done.len() > before
    }

    fn next(&self, doing: Doing) -> Option<Tip> {
        let tip = match doing {
            Doing { flying: true, .. } => return None,
            Doing { sat: true, .. } => Tip::Rise,
            Doing { by_chair: true, .. } if !self.knows(Tip::Sit) => Tip::Sit,
            _ => Tip::Draw,
        };
        (!self.knows(tip)).then_some(tip)
    }
}

#[derive(Component)]
struct Line(Tip);

type Doer<'a> = (
    &'a GlobalTransform,
    Option<&'a Weapon>,
    Has<Sitting>,
    Has<Aboard>,
);

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn tell(
    mut commands: Commands,
    mut learnt: ResMut<Learnt>,
    player: Query<Doer, With<Player>>,
    chairs: Query<(&Placed, &GlobalTransform)>,
    (screen, story, bag, galley): (
        Res<State<Screen>>,
        Option<Res<Story>>,
        Option<Res<Open>>,
        Option<Res<Galley>>,
    ),
    eye: Query<Entity, With<Eye>>,
    lines: Query<(Entity, &Line)>,
) {
    let (Ok((at, weapon, sat, flying)), Ok(eye)) = (player.single(), eye.single()) else {
        return;
    };
    let playing = *screen.get() == Screen::Playing;
    let from = at.translation();
    let mut doing = Doing {
        drawn: weapon.is_some_and(|weapon| weapon.drawn),
        sat,
        flying,
        by_chair: false,
    };
    if playing && !learnt.knows(Tip::Sit) {
        doing.by_chair = chairs.iter().any(|(placed, at)| {
            at.translation().distance_squared(from) < NEAR * NEAR && chair_of(placed).is_some()
        });
    }
    if playing && learnt.learn(doing) {
        info!("tips: {:?}", learnt.done);
        if let Some(file) = Learnt::file() {
            let done = learnt.done.clone();
            bevy::tasks::IoTaskPool::get()
                .spawn(async move {
                    if let Err(error) = kept::write(&file, &done) {
                        warn!("tips: not written to {}: {error}", file.display());
                    }
                })
                .detach();
        }
    }
    let busy = !playing
        || story.is_some_and(|story| story.0.is_some())
        || bag.is_some_and(|bag| bag.0)
        || galley.is_some_and(|galley| galley.up())
        || weapon.is_none() && !sat && !doing.by_chair;
    let tip = learnt.next(doing).filter(|_| !busy);
    if lines.iter().map(|(_, line)| line.0).eq(tip) {
        return;
    }
    for (line, _) in &lines {
        commands.entity(line).despawn();
    }
    let Some(tip) = tip else {
        return;
    };
    let line = commands
        .spawn((
            Line(tip),
            UiTargetCamera(eye),
            GlobalZIndex(40),
            Node {
                position_type: PositionType::Absolute,
                bottom: px(OVER),
                width: Val::Percent(100.0),
                justify_content: JustifyContent::Center,
                padding: UiRect::vertical(px(6.0)),
                ..default()
            },
            super::band(super::SHADE.with_alpha(0.6)),
            Pickable::IGNORE,
        ))
        .id();
    key(&mut commands, line, tip.shown(), super::scale() * 1.2);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_is_told_till_it_is_done() {
        let mut learnt = Learnt::default();
        let idle = Doing::default();
        assert_eq!(learnt.next(idle), Some(Tip::Draw));
        let by_chair = Doing {
            by_chair: true,
            ..idle
        };
        assert_eq!(learnt.next(by_chair), Some(Tip::Sit));
        let sat = Doing { sat: true, ..idle };
        assert!(learnt.learn(sat));
        assert_eq!(learnt.next(sat), Some(Tip::Rise));
        let flying = Doing {
            flying: true,
            ..sat
        };
        assert_eq!(learnt.next(flying), None);
        assert!(learnt.learn(idle), "up again");
        assert_eq!(learnt.next(sat), None);
        assert_eq!(learnt.next(by_chair), Some(Tip::Draw));
        assert!(learnt.learn(Doing {
            drawn: true,
            ..idle
        }));
        assert_eq!(learnt.next(idle), None);
        assert!(!learnt.learn(idle));
    }
}
