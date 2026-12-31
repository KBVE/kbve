//! The player's quests: RentEarth's rows of docs/questdb, decoded once and
//! borrowed from, played by number in a [`Journal`]. Each moment a quest is
//! hooked to cues its conversation; the journal is kept by name in
//! `quests.binpb` beside `story.binpb`. Talking to someone takes on or hands
//! in a quest of theirs, and counts toward what asks it. What a step or a
//! quest pays is [`rewards`](super::rewards)'s, and what is shown of it is
//! [`moments`](super::moments)'.

use std::path::{Path, PathBuf};

use bevy::prelude::*;
use bevy::tasks::{IoTaskPool, Task};
use bevy_quests::{
    Errand, Hook, Journal, Moved, ObjectiveType, ProtoQuestId, QuestCategory, QuestDb, QuestLog,
    QuestRewards, QuestState, QuestStep,
};
use kbve_i18n::I18n;
use prost::Message as _;

use super::Cue;
use super::moments::{Happened, MomentsPlugin, What, goal};
use super::progress::Unkept;
use super::rewards::{Earned, hand_over};
use super::script::Script;
use super::shadowcraft::{self, Standing, trade};
use crate::actors::people::Player;
use crate::base::kept::{self, Opened, write_bytes as write};
use crate::base::rows::quests;
use crate::combat::hostile::{MATRIX, Slain};
use crate::items::cooking::Skills;
use crate::items::inventory::Bag;
use crate::ui::language::keys::quest as said;

pub struct QuestsPlugin;

impl Plugin for QuestsPlugin {
    fn build(&self, app: &mut App) {
        let kept = Kept(super::progress::kept_in(
            "RENTEARTH_QUESTS_KEPT",
            "quests.binpb",
        ));
        let (journal, earned) = kept.0.as_deref().map(read).unwrap_or_default();
        if let Some(journal) = kept.0.as_deref() {
            let files = [journal.to_path_buf(), earned_in(journal)];
            for file in files.into_iter().filter(|file| kept::is_stuck(file)) {
                app.world_mut()
                    .get_resource_or_insert_with(|| Unkept(Vec::new()))
                    .0
                    .push(file);
            }
        }
        app.insert_resource(journal)
            .insert_resource(earned)
            .insert_resource(kept)
            .init_resource::<Rows>()
            .init_resource::<Writing>()
            .init_resource::<Standing>()
            .add_plugins(MomentsPlugin)
            .init_resource::<Hearing>()
            .add_message::<Asked>()
            .add_message::<Slain>()
            .add_systems(
                Update,
                (shadowcraft::stand, slain, heard, hand_over, keep)
                    .chain()
                    .after(super::called)
                    .before(super::begin)
                    .in_set(crate::base::Phase::React),
            )
            .add_systems(
                Update,
                heard_out
                    .after(super::begin)
                    .in_set(crate::base::Phase::React),
            );
    }
}

/// The quests played.
#[derive(Resource, Clone, Copy)]
pub struct Rows(pub &'static QuestDb);

impl Default for Rows {
    fn default() -> Self {
        Self(quests())
    }
}

/// Each quest under way: its title, and what it asks next.
pub fn under_way(Rows(db): Rows, journal: &Journal, words: &I18n) -> Vec<(String, String)> {
    let asks = |quest| match (journal.state(quest), journal.step(db, quest)) {
        (QuestState::Accepted, Some(step)) => Some(goal(step).to_owned()),
        (QuestState::Accepted | QuestState::Complete, _) => Some(words.get(said::READY).to_owned()),
        _ => None,
    };
    (journal.log(db).quests.iter())
        .filter_map(|held| db.id_for_ref(&held.quest_ref))
        .filter_map(|quest| Some((db.display_title(quest).to_owned(), asks(quest)?)))
        .collect()
}

/// The bounties the city's brokers have to offer, for the bounty board:
/// each once, with the first broker who offers it.
pub fn on_the_board(Rows(db): Rows, journal: &Journal) -> Vec<(ProtoQuestId, &'static str)> {
    use kbve_proto::kbve::npc::v1::NpcTypeFlag;
    use kbve_proto::kbve::quest::v1::QuestCategory;
    let brokers = crate::base::rows::npcs().npcs.iter().filter(|npc| {
        npc.type_flags & NpcTypeFlag::Broker as i32 != 0
            && npc.games.iter().any(|game| game == crate::GAME)
    });
    let mut board: Vec<(ProtoQuestId, &'static str)> = Vec::new();
    for npc in brokers {
        let offers = journal.offers(db, &npc.r#ref, npc.type_flags);
        for quest in offers.filter(|quest| {
            db.get(*quest)
                .is_some_and(|quest| quest.category == QuestCategory::Bounty as i32)
        }) {
            if !board.iter().any(|(on, _)| *on == quest) {
                board.push((quest, npc.r#ref.as_str()));
            }
        }
    }
    board
}

/// What is asked of a quest, by whatever in the game sees it happen.
#[derive(Message, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Asked {
    Accept(ProtoQuestId),
    /// `by` more of the `step`'s `objective`th objective done, if the quest
    /// is still on that step.
    Count {
        quest: ProtoQuestId,
        step: &'static str,
        objective: usize,
        by: i32,
    },
    Choose {
        quest: ProtoQuestId,
        choice: usize,
    },
    TurnIn(ProtoQuestId),
    Fail(ProtoQuestId),
    Abandon(ProtoQuestId),
}

/// Who was last talked to, until what it cued is done with.
#[derive(Resource, Default)]
pub(super) struct Hearing(Option<Entity>);

impl Hearing {
    pub(super) fn heard(&mut self, who: Entity) {
        self.0 = Some(who);
    }
}

/// What talking to `npc` asks of their quests, and the scene it is hooked
/// to; a bounty is offered only as far as the player's Shadowcraft
/// `standing` allows.
pub(super) fn errand(
    Rows(db): Rows,
    journal: &Journal,
    npc: &str,
    Standing(level): Standing,
) -> Option<(Option<Asked>, Option<&'static str>)> {
    let held = (db.iter())
        .filter(|(id, quest)| {
            quest.category() == bevy_quests::QuestCategory::Bounty
                && matches!(
                    journal.state(*id),
                    QuestState::Accepted | QuestState::Complete
                )
        })
        .count();
    let may = |quest: &bevy_quests::Quest| trade().may_take(level, quest, held);
    let flags = crate::base::rows::npc_flags(npc);
    Some(match journal.errand_where(db, npc, flags, may)? {
        Errand::TurnIn(quest) => (
            Some(Asked::TurnIn(quest)),
            journal.hook(db, quest, Hook::TurnIn),
        ),
        Errand::Talk(quest) => (None, journal.hook(db, quest, Hook::InProgress)),
        Errand::Offer(quest) => (
            Some(Asked::Accept(quest)),
            journal.hook(db, quest, Hook::Accept),
        ),
    })
}

/// Counts having talked to whoever was, once the scene it cued is over or,
/// with none, at once: what they gave this time counts too.
pub(super) fn heard_out(
    mut hearing: ResMut<Hearing>,
    story: Res<super::Story>,
    rows: Res<Rows>,
    journal: Res<Journal>,
    npcs: Query<&crate::actors::people::Npc>,
    mut asks: MessageWriter<Asked>,
) {
    if hearing.0.is_none() || story.0.is_some() {
        return;
    }
    let Some(npc) = hearing.0.take().and_then(|who| npcs.get(who).ok()) else {
        return;
    };
    let wanted = journal.spoken_to(rows.0, &npc.0);
    asks.write_batch(counts(*rows, &journal, wanted));
}

fn counts<'a>(
    Rows(db): Rows,
    journal: &'a Journal,
    wanted: impl Iterator<Item = (ProtoQuestId, usize)> + 'a,
) -> impl Iterator<Item = Asked> + 'a {
    wanted.filter_map(move |(quest, objective)| {
        Some(Asked::Count {
            quest,
            step: &journal.step(db, quest)?.id,
            objective,
            by: 1,
        })
    })
}

/// Counts each kill toward the quests under way that ask for it.
fn slain(
    mut slain: MessageReader<Slain>,
    rows: Res<Rows>,
    journal: Res<Journal>,
    mut asks: MessageWriter<Asked>,
) {
    for fell in slain.read() {
        let wanted = journal.slain(rows.0, &fell.npc_ref);
        asks.write_batch(counts(*rows, &journal, wanted));
    }
}

/// Where the journal is kept, if anywhere.
#[derive(Resource, Clone)]
struct Kept(Option<PathBuf>);

/// The file beside the journal's what it has paid is kept in.
fn earned_in(journal: &Path) -> PathBuf {
    journal.with_file_name("earned.binpb")
}

/// The journal in `file` and what it has paid. Which quests have paid is in the
/// journal alone, so one unread, or gone from beside what it paid, is a
/// [`Journal::lost`]: a quest pays too little rather than twice.
fn read(file: &Path) -> (Journal, Earned) {
    let earned = kept::open(&earned_in(file), kept::decode::<QuestRewards>);
    let journal = match (kept::open(file, logged), &earned) {
        (Opened::Read(log), _) => Journal::read(quests(), &log),
        (Opened::Missing, Opened::Missing) => Journal::default(),
        _ => {
            warn!("quests: which have paid is not known, so none pays a first time");
            Journal::lost(quests())
        }
    };
    (journal, Earned(earned.held().unwrap_or_default()))
}

fn logged(bytes: &[u8]) -> Result<QuestLog, String> {
    // `keep` writes only once a quest is held, so an empty file was cut off.
    if bytes.is_empty() {
        return Err("it is empty".into());
    }
    let log: QuestLog = kept::decode(bytes)?;
    match log
        .quests
        .iter()
        .find(|it| QuestState::try_from(it.state).is_err())
    {
        Some(it) => Err(format!("{} is in no state there is", it.quest_ref)),
        None => Ok(log),
    }
}

/// Whose matrix a bounty brought in dead is handed in with: the one its
/// kill names.
fn wanted_dead(Rows(db): Rows, journal: &Journal, quest: ProtoQuestId) -> Option<&'static str> {
    let row = db.get(quest)?;
    if row.category() != QuestCategory::Bounty || journal.outcome(db, quest)?.id != "dead" {
        return None;
    }
    let kill = row
        .steps
        .iter()
        .flat_map(|step| &step.objectives)
        .find(|goal| goal.r#type() == ObjectiveType::Kill)?;
    kill.target_refs.first().map(String::as_str)
}

/// The matrix of `mark` in the bag, if it holds one.
fn matrix_of(bag: &Bag, mark: &str) -> Option<bevy_inventory::grid::ItemId> {
    bag.0
        .iter()
        .find(|(_, placed)| placed.item.key == MATRIX && placed.item.of.as_deref() == Some(mark))
        .map(|(id, _)| id)
}

/// Plays what was asked, pays what it earns, and cues the conversation of
/// each moment it comes to. A bounty brought in pays Shadowcraft too, and one
/// brought in dead is handed in only with its mark's matrix, which the board keeps.
#[allow(clippy::too_many_arguments)]
pub(super) fn heard(
    mut asked: MessageReader<Asked>,
    rows: Res<Rows>,
    mut journal: ResMut<Journal>,
    mut earned: ResMut<Earned>,
    script: Res<Script>,
    (mut cues, mut happened): (MessageWriter<Cue>, MessageWriter<Happened>),
    mut player: Query<&mut Skills, With<Player>>,
    mut bags: Query<&mut Bag, With<Player>>,
) {
    let mut changed = false;
    for &ask in asked.read() {
        let proof = match ask {
            Asked::TurnIn(quest) => match wanted_dead(*rows, &journal, quest) {
                Some(mark) => {
                    let held = bags.single().ok().and_then(|bag| matrix_of(bag, mark));
                    let Some(held) = held else {
                        info!("quests: {mark}'s matrix is not in the bag to hand in");
                        continue;
                    };
                    Some(held)
                }
                None => None,
            },
            _ => None,
        };
        let owed = matches!(ask, Asked::TurnIn(quest) if journal.owed(rows.0, quest));
        let Some(played) = play(*rows, journal.bypass_change_detection(), ask) else {
            continue;
        };
        if let (Some(held), Ok(mut bag)) = (proof, bags.single_mut()) {
            bag.0.take(held);
        }
        changed = true;
        if let Asked::TurnIn(quest) = ask
            && owed
            && let Some(xp) = shadowcraft_paid(*rows, &journal, quest)
            && let Ok(mut skills) = player.single_mut()
        {
            *skills.0.entry(shadowcraft::PROFESSION.into()).or_default() += xp;
        }
        if let Some(graph) = played.scene.and_then(|graph| script.book.graph_id(graph)) {
            cues.write(Cue(graph));
        }
        if let Some(moment) = played.moment {
            if moment.paid != QuestRewards::default() {
                earned.pay(&moment.paid);
            }
            happened.write(moment);
        }
    }
    if changed {
        journal.set_changed();
    }
}

/// The Shadowcraft xp a bounty handed in pays, by how it was brought in.
fn shadowcraft_paid(Rows(db): Rows, journal: &Journal, quest: ProtoQuestId) -> Option<u64> {
    if db.get(quest)?.category() != bevy_quests::QuestCategory::Bounty {
        return None;
    }
    let outcome = journal.outcome(db, quest).map_or("", |outcome| &outcome.id);
    Some(trade().pays(outcome))
}

/// What came of something asked: the conversation it is hooked to -- the
/// quest's, or on going on to a step, that step's own -- and what is shown.
#[derive(Debug, PartialEq)]
struct Played {
    scene: Option<&'static str>,
    moment: Option<Happened>,
}

/// What `ask` did, if anything.
fn play(Rows(db): Rows, journal: &mut Journal, ask: Asked) -> Option<Played> {
    let moment = |quest, what, paid: Option<QuestRewards>| {
        Some(Happened {
            quest,
            what,
            paid: paid.unwrap_or_default(),
        })
    };
    let went = |journal: &Journal, quest, was: Option<&QuestStep>, moved| {
        let paid = was
            .filter(|_| journal.owed(db, quest))
            .and_then(|step| step.step_rewards.clone());
        match moved {
            Moved::Counted => Played {
                scene: None,
                moment: None,
            },
            Moved::Stepped => Played {
                scene: journal.entered(db, quest),
                moment: journal
                    .step(db, quest)
                    .and_then(|step| moment(quest, What::Met(step), paid)),
            },
            Moved::Completed => Played {
                scene: journal.hook(db, quest, Hook::Complete),
                moment: moment(quest, What::Ready, paid),
            },
        }
    };
    let scene = |journal: &Journal, quest, hook| Played {
        scene: journal.hook(db, quest, hook),
        moment: None,
    };
    match ask {
        Asked::Accept(quest) => journal.accept(db, quest).then(|| Played {
            moment: moment(quest, What::Accepted, None),
            ..scene(journal, quest, Hook::Accept)
        }),
        Asked::Count {
            quest,
            step,
            objective,
            by,
        } => {
            let on = journal.step(db, quest).filter(|on| on.id == step)?;
            let moved = journal.count(db, quest, objective, by)?;
            Some(went(journal, quest, Some(on), moved))
        }
        Asked::Choose { quest, choice } => {
            let on = journal.step(db, quest);
            let moved = journal.choose(db, quest, choice)?;
            Some(went(journal, quest, on, moved))
        }
        Asked::TurnIn(quest) => journal.turn_in(db, quest).map(|paid| Played {
            moment: moment(quest, What::Done, Some(paid)),
            ..scene(journal, quest, Hook::TurnIn)
        }),
        Asked::Fail(quest) => journal
            .fail(quest)
            .then(|| scene(journal, quest, Hook::Fail)),
        Asked::Abandon(quest) => journal
            .abandon(quest)
            .then(|| scene(journal, quest, Hook::Abandon)),
    }
}

/// The write [`keep`] last began.
#[derive(Resource, Default)]
struct Writing(Option<Task<()>>);

/// Writes the journal and what it has paid off the frame whenever either has
/// changed, one write at a time so the last is the one that stays.
fn keep(
    kept: Res<Kept>,
    rows: Res<Rows>,
    journal: Res<Journal>,
    earned: Res<Earned>,
    mut due: Local<bool>,
    mut writing: ResMut<Writing>,
) {
    // Both are inserted as the game starts, and can change before this first runs.
    let touched = |now, added| now != added;
    *due |= (journal.is_changed() && touched(journal.last_changed(), journal.added()))
        || (earned.is_changed() && touched(earned.last_changed(), earned.added()));
    if !*due || writing.0.as_ref().is_some_and(|task| !task.is_finished()) {
        return;
    }
    *due = false;
    let Some(file) = kept.0.clone() else {
        return;
    };
    let log = journal.log(rows.0).encode_to_vec();
    let paid = earned.0.encode_to_vec();
    writing.0 = Some(IoTaskPool::get().spawn(async move {
        if let Err(why) = write_both(&file, &log, &paid) {
            warn!("quests: {} not written: {why}", file.display());
        }
    }));
}

/// The journal first: cut short between them, a quest is paid too little rather
/// than twice. Of two files, one stuck does not hold back the other: what is
/// handed over must leave the record, or the next run hands it over again.
fn write_both(file: &Path, log: &[u8], paid: &[u8]) -> std::io::Result<()> {
    for (file, bytes) in [(file, log), (&earned_in(file), paid)] {
        if !kept::is_stuck(file) {
            write(file, bytes)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn world() -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(Script::baked("en"))
            .insert_resource(Kept(None))
            .init_resource::<Journal>()
            .init_resource::<Earned>()
            .init_resource::<Rows>()
            .init_resource::<Writing>()
            .add_message::<Asked>()
            .add_message::<Cue>()
            .add_message::<Happened>()
            .add_message::<Slain>()
            .add_systems(Update, (slain, heard, keep).chain());
        app
    }

    fn cued(app: &mut App) -> Vec<Cue> {
        let mut cues = app.world_mut().resource_mut::<Messages<Cue>>();
        cues.drain().collect()
    }

    #[test]
    fn the_bounty_is_taken_on_once_and_lucky_is_who_it_sends_to() {
        let mut app = world();
        let zero_hour = quests().id_for_ref("rentearth-zero-hour").unwrap();
        let scene = Script::baked("en").book.graph_id("zero-hour").unwrap();
        let fresh = app.world().resource::<Journal>();
        assert_eq!(
            errand(
                Rows::default(),
                fresh,
                "rentearth-lucky",
                Standing::default()
            ),
            None
        );
        assert_eq!(
            errand(
                Rows::default(),
                fresh,
                "rentearth-broker",
                Standing::default()
            ),
            Some((Some(Asked::Accept(zero_hour)), None)),
            "the broker gives it, not Lucky"
        );
        app.world_mut().write_message(Asked::Accept(zero_hour));
        app.update();
        assert!(cued(&mut app).is_empty(), "taken on with no scene");
        let journal = app.world().resource::<Journal>();
        assert_eq!(journal.state(zero_hour), bevy_quests::QuestState::Accepted);
        assert_eq!(
            errand(
                Rows::default(),
                journal,
                "rentearth-broker",
                Standing::default()
            ),
            None
        );
        let (ask, talk) = errand(
            Rows::default(),
            journal,
            "rentearth-lucky",
            Standing::default(),
        )
        .unwrap();
        assert_eq!(
            (ask, talk.and_then(|g| Script::baked("en").book.graph_id(g))),
            (None, Some(scene))
        );
        let mut again = app.world().resource::<Journal>().clone();
        assert_eq!(
            play(Rows::default(), &mut again, Asked::Accept(zero_hour)),
            None,
            "not taken on twice"
        );
    }

    #[test]
    fn the_board_lists_a_bounty_any_broker_has_until_it_is_taken() {
        let db = quests();
        let zero_hour = db.id_for_ref("rentearth-zero-hour").unwrap();
        let mut journal = Journal::default();
        let board = on_the_board(Rows(db), &journal);
        assert_eq!(
            board
                .iter()
                .filter(|(quest, _)| *quest == zero_hour)
                .count(),
            1,
            "{board:?}"
        );
        journal.accept(db, zero_hour);
        let board = on_the_board(Rows(db), &journal);
        assert!(
            board.iter().all(|(quest, _)| *quest != zero_hour),
            "{board:?}"
        );
    }

    #[test]
    fn a_quest_under_way_is_listed_by_what_it_asks_next() {
        let words = crate::ui::language::words("en");
        let db = quests();
        let zero_hour = db.id_for_ref("rentearth-zero-hour").unwrap();
        let mut journal = Journal::default();
        assert!(under_way(Rows(db), &journal, &words).is_empty());
        journal.accept(db, zero_hour);
        let listed = under_way(Rows(db), &journal, &words);
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].0, "Zero Hour");
        assert_eq!(listed[0].1, goal(journal.step(db, zero_hour).unwrap()));
    }

    #[test]
    fn h0lybyte_slain_once_lucky_is_heard_completes_the_bounty_for_a_broker() {
        let mut app = world();
        let zero_hour = quests().id_for_ref("rentearth-zero-hour").unwrap();
        let h0lybyte = || Slain {
            npc_ref: "rentearth-h0lybyte".into(),
        };
        app.world_mut().write_message(Asked::Accept(zero_hour));
        app.update();
        app.world_mut().write_message(h0lybyte());
        app.update();
        app.update();
        let journal = app.world().resource::<Journal>();
        assert_eq!(
            journal.state(zero_hour),
            bevy_quests::QuestState::Accepted,
            "the kill is the second step, and Lucky is not heard yet"
        );
        let (quest, objective) = journal
            .spoken_to(quests(), "rentearth-lucky")
            .next()
            .unwrap();
        let ask = counts(Rows::default(), journal, [(quest, objective)].into_iter())
            .next()
            .unwrap();
        app.world_mut().write_message(ask);
        app.update();
        app.world_mut().write_message(Slain {
            npc_ref: "rogue-drone".into(),
        });
        app.update();
        app.update();
        let journal = app.world().resource::<Journal>();
        assert_eq!(journal.state(zero_hour), bevy_quests::QuestState::Accepted);
        app.world_mut().write_message(h0lybyte());
        app.update();
        app.update();
        let journal = app.world().resource::<Journal>();
        assert_eq!(journal.state(zero_hour), bevy_quests::QuestState::Complete);
        assert_eq!(
            errand(
                Rows::default(),
                journal,
                "rentearth-broker",
                Standing::default()
            )
            .map(|(ask, _)| ask),
            Some(Some(Asked::TurnIn(zero_hour)))
        );
    }

    #[test]
    fn a_dead_bounty_is_handed_in_with_its_marks_matrix_and_no_other() {
        use crate::items::kinds::Item;
        use bevy_inventory::grid::{Footprint, Grid};

        let mut app = world();
        let zero_hour = quests().id_for_ref("rentearth-zero-hour").unwrap();
        let mut journal = Journal::default();
        journal.accept(quests(), zero_hour);
        journal.count(quests(), zero_hour, 0, 1);
        journal.count(quests(), zero_hour, 0, 1);
        app.insert_resource(journal);
        let matrix = |of: Option<&str>| Item {
            of: of.map(str::to_owned),
            ..Item::new(MATRIX)
        };
        let mut bag = Grid::new(4, 1);
        for of in [None, Some("rogue-drone")] {
            bag.insert(matrix(of), Footprint::cell()).unwrap();
        }
        let player = app.world_mut().spawn((Player, Bag(bag))).id();
        let state = |app: &App| app.world().resource::<Journal>().state(zero_hour);
        let held = |app: &App| -> Vec<Item> {
            let bag = app.world().get::<Bag>(player).unwrap();
            bag.0
                .iter()
                .map(|(_, placed)| placed.item.clone())
                .collect()
        };

        app.world_mut().write_message(Asked::TurnIn(zero_hour));
        app.update();
        assert_eq!(state(&app), QuestState::Complete, "no matrix of his");
        assert_eq!(held(&app).len(), 2);

        let mut bag = app.world_mut().get_mut::<Bag>(player).unwrap();
        let his = matrix(Some("rentearth-h0lybyte"));
        bag.0.insert(his.clone(), Footprint::cell()).unwrap();
        app.world_mut().write_message(Asked::TurnIn(zero_hour));
        app.update();
        assert_eq!(state(&app), QuestState::TurnedIn);
        assert!(!held(&app).contains(&his), "the board keeps it");
        assert_eq!(held(&app).len(), 2);
        let earned = app.world().resource::<Earned>();
        assert_eq!(earned.0.currency, Some(2500));
    }

    #[test]
    fn a_count_asked_twice_for_a_step_does_not_spill_onto_the_next() {
        let db = quests();
        let zero_hour = db.id_for_ref("rentearth-zero-hour").unwrap();
        let mut journal = Journal::default();
        journal.accept(db, zero_hour);
        let asks: Vec<_> =
            counts(Rows(db), &journal, journal.spoken_to(db, "rentearth-lucky")).collect();
        let [heard] = asks[..] else {
            panic!("one objective asks Lucky heard: {asks:?}");
        };
        let on = journal.step(db, zero_hour).unwrap().id.clone();
        assert!(play(Rows(db), &mut journal, heard).is_some());
        assert_ne!(journal.step(db, zero_hour).unwrap().id, on);
        assert_eq!(play(Rows(db), &mut journal, heard), None);
        assert_eq!(journal.done(zero_hour, 0), 0, "the kill is not counted");
    }

    #[test]
    fn a_journal_written_reads_back() {
        let file =
            std::env::temp_dir().join(format!("rentearth-quests-{}.binpb", std::process::id()));
        let zero_hour = quests().id_for_ref("rentearth-zero-hour").unwrap();
        let mut journal = Journal::default();
        journal.accept(quests(), zero_hour);
        write(&file, &journal.log(quests()).encode_to_vec()).unwrap();
        assert_eq!(read(&file).0, journal);
        let _ = std::fs::remove_file(&file);
        assert_eq!(
            read(&file).0,
            Journal::default(),
            "none kept is a fresh start"
        );
    }

    fn rows(quest: bevy_quests::Quest) -> (Rows, ProtoQuestId) {
        let r = quest.r#ref.clone();
        let db = QuestDb::from_proto(bevy_quests::QuestRegistry {
            quests: vec![quest],
            ..default()
        });
        let id = db.id_for_ref(&r).unwrap();
        (Rows(Box::leak(Box::new(db))), id)
    }

    fn pay(currency: i32, item: &str) -> QuestRewards {
        QuestRewards {
            currency: Some(currency),
            xp: Some(currency * 10),
            items: vec![bevy_quests::QuestItemReward {
                item_ref: item.into(),
                amount: 1,
                ..default()
            }],
            ..default()
        }
    }

    /// Two steps, the first paying of its own.
    fn errand_row() -> bevy_quests::Quest {
        let step = |id: &str, step_rewards| QuestStep {
            id: id.into(),
            step_rewards,
            objectives: vec![bevy_quests::QuestObjective {
                id: "it".into(),
                required_amount: 1,
                ..default()
            }],
            ..default()
        };
        bevy_quests::Quest {
            r#ref: "errand".into(),
            title: "Errand".into(),
            repeatable: Some(true),
            steps: vec![step("one", Some(pay(1, "bandage"))), step("two", None)],
            rewards: Some(pay(20, "medkit")),
            ..default()
        }
    }

    fn told(app: &mut App) -> Vec<Happened> {
        let mut told = app.world_mut().resource_mut::<Messages<Happened>>();
        told.drain().collect()
    }

    #[test]
    fn a_step_pays_as_it_is_met_and_the_quest_once_as_it_is_handed_in() {
        let mut app = world();
        let (rows, quest) = rows(errand_row());
        app.insert_resource(rows);
        let count = |step| Asked::Count {
            quest,
            step,
            objective: 0,
            by: 1,
        };
        let earned = |app: &App| {
            let Earned(all) = app.world().resource::<Earned>().clone();
            let items: Vec<_> = all.items.into_iter().map(|item| item.item_ref).collect();
            (all.currency.unwrap_or(0), all.xp.unwrap_or(0), items)
        };
        let ask = |app: &mut App, ask| {
            app.world_mut().write_message(ask);
            app.update();
            told(app).into_iter().map(|it| it.what).collect::<Vec<_>>()
        };
        assert_eq!(ask(&mut app, Asked::Accept(quest)), [What::Accepted]);
        assert_eq!(earned(&app), (0, 0, vec![]));
        let two = &rows.0.get(quest).unwrap().steps[1];
        assert_eq!(ask(&mut app, count("one")), [What::Met(two)]);
        assert_eq!(ask(&mut app, count("one")), [], "met already");
        assert_eq!(earned(&app), (1, 10, vec!["bandage".to_string()]));
        assert_eq!(ask(&mut app, Asked::TurnIn(quest)), [], "not done");
        assert_eq!(ask(&mut app, count("two")), [What::Ready]);
        for _ in 0..2 {
            app.world_mut().write_message(Asked::TurnIn(quest));
        }
        app.update();
        app.world_mut().write_message(Asked::TurnIn(quest));
        app.update();
        let done = told(&mut app);
        assert_eq!(done.len(), 1, "handed in once");
        assert_eq!(done[0].paid, pay(20, "medkit"));
        let items = vec!["bandage".to_string(), "medkit".to_string()];
        assert_eq!(earned(&app), (21, 210, items));
    }

    #[test]
    fn a_quest_repeated_pays_its_repeat_rewards_after_the_first() {
        let mut app = world();
        let (rows, quest) = rows(bevy_quests::Quest {
            repeat_rewards: Some(bevy_quests::RepeatRewards {
                first_time: Some(pay(50, "medkit")),
                repeat: Some(pay(5, "bandage")),
            }),
            ..errand_row()
        });
        app.insert_resource(rows);
        let mut paid = Vec::new();
        for _ in 0..3 {
            let mut asks = vec![Asked::Accept(quest)];
            asks.extend(["one", "two"].map(|step| Asked::Count {
                quest,
                step,
                objective: 0,
                by: 1,
            }));
            asks.push(Asked::TurnIn(quest));
            app.world_mut().write_message_batch(asks);
            app.update();
            let done = told(&mut app)
                .into_iter()
                .filter(|it| it.what == What::Done);
            paid.extend(done.map(|it| it.paid.currency.unwrap()));
        }
        assert_eq!(paid, [50, 5, 5]);
    }

    #[test]
    fn a_bounty_handed_in_pays_shadowcraft_once() {
        use crate::items::kinds::Item;
        use bevy_inventory::grid::{Footprint, Grid};

        let mut app = world();
        let mut bag = Grid::new(4, 1);
        let his = Item {
            of: Some("rentearth-h0lybyte".into()),
            ..Item::new(MATRIX)
        };
        bag.insert(his, Footprint::cell()).unwrap();
        let player = app
            .world_mut()
            .spawn((Player, Skills::default(), Bag(bag)))
            .id();
        let zero_hour = quests().id_for_ref("rentearth-zero-hour").unwrap();
        let mut journal = Journal::default();
        journal.accept(quests(), zero_hour);
        journal.count(quests(), zero_hour, 0, 1);
        journal.count(quests(), zero_hour, 0, 1);
        app.insert_resource(journal);
        for _ in 0..2 {
            app.world_mut().write_message(Asked::TurnIn(zero_hour));
            app.update();
        }
        let skills = app.world().get::<Skills>(player).unwrap();
        assert_eq!(skills.xp(shadowcraft::PROFESSION), trade().pays("dead"));
    }

    #[test]
    fn what_was_earned_is_kept_beside_the_journal_and_not_paid_again() {
        let dir = std::env::temp_dir().join(format!("rentearth-earned-{}", std::process::id()));
        let file = dir.join("quests.binpb");
        let zero_hour = quests().id_for_ref("rentearth-zero-hour").unwrap();
        let mut journal = Journal::default();
        journal.accept(quests(), zero_hour);
        journal.count(quests(), zero_hour, 0, 1);
        journal.count(quests(), zero_hour, 0, 1);
        let mut earned = Earned::default();
        earned.pay(&journal.turn_in(quests(), zero_hour).unwrap());
        assert_eq!(earned.0.currency, Some(2500), "by the outcome, dead");
        write(&file, &journal.log(quests()).encode_to_vec()).unwrap();
        write(&earned_in(&file), &earned.0.encode_to_vec()).unwrap();

        let (mut again, paid) = read(&file);
        assert_eq!(paid, earned);
        assert_eq!(
            play(Rows::default(), &mut again, Asked::TurnIn(zero_hour)),
            None
        );
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(read(&file), default());
    }

    fn folder(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("rentearth-quests-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn zero_hour() -> ProtoQuestId {
        quests().id_for_ref("rentearth-zero-hour").unwrap()
    }

    /// Zero hour handed in and paid, as `keep` writes it.
    fn played() -> (Vec<u8>, Vec<u8>) {
        let (journal, earned) = paid_once(Journal::default());
        (
            journal.log(quests()).encode_to_vec(),
            earned.0.encode_to_vec(),
        )
    }

    /// Zero hour played through from `journal`, and what that paid.
    fn paid_once(journal: Journal) -> (Journal, Earned) {
        let mut app = world();
        app.insert_resource(journal);
        let count = |app: &mut App| {
            let journal = app.world().resource::<Journal>();
            let step = &journal.step(quests(), zero_hour()).unwrap().id;
            let ask = Asked::Count {
                quest: zero_hour(),
                step,
                objective: 0,
                by: 1,
            };
            app.world_mut().write_message(ask);
            app.update();
        };
        app.world_mut().write_message(Asked::Accept(zero_hour()));
        app.update();
        count(&mut app);
        count(&mut app);
        let mut bag = bevy_inventory::grid::Grid::new(4, 1);
        let his = crate::items::kinds::Item {
            of: Some("rentearth-h0lybyte".into()),
            ..crate::items::kinds::Item::new(MATRIX)
        };
        bag.insert(his, bevy_inventory::grid::Footprint::cell())
            .unwrap();
        let player = (Player, Skills::default(), Bag(bag));
        let player = app.world_mut().spawn(player).id();
        app.world_mut().write_message(Asked::TurnIn(zero_hour()));
        app.update();
        let journal = app.world().resource::<Journal>().clone();
        assert_eq!(journal.state(zero_hour()), QuestState::TurnedIn);
        let earned = app.world().resource::<Earned>().clone();
        let skills = app.world().get::<Skills>(player).unwrap();
        assert_eq!(
            skills.xp(shadowcraft::PROFESSION) > 0,
            earned != Earned::default(),
            "shadowcraft is paid with the rest or not at all"
        );
        (journal, earned)
    }

    /// Whether zero hour, played again if it can be, pays again.
    fn pays_again(journal: Journal) -> bool {
        journal.state(zero_hour()) != QuestState::TurnedIn
            && paid_once(journal).1 != Earned::default()
    }

    /// A run of the game from `file`: what it started from, zero hour taken on
    /// if it can be and something paid, and what that writes waited for.
    fn run(file: &Path) -> (Journal, Earned) {
        let (journal, earned) = read(file);
        let mut app = world();
        app.insert_resource(journal.clone())
            .insert_resource(earned.clone())
            .insert_resource(Kept(Some(file.to_path_buf())));
        app.update();
        let files = [file.to_path_buf(), earned_in(file)];
        let was = files.clone().map(|file| std::fs::read(file).ok());
        let same = [journal.state(zero_hour()) == QuestState::TurnedIn, false];
        app.world_mut().write_message(Asked::Accept(zero_hour()));
        app.world_mut()
            .resource_mut::<Earned>()
            .pay(&pay(7, "bandage"));
        app.update();
        let shut = files.clone().map(|file| kept::is_stuck(&file));
        let writing = app.world().resource::<Writing>().0.as_ref().unwrap();
        for _ in 0..1_000 {
            if writing.is_finished() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(writing.is_finished(), "still writing {files:?}");
        for n in 0..2 {
            let new = std::fs::read(&files[n]).ok() != was[n];
            assert!(same[n] || shut[n] || new, "{:?} not written", files[n]);
        }
        (journal, earned)
    }

    fn lay(dir: &Path, log: &[u8], paid: &[u8]) -> PathBuf {
        let file = dir.join("quests.binpb");
        std::fs::write(&file, log).unwrap();
        std::fs::write(earned_in(&file), paid).unwrap();
        file
    }

    #[test]
    fn no_save_starts_fresh_and_pays() {
        let dir = folder("missing");
        let file = dir.join("quests.binpb");
        assert_eq!(run(&file), default());
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2, "no copy");
        assert!(pays_again(read(&file).0), "for the first time");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_damaged_journal_is_set_aside_and_never_pays_again() {
        let (log, paid) = played();
        // A tag no field has: it decodes, less what it held.
        let mut unseen = log.clone();
        unseen[0] = 0x7a;
        QuestLog::decode(unseen.as_slice()).unwrap();
        let mut stateless = QuestLog::decode(log.as_slice()).unwrap();
        stateless.quests[0].state = 99;
        let cases = [
            ("cut-off", log[..log.len() - 1].to_vec()),
            ("empty", Vec::new()),
            ("unseen", unseen),
            ("stateless", stateless.encode_to_vec()),
        ];
        for (name, bytes) in cases {
            let dir = folder(name);
            let file = lay(&dir, &bytes, &paid);
            let (journal, earned) = run(&file);
            assert_eq!(earned.0.encode_to_vec(), paid, "{name}");
            assert!(!pays_again(journal), "{name}");
            assert!(!pays_again(read(&file).0), "{name}, the run after");
            let copy = dir.join("quests.binpb.unread");
            assert_eq!(std::fs::read(copy).unwrap(), bytes, "{name}");
            std::fs::remove_dir_all(dir).unwrap();
        }
    }

    #[test]
    fn a_damaged_paid_record_is_set_aside_and_nothing_is_paid_again() {
        let (log, paid) = played();
        let dir = folder("unpaid");
        let cut = &paid[..paid.len() - 1];
        let file = lay(&dir, &log, cut);
        let (journal, earned) = run(&file);
        assert_eq!(earned, Earned::default());
        assert!(!pays_again(journal));
        assert!(!pays_again(read(&file).0));
        let copy = std::fs::read(dir.join("earned.binpb.unread")).unwrap();
        assert_eq!(copy, cut);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn either_gone_without_the_other_pays_nothing_again() {
        let (log, paid) = played();
        let dir = folder("one-gone");
        let file = lay(&dir, &log, &paid);
        std::fs::remove_file(&file).unwrap();
        assert!(!pays_again(read(&file).0));
        let file = lay(&dir, &log, &paid);
        std::fs::remove_file(earned_in(&file)).unwrap();
        assert!(!pays_again(read(&file).0));
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// A folder is there and is no file that can be opened, whoever runs this.
    #[test]
    fn a_save_that_cannot_be_opened_is_left_and_the_other_still_written() {
        let (log, paid) = played();
        for stuck in ["quests.binpb", "earned.binpb"] {
            let dir = folder(&format!("shut-{stuck}"));
            let file = lay(&dir, &log, &paid);
            std::fs::remove_file(dir.join(stuck)).unwrap();
            std::fs::create_dir(dir.join(stuck)).unwrap();
            let (journal, _) = run(&file);
            assert!(dir.join(stuck).is_dir(), "{stuck}");
            let names = std::fs::read_dir(&dir).unwrap();
            let mut names: Vec<_> = names.map(|it| it.unwrap().file_name()).collect();
            names.sort();
            assert_eq!(names, ["earned.binpb", "quests.binpb"], "{stuck}");
            assert!(!pays_again(journal), "{stuck}");
            std::fs::remove_dir_all(dir).unwrap();
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_damaged_journal_that_cannot_be_copied_is_never_written() {
        let dir = std::env::temp_dir().join(format!("rentearth-uncopied-{}", std::process::id()));
        let file = kept::unsettable(&dir);
        std::fs::write(&file, b"\xff").unwrap();
        write(&file, b"\xff").expect("it could be written over");
        let (journal, _) = run(&file);
        assert!(!pays_again(journal));
        assert_eq!(std::fs::read(&file).unwrap(), b"\xff");
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// A journal as the first game to keep one wrote it. Never write it anew.
    const OLDER: &[u8] = b"\x0a\x41\x0a\x13rentearth-zero-hour\x10\x01\x1a\x04kill\
        \x22\x09\x0a\x05first\x10\x02\x22\x0a\x0a\x06second\x10\x01\
        \x2a\x09kill/dead\x30\x03\x0a\x08\x0a\x04gone\x10\x03";

    #[test]
    fn no_changed_byte_drops_a_quest_unseen() {
        let whole = logged(OLDER).unwrap().quests.len();
        let (mut loose, mut dropped) = (0, 0);
        for at in 0..OLDER.len() {
            for to in 0..=u8::MAX {
                let mut bytes = OLDER.to_vec();
                bytes[at] = to;
                let fewer = |log: QuestLog| usize::from(log.quests.len() < whole);
                loose += QuestLog::decode(bytes.as_slice()).map_or(0, fewer);
                dropped += logged(&bytes).map_or(0, fewer);
            }
        }
        assert!(loose > 0, "decoding alone does not see it");
        assert_eq!(dropped, 0);
    }

    #[test]
    fn the_saves_of_older_games_are_read_whole() {
        let read = logged(OLDER).unwrap();
        assert_eq!(read.quests.len(), 2);
        let kept = &read.quests[0];
        assert_eq!(kept.quest_ref, "rentearth-zero-hour");
        assert_eq!(kept.state(), QuestState::Accepted);
        assert_eq!(kept.step_id.as_deref(), Some("kill"));
        assert_eq!(
            (kept.objectives["first"], kept.objectives["second"]),
            (2, 1)
        );
        assert_eq!(
            (kept.choices.as_slice(), kept.completions),
            (&["kill/dead".into()][..], 3)
        );

        let paid = b"\x0a\x0a\x0a\x06medkit\x18\x03\x10\xc4\x13\x18\xfa\x01";
        let read: QuestRewards = kept::decode(paid).unwrap();
        assert_eq!((read.currency, read.xp), (Some(2500), Some(250)));
        assert_eq!(
            (read.items[0].item_ref.as_str(), read.items[0].amount),
            ("medkit", 3)
        );
        assert_eq!(
            kept::decode::<QuestRewards>(b""),
            Ok(default()),
            "none paid yet"
        );
    }

    #[test]
    fn every_quest_s_scenes_are_there_and_every_item_it_pays() {
        let script = Script::baked("en");
        let defs = crate::items::kinds::ItemDefs::read();
        for (_, quest) in quests().iter() {
            let steps = quest.steps.iter();
            let hooks = steps.clone().map(|step| &step.dialogue_hooks);
            for hooks in hooks.chain([&quest.dialogue_hooks]).flatten() {
                let all = [
                    &hooks.accept_ref,
                    &hooks.in_progress_ref,
                    &hooks.complete_ref,
                    &hooks.turn_in_ref,
                    &hooks.fail_ref,
                    &hooks.abandon_ref,
                ];
                for scene in all.into_iter().flatten() {
                    assert!(script.book.graph_id(scene).is_some(), "{scene}");
                }
            }
            let by_time = quest.repeat_rewards.iter();
            let pays = (steps.filter_map(|step| step.step_rewards.as_ref()))
                .chain(quest.outcomes.iter().filter_map(|o| o.rewards.as_ref()))
                .chain(by_time.flat_map(|by| by.first_time.iter().chain(&by.repeat)))
                .chain(&quest.rewards);
            for item in pays.flat_map(|pay| &pay.items) {
                assert!(defs.get(&item.item_ref).is_some(), "{}", item.item_ref);
            }
        }
    }
}
