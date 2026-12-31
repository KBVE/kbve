//! Quests, run here: each player's [`Journal`], the deeds the world reports
//! against it as [`Did`], what a quest pays when done, and the journal put on
//! the player's body for its owner to read.

use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use lightyear::prelude::*;
use mmorpg_net::dim2::{Companion, Gathered, Position, Storey};
use mmorpg_net::{GameChannel, PlayerId};
use rareicon_world::items::{self, Item, Stack};
use rareicon_world::money::Purse;
use rareicon_world::quests::{self, Deed, Journal, Moved, QuestRewards};

use crate::converse::{Lines, Memories};
use crate::pack::Carrying;
use crate::payout::Ledger;

/// Something the player on `link` did that a quest may count.
#[derive(Message, Clone, Debug)]
pub struct Did {
    pub link: Entity,
    pub deed: Deed,
}

/// A quest offered to the player on `link`, by a conversation.
#[derive(Message, Clone, Debug)]
pub struct Offered {
    pub link: Entity,
    pub quest: String,
}

/// Where a module reports a deed: absent in an app with no quests, so a
/// module's own tests need not add them.
pub(crate) type Tell<'w> = Option<ResMut<'w, Messages<Did>>>;

/// `deed` reported for the player on `link`, where quests are kept.
pub(crate) fn tell(tell: &mut Tell, link: Entity, deed: Deed) {
    if let Some(did) = tell.as_deref_mut() {
        did.write(Did { link, deed });
    }
}

/// Every player's journal, by their number.
#[derive(Resource, Default, Debug)]
pub(crate) struct Journals(pub(crate) HashMap<u64, Journal>);

impl Journals {
    /// The state `bevy_kbve_dialogue` asks of `quest` for `player`.
    pub(crate) fn state(&self, player: u64, quest: &str) -> i32 {
        self.0
            .get(&player)
            .map_or(0, |journal| journal.status(quest))
    }
}

/// A player's own body, whether or not they are driving it: taking over a
/// companion moves `Driven`, not the journal.
type OwnBody = (With<PlayerId>, Without<Companion>);

pub struct QuestsPlugin;

impl Plugin for QuestsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Journals>()
            .init_resource::<Ledger>()
            .add_message::<Did>()
            .add_message::<Offered>()
            .add_systems(
                PostUpdate,
                (
                    welcome,
                    offered,
                    flags.run_if(
                        resource_changed::<Journals>.or_eager(resource_changed::<Memories>),
                    ),
                    hear,
                    post,
                )
                    .chain(),
            );
    }
}

/// A player arriving is given the first quest, unless their journal has it.
fn welcome(
    mut journals: ResMut<Journals>,
    arrived: Query<&PlayerId, (Added<PlayerId>, Without<Companion>)>,
) {
    let Some(first) = quests::quest(quests::FIRST) else {
        return;
    };
    for id in &arrived {
        let journal = journals.0.entry(id.0).or_default();
        journal.mend(quests::quest);
        journal.start(first);
    }
}

fn offered(
    mut journals: ResMut<Journals>,
    mut offers: MessageReader<Offered>,
    players: Query<(&PlayerId, &ControlledBy), OwnBody>,
) {
    for offer in offers.read() {
        let (Some(quest), Some(player)) =
            (quests::quest(&offer.quest), player_of(&players, offer.link))
        else {
            continue;
        };
        journals.0.entry(player).or_default().start(quest);
    }
}

fn player_of(players: &Query<(&PlayerId, &ControlledBy), OwnBody>, link: Entity) -> Option<u64> {
    players
        .iter()
        .find(|(_, by)| by.owner == link)
        .map(|(id, _)| id.0)
}

/// Each flag a player's quests want that their conversations have set.
fn flags(
    journals: Res<Journals>,
    lines: Res<Lines>,
    memories: Res<Memories>,
    players: Query<(&PlayerId, &ControlledBy), OwnBody>,
    mut did: MessageWriter<Did>,
) {
    for (id, by) in &players {
        let (Some(journal), Some(memory)) = (journals.0.get(&id.0), memories.0.get(&id.0)) else {
            continue;
        };
        for name in journal.flags_wanted(quests::quest) {
            if lines.book.flag(name).is_some_and(|flag| memory.flag(flag)) {
                did.write(Did {
                    link: by.owner,
                    deed: Deed::Flag(name.to_string()),
                });
            }
        }
    }
}

/// A player's body, its purse and its bag, to be paid into.
type Payee = (
    &'static PlayerId,
    &'static ControlledBy,
    &'static Position,
    Option<&'static Storey>,
    &'static mut Purse,
    &'static mut Carrying,
);

/// Each deed counted against its player's journal; a step done pays its own
/// rewards, and a quest finished pays out and hands on to the next it names.
fn hear(
    mut journals: ResMut<Journals>,
    mut did: MessageReader<Did>,
    mut payees: Query<Payee, OwnBody>,
    mut spills: MessageWriter<crate::lying::Spill>,
    mut ledger: ResMut<Ledger>,
    mut senders: Query<&mut MessageSender<Gathered>>,
) {
    for told in did.read() {
        let Some((id, _, at, storey, mut purse, mut bag)) =
            payees.iter_mut().find(|(_, by, ..)| by.owner == told.link)
        else {
            continue;
        };
        let Some(journal) = journals.0.get_mut(&id.0) else {
            continue;
        };
        let ground = (
            at.0,
            storey
                .copied()
                .unwrap_or_else(|| rareicon_world::structures::storey_at(at.0)),
        );
        for moved in journal.hear(&told.deed, quests::quest) {
            let (Moved::Stepped(done, step) | Moved::Finished(done, step)) = &moved else {
                continue;
            };
            let Some(quest) = quests::quest(done) else {
                continue;
            };
            let step_rewards = quest
                .steps
                .get(usize::from(*step))
                .and_then(|step| step.step_rewards.as_ref());
            let finished = matches!(moved, Moved::Finished(..));
            let rewards = step_rewards
                .into_iter()
                .chain(quest.rewards.as_ref().filter(|_| finished));
            for rewards in rewards {
                let Some((skill, xp)) =
                    pay(done, rewards, &mut purse, &mut bag, ground, &mut spills)
                else {
                    continue;
                };
                let total = ledger.credit(id.0, skill, xp);
                if let Ok(mut sender) = senders.get_mut(told.link) {
                    sender.send::<GameChannel>(Gathered {
                        skill: skill.to_string(),
                        xp,
                        total,
                        items: Vec::new(),
                        at: at.0,
                    });
                }
                for next in &rewards.unlock_quest_refs {
                    if let Some(next) = quests::quest(next) {
                        journal.start(next);
                    }
                }
            }
            if !finished {
                continue;
            }
            if let Some(next) = quest.next_quest_ref.as_deref().and_then(quests::quest) {
                journal.start(next);
            }
        }
    }
}

/// `rewards` into `purse` and `bag`, spilling at `ground`; the experience is
/// returned for the caller to credit, and a kind rareicon does not keep is warned of.
fn pay<'r>(
    quest: &str,
    rewards: &'r QuestRewards,
    purse: &mut Purse,
    bag: &mut Carrying,
    (at, storey): (Vec2, Storey),
    spills: &mut MessageWriter<crate::lying::Spill>,
) -> Option<(&'r str, u32)> {
    if let Some(coin) = rewards.currency.filter(|coin| *coin > 0) {
        purse.take(coin as u64);
    }
    for given in &rewards.items {
        let (Some(key), Ok(count)) = (items::key_of(&given.item_ref), u16::try_from(given.amount))
        else {
            warn!("{quest} rewards {} it cannot give", given.item_ref);
            continue;
        };
        let stack = Stack::new(Item::Thing(key), count);
        crate::lying::bag_or_spill(&mut bag.0, stack, at, storey, spills);
    }
    for unpaid in unpaid(rewards) {
        warn!("{quest} rewards {unpaid}, which rareicon does not pay");
    }
    experience(rewards)
}

/// The profession `rewards` teaches and how much, if it names a real one.
fn experience(rewards: &QuestRewards) -> Option<(&str, u32)> {
    let xp = u32::try_from(rewards.xp?).ok().filter(|xp| *xp > 0)?;
    let skill = rewards.xp_skill_ref.as_deref()?;
    crate::payout::professions()
        .professions()
        .iter()
        .any(|trade| trade.r#ref == skill)
        .then_some((skill, xp))
}

/// Each kind in `rewards` that a quest finished in rareicon would not pay.
fn unpaid(rewards: &QuestRewards) -> Vec<&'static str> {
    let mut unpaid = Vec::new();
    if rewards.xp.is_some_and(|xp| xp > 0) && experience(rewards).is_none() {
        unpaid.push("experience in no profession it keeps");
    }
    if rewards.reputation_amount.is_some_and(|amount| amount != 0)
        || rewards.reputation_faction.is_some()
    {
        unpaid.push("reputation");
    }
    if !rewards.bonuses.is_empty() {
        unpaid.push("bonuses");
    }
    if rewards.achievement.is_some() {
        unpaid.push("an achievement");
    }
    if rewards.unlock_ref.is_some() {
        unpaid.push("an unlock");
    }
    unpaid
}

/// Each player's journal on their body, written only when it differs.
fn post(
    mut commands: Commands,
    journals: Res<Journals>,
    bodies: Query<(Entity, &PlayerId, Option<&Journal>), OwnBody>,
) {
    for (body, id, shown) in &bodies {
        let Some(journal) = journals.0.get(&id.0) else {
            continue;
        };
        let same = shown.is_some_and(|Journal { player, open, done }| {
            *player == id.0 && *open == journal.open && *done == journal.done
        });
        if !same {
            commands.entity(body).try_insert(Journal {
                player: id.0,
                ..journal.clone()
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::Claim;

    const TOLL: &str = "friendslop-third-plank";
    const ACTIVE: i32 = 3;
    const DONE: i32 = 5;

    /// Every flag told to the quests.
    #[derive(Resource, Default)]
    struct Told(Vec<String>);

    fn note(mut did: MessageReader<Did>, mut told: ResMut<Told>) {
        for did in did.read() {
            if let Deed::Flag(flag) = &did.deed {
                told.0.push(flag.clone());
            }
        }
    }

    fn on(link: Entity) -> ControlledBy {
        ControlledBy {
            owner: link,
            lifetime: default(),
        }
    }

    fn joined(app: &mut App) -> (Entity, Entity) {
        let link = app.world_mut().spawn_empty().id();
        let body = app
            .world_mut()
            .spawn((
                PlayerId(7),
                on(link),
                Position(Vec2::ZERO),
                Purse::default(),
                Carrying::default(),
            ))
            .id();
        (link, body)
    }

    fn by_the_crossing() -> (App, Entity, Entity) {
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            crate::converse::ConversePlugin,
            QuestsPlugin,
        ))
        .add_message::<crate::lying::Spill>()
        .init_resource::<Told>()
        .add_systems(Last, note);
        let (link, body) = joined(&mut app);
        updates(&mut app);
        (app, link, body)
    }

    fn updates(app: &mut App) {
        for _ in 0..4 {
            app.update();
        }
    }

    fn pay_toll(app: &mut App) {
        let flag = app
            .world()
            .resource::<Lines>()
            .book
            .flag("marlow_toll_paid")
            .unwrap();
        let mut memories = app.world_mut().resource_mut::<Memories>();
        memories.0.entry(7).or_default().set_flag(flag, true);
    }

    fn take(app: &mut App, link: Entity) {
        app.world_mut().write_message(Offered {
            link,
            quest: TOLL.into(),
        });
    }

    fn stands(app: &App) -> i32 {
        app.world().resource::<Journals>().state(7, TOLL)
    }

    #[test]
    fn a_toll_paid_before_the_quest_is_taken_counts() {
        let (mut app, link, _) = by_the_crossing();
        pay_toll(&mut app);
        updates(&mut app);
        take(&mut app, link);
        updates(&mut app);
        assert_eq!(stands(&app), DONE);
    }

    #[test]
    fn a_toll_paid_after_the_quest_is_taken_counts() {
        let (mut app, link, _) = by_the_crossing();
        take(&mut app, link);
        updates(&mut app);
        assert_eq!(stands(&app), ACTIVE, "unpaid, it stays open");
        assert!(app.world().resource::<Told>().0.is_empty());
        pay_toll(&mut app);
        updates(&mut app);
        assert_eq!(stands(&app), DONE);
    }

    #[test]
    fn a_flag_still_set_finishes_and_pays_its_quest_only_once() {
        let (mut app, link, body) = by_the_crossing();
        pay_toll(&mut app);
        for _ in 0..3 {
            take(&mut app, link);
            updates(&mut app);
        }
        assert_eq!(
            app.world().resource::<Told>().0,
            ["marlow_toll_paid".to_string()]
        );
        let journal = &app.world().resource::<Journals>().0[&7];
        assert_eq!(journal.done, [TOLL.to_string()]);
        assert!(journal.open.iter().all(|open| open.quest != TOLL));
        assert_eq!(app.world().get::<Purse>(body), Some(&Purse(20)));
        assert_eq!(app.world().resource::<Ledger>().xp(7, "foraging"), 40);
    }

    #[test]
    fn the_crossings_other_errands_finish_and_pay_coin_and_experience() {
        let (mut app, link, body) = by_the_crossing();
        let settle = |app: &mut App, flags: [&str; 2], quest: &str| {
            for name in flags {
                let flag = app.world().resource::<Lines>().book.flag(name).unwrap();
                let mut memories = app.world_mut().resource_mut::<Memories>();
                memories.0.entry(7).or_default().set_flag(flag, true);
            }
            app.world_mut().write_message(Offered {
                link,
                quest: quest.into(),
            });
            updates(app);
            assert_eq!(app.world().resource::<Journals>().state(7, quest), DONE);
        };
        settle(
            &mut app,
            ["wren_taught_bitterroot", "cleric_taught_the_dressing"],
            "friendslop-bitterroot",
        );
        assert_eq!(app.world().get::<Purse>(body), Some(&Purse(15)));
        assert_eq!(app.world().resource::<Ledger>().xp(7, "foraging"), 60);
        settle(
            &mut app,
            ["tam_guessed_the_mechs", "mage_weighed_the_guess"],
            "friendslop-mech-watch",
        );
        assert_eq!(app.world().get::<Purse>(body), Some(&Purse(40)));
        assert_eq!(app.world().resource::<Ledger>().xp(7, "wandcraft"), 80);
    }

    #[test]
    fn a_reward_pays_coin_items_and_experience() {
        use bevy::ecs::system::RunSystemOnce;
        use rareicon_world::quests::QuestItemReward;
        let rewards = QuestRewards {
            currency: Some(15),
            xp: Some(30),
            xp_skill_ref: Some("mining".into()),
            items: vec![QuestItemReward {
                item_ref: "ruby".into(),
                amount: 2,
                ..default()
            }],
            ..default()
        };
        let mut app = App::new();
        app.add_message::<crate::lying::Spill>();
        let (purse, bag, taught) = app
            .world_mut()
            .run_system_once(move |mut spills: MessageWriter<crate::lying::Spill>| {
                let mut purse = Purse::default();
                let mut bag = Carrying(items::Pack::of(4));
                let ground = (
                    Vec2::ZERO,
                    rareicon_world::structures::storey_at(Vec2::ZERO),
                );
                let taught =
                    super::pay("test", &rewards, &mut purse, &mut bag, ground, &mut spills)
                        .map(|(skill, xp)| (skill.to_string(), xp));
                (purse, bag, taught)
            })
            .unwrap();
        assert_eq!(purse, Purse(15));
        let ruby = Item::Thing(items::key_of("ruby").unwrap());
        let held: u16 = bag
            .0
            .slots
            .iter()
            .flatten()
            .filter(|stack| stack.item == ruby)
            .map(|stack| stack.count)
            .sum();
        assert_eq!(held, 2);
        assert_eq!(taught, Some(("mining".to_string(), 30)));
    }

    #[test]
    fn a_reward_rareicon_keeps_no_count_of_is_named_unpaid() {
        let rewards = QuestRewards {
            xp: Some(40),
            reputation_amount: Some(2),
            reputation_faction: Some("marlow".into()),
            ..default()
        };
        assert_eq!(
            unpaid(&rewards),
            ["experience in no profession it keeps", "reputation"]
        );
        let elsewhere = QuestRewards {
            xp: Some(40),
            xp_skill_ref: Some("piloting".into()),
            ..default()
        };
        assert_eq!(experience(&elsewhere), None);
    }

    #[test]
    fn every_quest_pays_all_its_row_promises() {
        for quest in quests::quests() {
            let name = &quest.r#ref;
            assert!(quest.repeat_rewards.is_none(), "{name} repeat rewards");
            assert!(
                quest.outcomes.iter().all(|end| end.rewards.is_none()),
                "{name} rewards an ending"
            );
            let steps = quest
                .steps
                .iter()
                .filter_map(|step| step.step_rewards.as_ref());
            for rewards in quest.rewards.iter().chain(steps) {
                assert!(unpaid(rewards).is_empty(), "{name}: {:?}", unpaid(rewards));
                for given in &rewards.items {
                    assert!(
                        items::key_of(&given.item_ref).is_some(),
                        "{name}: {}",
                        given.item_ref
                    );
                }
            }
        }
    }

    #[test]
    fn a_player_back_on_another_link_keeps_their_flags() {
        let (mut app, _, body) = by_the_crossing();
        pay_toll(&mut app);
        let link = app.world_mut().spawn_empty().id();
        app.world_mut().entity_mut(body).insert(on(link));
        updates(&mut app);
        take(&mut app, link);
        updates(&mut app);
        assert_eq!(stands(&app), DONE);
    }

    #[test]
    fn only_a_keyed_players_flags_outlast_their_body() {
        for keyed in [true, false] {
            let (mut app, _, body) = by_the_crossing();
            if keyed {
                app.world_mut().entity_mut(body).insert(Claim([7; 16]));
            }
            pay_toll(&mut app);
            app.world_mut().despawn(body);
            let (link, _) = joined(&mut app);
            updates(&mut app);
            take(&mut app, link);
            updates(&mut app);
            assert_eq!(
                stands(&app),
                if keyed { DONE } else { ACTIVE },
                "keyed: {keyed}"
            );
        }
    }

    #[test]
    fn a_quest_reads_to_a_conversation_by_where_it_stands() {
        let mut journals = Journals::default();
        let mut journal = Journal::default();
        journal.done.push("old".into());
        journal.open.push(rareicon_world::quests::Underway {
            quest: "new".into(),
            ..Default::default()
        });
        journals.0.insert(7, journal);
        assert_eq!(journals.state(7, "new"), 3, "QuestStatus::Active");
        assert_eq!(journals.state(7, "old"), 5, "QuestStatus::TurnedIn");
        assert_eq!(journals.state(7, "never"), 0);
        assert_eq!(journals.state(8, "new"), 0);
    }

    #[test]
    fn a_deed_with_no_quests_kept_goes_nowhere() {
        let mut none: Tell = None;
        tell(
            &mut none,
            Entity::PLACEHOLDER,
            Deed::Talked("marlow".into()),
        );
    }
}
