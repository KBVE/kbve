//! A quest's moments, said over the world one at a time: taken on, a step of
//! it done, ready to hand in, and handed in with what it paid. They wait out
//! a story scene.

use std::collections::VecDeque;

use bevy::prelude::*;
use bevy_quests::{ProtoQuestId, QuestRewards, QuestStep};
use kbve_i18n::I18n;

use super::Story;
use super::quests::Rows;
use super::rewards::{Coin, Earned, coins};
use crate::actors::camera::Eye;
use crate::items::kinds::{ItemDefs, Rarity};
use crate::ui::language::keys::quest as said;
use crate::ui::{
    self, ACCENT, Ease, FAINT, Framed, GLOW, How, INK, Leaving, Look, Looks, PLATE, Reveal, Tint,
    WARN,
};

/// Seconds a moment stays up, and one that pays.
const UP: f32 = 3.4;
const PAID: f32 = 5.5;
/// Seconds before its edge dims, and for its line to be drawn across.
const LIT: f32 = 0.9;
const SWEEP: f32 = 0.5;
/// Seconds before the first of what it pays comes up, and each after it.
const PAYS: f32 = 0.55;
const EACH: f32 = 0.16;
/// Laid-out pixels its line is across.
const ACROSS: f32 = 300.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum What {
    Accepted,
    /// On to this step.
    Met(&'static QuestStep),
    Ready,
    Done,
}

/// A moment of a quest, and what it paid.
#[derive(Message, Clone, Debug, PartialEq)]
pub struct Happened {
    pub quest: ProtoQuestId,
    pub what: What,
    pub paid: QuestRewards,
}

impl Happened {
    fn pays(&self) -> bool {
        let more = |n: Option<i32>| n.is_some_and(|n| n > 0);
        more(self.paid.currency) || more(self.paid.xp) || !self.paid.items.is_empty()
    }

    fn stays(&self) -> f32 {
        if self.pays() { PAID } else { UP }
    }
}

/// A moment that is up, and for how long yet.
#[derive(Component)]
pub(super) struct Moment {
    left: f32,
    of: Happened,
}

/// The piece whose edge is lit as it comes up.
#[derive(Component)]
pub(super) struct Plate;

#[derive(Component)]
pub(super) struct Sweeps(f32);

pub struct MomentsPlugin;

impl Plugin for MomentsPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<Happened>().add_systems(
            Update,
            (shown, calmed, sweep)
                .chain()
                .after(super::play)
                .in_set(crate::base::Phase::React),
        );
    }
}

/// What a step asks first, as it is told.
pub(super) fn goal(step: &QuestStep) -> &str {
    let first = step
        .objectives
        .first()
        .map(|goal| goal.description.as_str());
    first
        .filter(|words| !words.is_empty())
        .or(step.title.as_deref())
        .unwrap_or_default()
}

#[allow(clippy::too_many_arguments)]
fn shown(
    mut commands: Commands,
    time: Res<Time<Real>>,
    story: Res<Story>,
    (rows, earned, words): (Res<Rows>, Res<Earned>, Res<I18n>),
    defs: Option<Res<ItemDefs>>,
    eye: Query<Entity, With<Eye>>,
    mut happened: MessageReader<Happened>,
    mut up: Query<(Entity, &mut Moment, Has<Leaving>)>,
    mut waiting: Local<VecDeque<Happened>>,
) {
    waiting.extend(happened.read().cloned());
    for (root, mut moment, leaving) in &mut up {
        if story.0.is_some() {
            if !leaving && moment.left > moment.of.stays() / 2.0 {
                waiting.push_front(moment.of.clone());
            }
            commands.entity(root).despawn();
            continue;
        }
        moment.left -= time.delta_secs().min(0.1);
        if moment.left <= 0.0 && !leaving {
            commands.entity(root).insert(Leaving);
        }
    }
    if waiting.is_empty() || story.0.is_some() || !up.is_empty() {
        return;
    }
    let (Ok(eye), Some(next)) = (eye.single(), waiting.pop_front()) else {
        return;
    };
    let Some(quest) = rows.0.get(next.quest) else {
        return;
    };
    let kinds = defs.as_deref();
    let label = words.get(match next.what {
        What::Accepted => said::ACCEPTED,
        What::Met(_) => said::MET,
        What::Ready => said::READY,
        What::Done => said::DONE,
    });
    let under = match next.what {
        What::Accepted => quest.steps.first().map(goal),
        What::Met(step) => Some(goal(step)),
        What::Ready | What::Done => None,
    };
    let under = under
        .filter(|goal| !goal.is_empty())
        .map(|goal| words.fmt(said::NEXT, &[("goal", &goal)]));
    let held = !next.paid.items.is_empty() && !earned.0.items.is_empty();
    let held = held.then(|| words.get(said::HELD));
    let chips = chips(&next.paid, kinds, &words);

    let root = commands
        .spawn((
            Moment {
                left: next.stays(),
                of: next.clone(),
            },
            UiTargetCamera(eye),
            Pickable::IGNORE,
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                top: Val::Percent(13.0),
                justify_content: JustifyContent::Center,
                ..default()
            },
        ))
        .id();
    let mut lit = Ease::after(0.0);
    lit.light(true);
    let plate = commands
        .spawn((
            Plate,
            Looks {
                rest: Look::default(),
                lit: Look::default(),
                from: Vec2::new(0.0, -30.0),
            },
            lit,
            Pickable::IGNORE,
            Node {
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                min_width: ui::px(400.0),
                padding: UiRect::axes(ui::px(30.0), ui::px(14.0)),
                row_gap: ui::px(5.0),
                ..default()
            },
            ChildOf(root),
        ))
        .id();
    ui::frame(
        &mut commands,
        plate,
        Framed::new(PLATE, ui::EDGE).lit(PLATE, ACCENT, GLOW),
    );
    let mut said = |words: &str, size: f32, colour: Color, wait: f32| {
        commands
            .spawn((
                ui::heading(words, size, colour),
                Looks::still(Look {
                    ink: colour,
                    ..default()
                }),
                Ease::after(wait),
                Pickable::IGNORE,
                ChildOf(plate),
            ))
            .id()
    };
    let label = label.to_uppercase();
    let top = said("", 14.0, ACCENT, 0.0);
    said(&quest.title, 30.0, INK, 0.12);
    commands
        .entity(top)
        .insert(Reveal::new(label, How::Decrypted, 0.45));
    commands.spawn((
        Sweeps(0.0),
        Looks::still(Look {
            fill: ACCENT,
            ..default()
        }),
        Ease::after(0.12),
        UiTransform::from_scale(Vec2::new(0.0, 1.0)),
        Pickable::IGNORE,
        Node {
            width: ui::px(ACROSS),
            height: ui::px(2.0),
            margin: UiRect::vertical(ui::px(3.0)),
            ..default()
        },
        BackgroundColor(Color::NONE),
        ChildOf(plate),
    ));
    let mut said = |words: &str, colour: Color, wait: f32| {
        commands.spawn((
            ui::text(words, 14.0, colour),
            Looks::still(Look {
                ink: colour,
                ..default()
            }),
            Ease::after(wait),
            Pickable::IGNORE,
            ChildOf(plate),
        ));
    };
    if let Some(under) = under {
        said(&under, FAINT, 0.3);
    }
    if let Some(held) = held {
        said(held, WARN, PAYS + EACH * chips.len() as f32);
    }
    if chips.is_empty() {
        return;
    }
    let row = commands
        .spawn((
            Node {
                column_gap: ui::px(20.0),
                row_gap: ui::px(4.0),
                margin: UiRect::vertical(ui::px(4.0)),
                max_width: ui::px(620.0),
                flex_wrap: FlexWrap::Wrap,
                justify_content: JustifyContent::Center,
                ..default()
            },
            Pickable::IGNORE,
            ChildOf(plate),
        ))
        .id();
    for (nth, chip) in chips.iter().enumerate() {
        put(&mut commands, row, chip, PAYS + EACH * nth as f32);
    }
}

/// One thing paid, as it is drawn: a coin or a gem's colour, and its words.
struct Chip {
    disc: Option<Color>,
    round: bool,
    words: String,
    ink: Color,
}

fn chips(paid: &QuestRewards, defs: Option<&ItemDefs>, words: &I18n) -> Vec<Chip> {
    let money = coins(paid.currency.unwrap_or(0).max(0) as u32).map(|(coin, many)| Chip {
        disc: Some(match coin {
            Coin::Gold => Color::srgb(1.0, 0.8, 0.25),
            Coin::Silver => Color::srgb(0.8, 0.83, 0.88),
            Coin::Copper => Color::srgb(0.8, 0.46, 0.24),
        }),
        round: true,
        words: many.to_string(),
        ink: INK,
    });
    let xp = paid.xp.filter(|xp| *xp > 0).map(|xp| Chip {
        disc: None,
        round: false,
        words: words.fmt(said::XP, &[("xp", &xp)]),
        ink: ACCENT,
    });
    let items = paid.items.iter().map(|item| {
        let def = defs.and_then(|defs| defs.get(&item.item_ref));
        let colour = def.map_or(Rarity::Common, |def| def.rarity).colour();
        let name = def.map_or(item.item_ref.as_str(), |def| def.name.as_str());
        Chip {
            disc: Some(colour),
            round: false,
            words: match item.amount {
                1 => name.to_owned(),
                many => format!("{name} x{many}"),
            },
            ink: INK,
        }
    });
    money.chain(xp).chain(items).collect()
}

/// A chip come up into `row` after `wait` seconds.
fn put(commands: &mut Commands, row: Entity, chip: &Chip, wait: f32) {
    let piece = commands
        .spawn((
            Looks {
                rest: Look::default(),
                lit: Look::default(),
                from: Vec2::new(0.0, 16.0),
            },
            Ease::after(wait),
            Pickable::IGNORE,
            Node {
                align_items: AlignItems::Center,
                column_gap: ui::px(6.0),
                ..default()
            },
            ChildOf(row),
        ))
        .id();
    if let Some(disc) = chip.disc {
        let round = if chip.round { 7.0 } else { 2.0 };
        commands.spawn((
            Looks::still(Look {
                fill: disc,
                ..default()
            }),
            Ease::after(wait),
            Pickable::IGNORE,
            Node {
                width: ui::px(13.0),
                height: ui::px(13.0),
                border_radius: BorderRadius::all(ui::px(round)),
                ..default()
            },
            BackgroundColor(Color::NONE),
            ChildOf(piece),
        ));
    }
    commands.spawn((
        ui::heading(&chip.words, 17.0, chip.ink),
        Tint {
            by: piece,
            rest: chip.ink,
            lit: chip.ink,
        },
        Pickable::IGNORE,
        ChildOf(piece),
    ));
}

/// A plate's edge dims once it has been up a moment, unless it pays.
fn calmed(moments: Query<(&Moment, &Children)>, mut plates: Query<&mut Ease, With<Plate>>) {
    for (moment, children) in &moments {
        if moment.of.pays() || moment.left > moment.of.stays() - LIT {
            continue;
        }
        for &child in children {
            if plates.get(child).is_ok_and(|ease| ease.lights())
                && let Ok(mut ease) = plates.get_mut(child)
            {
                ease.light(false);
            }
        }
    }
}

fn sweep(time: Res<Time<Real>>, mut lines: Query<(&mut Sweeps, &mut UiTransform)>) {
    for (mut line, mut at) in &mut lines {
        if line.0 >= 1.0 {
            continue;
        }
        line.0 = (line.0 + time.delta_secs().min(0.1) / SWEEP).min(1.0);
        at.scale.x = 1.0 - (1.0 - line.0).powi(3);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::base::rows::quests;

    fn world() -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<Story>()
            .init_resource::<Rows>()
            .init_resource::<Earned>()
            .insert_resource(crate::ui::language::words("en"))
            .insert_resource(ItemDefs::read())
            .add_message::<Happened>()
            .add_systems(Update, (shown, calmed, sweep).chain());
        app.world_mut().spawn(Eye);
        app
    }

    fn tell(app: &mut App, what: What) {
        let quest = quests().id_for_ref("rentearth-zero-hour").unwrap();
        app.world_mut().write_message(Happened {
            quest,
            what,
            paid: default(),
        });
    }

    fn up(app: &mut App) -> Vec<What> {
        let mut moments = app.world_mut().query::<&Moment>();
        moments.iter(app.world()).map(|m| m.of.what).collect()
    }

    #[test]
    fn moments_come_one_at_a_time_and_wait_out_a_scene() {
        let mut app = world();
        tell(&mut app, What::Accepted);
        tell(&mut app, What::Ready);
        app.update();
        app.update();
        assert_eq!(up(&mut app), [What::Accepted]);

        app.world_mut().resource_mut::<Story>().0 = super::super::tests::a_scene();
        app.update();
        app.update();
        assert!(up(&mut app).is_empty(), "nothing over a scene");
        app.world_mut().resource_mut::<Story>().0 = None;
        app.update();
        app.update();
        assert_eq!(up(&mut app), [What::Accepted], "said again after it");

        let mut moments = app.world_mut().query::<(Entity, &Moment)>();
        let (root, _) = moments.single(app.world()).unwrap();
        app.world_mut().despawn(root);
        app.update();
        app.update();
        assert_eq!(up(&mut app), [What::Ready]);
    }

    #[test]
    fn what_is_paid_is_said_coin_by_coin_and_item_by_item() {
        let words = crate::ui::language::words("en");
        let defs = ItemDefs::read();
        let outcome = quests().get_by_ref("rentearth-zero-hour").unwrap().outcomes[0].clone();
        let said: Vec<_> = chips(&outcome.rewards.unwrap(), Some(&defs), &words)
            .into_iter()
            .map(|chip| chip.words)
            .collect();
        assert_eq!(said, ["25", "+250 xp", "Crystal Bar x2", "MedKit x3"]);
    }
}
