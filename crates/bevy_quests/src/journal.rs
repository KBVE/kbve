//! A player's quests as played: held by number while the game runs, and kept
//! by name in a [`QuestLog`] so a save outlives rows added to the table.

use bevy::platform::collections::HashMap;
use bevy::prelude::*;

use kbve_proto::kbve::npc::v1::NpcTypeFlag;

use crate::proto::quest::{self, QuestLog, QuestProgress, QuestState};
use crate::{ProtoQuestId, QuestDb};

/// Every quest the player has, by number.
#[derive(Resource, Default, Debug, Clone, PartialEq)]
pub struct Journal {
    held: HashMap<ProtoQuestId, Held>,
}

#[derive(Debug, Clone, PartialEq)]
struct Held {
    state: QuestState,
    /// Index into the quest's steps; `None` once none are left.
    step: Option<usize>,
    /// How much of each of the step's objectives is done, in their order.
    done: Vec<i32>,
    /// Choices taken, as (step, choice) indices.
    chosen: Vec<(usize, usize)>,
    completions: i32,
}

/// Whether `npc`, of npcdb `flags`, gives `quest`: a broker any bounty that
/// names no giver.
fn gives(quest: &quest::Quest, npc: &str, flags: i32) -> bool {
    match quest.giver_npc_refs.as_slice() {
        [] => {
            flags & NpcTypeFlag::Broker as i32 != 0
                && quest.category == quest::QuestCategory::Bounty as i32
        }
        refs => refs.iter().any(|r| r == npc),
    }
}

/// The moment of a quest a conversation is hooked to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hook {
    /// Taken on, or a step entered.
    Accept,
    /// Spoken to while under way.
    InProgress,
    /// Its objectives met.
    Complete,
    /// Handed in.
    TurnIn,
    /// Failed.
    Fail,
    /// Given up.
    Abandon,
}

/// What someone has for the player, of the quests they give and take in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Errand {
    /// A quest done, for them to take in.
    TurnIn(ProtoQuestId),
    /// A quest under way with an objective that names them.
    Talk(ProtoQuestId),
    /// A quest they give that can be taken on.
    Offer(ProtoQuestId),
}

/// What a count did to its quest.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Moved {
    /// Counted, the step not yet done.
    Counted,
    /// Its step's objectives were met and it went on to the next.
    Stepped,
    /// Its last step's objectives were met.
    Completed,
}

impl Journal {
    /// Where the player stands with the quest.
    pub fn state(&self, id: ProtoQuestId) -> QuestState {
        self.held
            .get(&id)
            .map_or(QuestState::Unspecified, |held| held.state)
    }

    /// The step the quest is on.
    pub fn step<'a>(&self, db: &'a QuestDb, id: ProtoQuestId) -> Option<&'a quest::QuestStep> {
        db.get(id)?.steps.get(self.held.get(&id)?.step?)
    }

    /// How much of the step's `objective`th objective is done.
    pub fn done(&self, id: ProtoQuestId, objective: usize) -> i32 {
        let held = self.held.get(&id);
        held.and_then(|held| held.done.get(objective).copied())
            .unwrap_or(0)
    }

    /// Takes the quest on, if it is not under way and either never turned in
    /// or repeatable.
    pub fn accept(&mut self, db: &QuestDb, id: ProtoQuestId) -> bool {
        let Some(quest) = db.get(id) else {
            return false;
        };
        let Some(completions) = self.open(quest, id) else {
            return false;
        };
        let mut held = Held {
            state: QuestState::Accepted,
            step: None,
            done: Vec::new(),
            chosen: Vec::new(),
            completions,
        };
        held.enter(quest, 0);
        self.held.insert(id, held);
        true
    }

    /// The times turned in of a quest that can be taken on.
    fn open(&self, quest: &quest::Quest, id: ProtoQuestId) -> Option<i32> {
        let held = self.held.get(&id);
        match held.map(|held| held.state) {
            Some(QuestState::Accepted | QuestState::Complete) => None,
            Some(QuestState::TurnedIn) if !quest.repeatable.unwrap_or(false) => None,
            _ => Some(held.map_or(0, |held| held.completions)),
        }
    }

    /// What `npc`, of npcdb `flags`, has for the player: a quest done to take
    /// in, then one under way that names them, then one to give once those it
    /// waits on are turned in. A broker gives any bounty that names no giver.
    pub fn errand(&self, db: &QuestDb, npc: &str, flags: i32) -> Option<Errand> {
        self.errand_where(db, npc, flags, |_| true)
    }

    /// [`errand`](Self::errand), offering only the quests `may` lets the
    /// player take.
    pub fn errand_where(
        &self,
        db: &QuestDb,
        npc: &str,
        flags: i32,
        may: impl Fn(&quest::Quest) -> bool,
    ) -> Option<Errand> {
        let names = |refs: &[String]| refs.iter().any(|r| r == npc);
        let takes_in = |quest: &quest::Quest| match quest.turn_in_npc_refs.as_slice() {
            [] => gives(quest, npc, flags),
            refs => names(refs),
        };
        let done = db
            .iter()
            .find(|&(id, quest)| self.state(id) == QuestState::Complete && takes_in(quest));
        if let Some((id, _)) = done {
            return Some(Errand::TurnIn(id));
        }
        if let Some((id, _)) = self.spoken_to(db, npc).next() {
            return Some(Errand::Talk(id));
        }
        self.offers(db, npc, flags)
            .find(|&id| db.get(id).is_some_and(&may))
            .map(Errand::Offer)
    }

    /// Every quest `npc`, of npcdb `flags`, would give the player now.
    pub fn offers<'a>(
        &'a self,
        db: &'a QuestDb,
        npc: &'a str,
        flags: i32,
    ) -> impl Iterator<Item = ProtoQuestId> + 'a {
        let turned_in = |r: &String| {
            db.id_for_ref(r)
                .is_some_and(|id| self.state(id) == QuestState::TurnedIn)
        };
        db.iter()
            .filter(move |&(id, quest)| {
                gives(quest, npc, flags)
                    && self.open(quest, id).is_some()
                    && quest
                        .prerequisites
                        .as_ref()
                        .is_none_or(|before| before.quest_refs.iter().all(turned_in))
            })
            .map(|(id, _)| id)
    }

    /// The objectives under way, by quest and index, that talking to `npc`
    /// counts toward.
    pub fn spoken_to<'a>(
        &'a self,
        db: &'a QuestDb,
        npc: &'a str,
    ) -> impl Iterator<Item = (ProtoQuestId, usize)> + 'a {
        self.wanting(db, quest::ObjectiveType::Interact, npc)
    }

    /// The objectives under way, by quest and index, that `npc` slain counts
    /// toward.
    pub fn slain<'a>(
        &'a self,
        db: &'a QuestDb,
        npc: &'a str,
    ) -> impl Iterator<Item = (ProtoQuestId, usize)> + 'a {
        self.wanting(db, quest::ObjectiveType::Kill, npc)
    }

    fn wanting<'a>(
        &'a self,
        db: &'a QuestDb,
        kind: quest::ObjectiveType,
        target: &'a str,
    ) -> impl Iterator<Item = (ProtoQuestId, usize)> + 'a {
        self.held
            .iter()
            .filter(|(_, held)| held.state == QuestState::Accepted)
            .filter_map(move |(&id, held)| Some((id, held, db.get(id)?.steps.get(held.step?)?)))
            .flat_map(move |(id, held, step)| {
                step.objectives
                    .iter()
                    .zip(&held.done)
                    .enumerate()
                    .filter(move |(_, (goal, done))| {
                        goal.r#type == kind as i32
                            && **done < goal.required_amount.max(1)
                            && goal.target_refs.iter().any(|r| r == target)
                    })
                    .map(move |(at, _)| (id, at))
            })
    }

    /// Adds `by` to the step's `objective`th objective, and goes on once
    /// every one not optional is met.
    pub fn count(
        &mut self,
        db: &QuestDb,
        id: ProtoQuestId,
        objective: usize,
        by: i32,
    ) -> Option<Moved> {
        let quest = db.get(id)?;
        let held = self.held.get_mut(&id)?;
        if held.state != QuestState::Accepted {
            return None;
        }
        let step = quest.steps.get(held.step?)?;
        step.objectives.get(objective)?;
        // Reload saved progress by objective ID after a registry edit.
        if held.done.len() != step.objectives.len() {
            return None;
        }
        held.done[objective] = held.done[objective].saturating_add(by);
        let met =
            |(goal, done): (&quest::QuestObjective, &i32)| *done >= goal.required_amount.max(1);
        let optional = |goal: &quest::QuestObjective| goal.is_optional.unwrap_or(false);
        let mut goals = step.objectives.iter().zip(&held.done);
        let all = match step.objectives.iter().all(optional) {
            true => goals.any(met),
            false => goals.all(|(goal, done)| optional(goal) || met((goal, done))),
        };
        if !all {
            return Some(Moved::Counted);
        }
        if let Some(choice) = brought_in(quest, step, objective) {
            held.chosen.push((held.step?, choice));
        }
        let next = match &step.next_step_id {
            Some(next) => quest.steps.iter().position(|step| &step.id == next),
            None => held.step.map(|at| at + 1),
        };
        Some(held.go_on(quest, next))
    }

    /// Takes the step's `choice`th choice, and goes where it leads.
    pub fn choose(&mut self, db: &QuestDb, id: ProtoQuestId, choice: usize) -> Option<Moved> {
        let quest = db.get(id)?;
        let held = self.held.get_mut(&id)?;
        if held.state != QuestState::Accepted {
            return None;
        }
        let at = held.step?;
        let picked = quest.steps.get(at)?.choices.get(choice)?;
        held.chosen.push((at, choice));
        let next = picked
            .next_step_id
            .as_ref()
            .and_then(|next| quest.steps.iter().position(|step| &step.id == next));
        Some(match next {
            Some(next) => held.go_on(quest, Some(next)),
            None => Moved::Counted,
        })
    }

    /// The journal of a player whose own is lost: nothing is taken on, and as
    /// any quest may have paid already, each counts as turned in once.
    pub fn lost(db: &QuestDb) -> Self {
        let held = Held {
            state: QuestState::Unspecified,
            step: None,
            done: Vec::new(),
            chosen: Vec::new(),
            completions: 1,
        };
        Self {
            held: db.iter().map(|(id, _)| (id, held.clone())).collect(),
        }
    }

    /// Whether the quest and its steps pay this time through: each time if it
    /// is repeatable, and once if not.
    pub fn owed(&self, db: &QuestDb, id: ProtoQuestId) -> bool {
        let held = self.held.get(&id);
        db.get(id).is_some_and(|quest| {
            quest.repeatable.unwrap_or(false) || held.is_none_or(|held| held.completions == 0)
        })
    }

    /// Hands in a completed quest, for what it pays.
    pub fn turn_in(&mut self, db: &QuestDb, id: ProtoQuestId) -> Option<quest::QuestRewards> {
        let pays = self.pays(db, id).filter(|_| self.owed(db, id));
        let pays = pays.cloned().unwrap_or_default();
        self.settle(id, QuestState::Complete, QuestState::TurnedIn)
            .then_some(pays)
    }

    /// What the quest pays handed in now: its outcome's rewards, or those of
    /// a first or a later time, or its own.
    pub fn pays<'a>(&self, db: &'a QuestDb, id: ProtoQuestId) -> Option<&'a quest::QuestRewards> {
        let quest = db.get(id)?;
        let again = self.held.get(&id).is_some_and(|held| held.completions > 0);
        let timed = quest.repeat_rewards.as_ref().and_then(|by| match again {
            true => by.repeat.as_ref(),
            false => by.first_time.as_ref(),
        });
        self.outcome(db, id)
            .and_then(|outcome| outcome.rewards.as_ref())
            .or(timed)
            .or(quest.rewards.as_ref())
    }

    /// The ending the quest has come to: a bounty's only term, or what the
    /// last choice to name one says.
    pub fn outcome<'a>(
        &self,
        db: &'a QuestDb,
        id: ProtoQuestId,
    ) -> Option<&'a quest::QuestOutcome> {
        let quest = db.get(id)?;
        let held = self.held.get(&id)?;
        let chosen = || {
            held.chosen.iter().rev().find_map(|&(step, choice)| {
                let choice = quest.steps.get(step)?.choices.get(choice)?;
                choice.outcome_id.as_deref()
            })
        };
        let ending = match quest.bounty_term() {
            quest::BountyTerm::Dead => Some(DEAD),
            quest::BountyTerm::Alive => Some(ALIVE),
            _ => chosen(),
        }?;
        quest.outcomes.iter().find(|outcome| outcome.id == ending)
    }

    /// Fails a quest under way.
    pub fn fail(&mut self, id: ProtoQuestId) -> bool {
        self.settle(id, QuestState::Accepted, QuestState::Failed)
    }

    /// Gives up a quest under way.
    pub fn abandon(&mut self, id: ProtoQuestId) -> bool {
        self.settle(id, QuestState::Accepted, QuestState::Abandoned)
    }

    fn settle(&mut self, id: ProtoQuestId, from: QuestState, to: QuestState) -> bool {
        let Some(held) = self.held.get_mut(&id).filter(|held| held.state == from) else {
            return false;
        };
        held.state = to;
        if to == QuestState::TurnedIn {
            held.completions = held.completions.saturating_add(1);
        }
        true
    }

    /// The conversation hooked to `hook`, the step's own over the quest's; of
    /// a quest not yet taken on, its first step's.
    pub fn hook<'a>(&self, db: &'a QuestDb, id: ProtoQuestId, hook: Hook) -> Option<&'a str> {
        let quest = db.get(id)?;
        let on = match hook {
            Hook::Accept if self.open(quest, id).is_some() => quest.steps.first(),
            _ => self.step(db, id),
        };
        let step = on.and_then(|step| step.dialogue_hooks.as_ref());
        let pick = |hooks: &'a quest::QuestDialogueHooks| match hook {
            Hook::Accept => hooks.accept_ref.as_deref(),
            Hook::InProgress => hooks.in_progress_ref.as_deref(),
            Hook::Complete => hooks.complete_ref.as_deref(),
            Hook::TurnIn => hooks.turn_in_ref.as_deref(),
            Hook::Fail => hooks.fail_ref.as_deref(),
            Hook::Abandon => hooks.abandon_ref.as_deref(),
        };
        step.and_then(pick)
            .or_else(|| quest.dialogue_hooks.as_ref().and_then(pick))
    }

    /// The conversation the step just entered names for itself, without
    /// the quest's: what a quest gone on to its next step has said.
    pub fn entered<'a>(&self, db: &'a QuestDb, id: ProtoQuestId) -> Option<&'a str> {
        let hooks = self.step(db, id)?.dialogue_hooks.as_ref()?;
        hooks.accept_ref.as_deref()
    }

    /// The journal by name, to keep.
    pub fn log(&self, db: &QuestDb) -> QuestLog {
        let mut quests: Vec<QuestProgress> = self
            .held
            .iter()
            .filter_map(|(id, held)| {
                let quest = db.get(*id)?;
                let step = held.step.and_then(|at| quest.steps.get(at));
                let objectives = step.map_or_else(Default::default, |step| {
                    step.objectives
                        .iter()
                        .zip(&held.done)
                        .filter(|(_, done)| **done != 0)
                        .map(|(goal, done)| (goal.id.clone(), *done))
                        .collect()
                });
                let choices = held.chosen.iter().filter_map(|(at, choice)| {
                    let step = quest.steps.get(*at)?;
                    Some(format!("{}/{}", step.id, step.choices.get(*choice)?.id))
                });
                Some(QuestProgress {
                    quest_ref: quest.r#ref.clone(),
                    state: held.state as i32,
                    step_id: step.map(|step| step.id.clone()),
                    objectives,
                    choices: choices.collect(),
                    completions: held.completions,
                })
            })
            .collect();
        quests.sort_by(|a, b| a.quest_ref.cmp(&b.quest_ref));
        QuestLog { quests }
    }

    /// A kept journal read back; what names a quest, step or choice the
    /// table no longer has is let go.
    pub fn read(db: &QuestDb, log: &QuestLog) -> Self {
        let mut journal = Self::default();
        for kept in &log.quests {
            let (Some(id), Ok(state)) = (
                db.id_for_ref(&kept.quest_ref),
                QuestState::try_from(kept.state),
            ) else {
                continue;
            };
            let Some(quest) = db.get(id) else {
                continue;
            };
            let at = |step: &str| quest.steps.iter().position(|it| it.id == step);
            let step = kept.step_id.as_deref().and_then(at);
            let done = step.map_or_else(Vec::new, |step| {
                quest.steps[step]
                    .objectives
                    .iter()
                    .map(|goal| kept.objectives.get(&goal.id).copied().unwrap_or(0))
                    .collect()
            });
            let chosen = kept.choices.iter().filter_map(|taken| {
                let (step, choice) = taken.split_once('/')?;
                let step = at(step)?;
                let choice = quest.steps[step]
                    .choices
                    .iter()
                    .position(|it| it.id == choice)?;
                Some((step, choice))
            });
            journal.held.insert(
                id,
                Held {
                    state,
                    step,
                    done,
                    chosen: chosen.collect(),
                    completions: kept.completions,
                },
            );
        }
        journal
    }
}

/// The outcomes a bounty pays by.
const DEAD: &str = "dead";
const ALIVE: &str = "alive";

/// The choice of a bounty's `step` that meeting its `objective`th objective
/// makes: killed is dead, captured is alive.
fn brought_in(quest: &quest::Quest, step: &quest::QuestStep, objective: usize) -> Option<usize> {
    if quest.category() != quest::QuestCategory::Bounty {
        return None;
    }
    let ending = match step.objectives.get(objective)?.r#type() {
        quest::ObjectiveType::Kill => DEAD,
        quest::ObjectiveType::Capture => ALIVE,
        _ => return None,
    };
    step.choices
        .iter()
        .position(|choice| choice.outcome_id.as_deref() == Some(ending))
}

impl Held {
    fn enter(&mut self, quest: &quest::Quest, step: usize) {
        self.step = quest.steps.get(step).map(|_| step);
        let goals = self.step.map_or(0, |at| quest.steps[at].objectives.len());
        self.done.clear();
        self.done.resize(goals, 0);
    }

    fn go_on(&mut self, quest: &quest::Quest, next: Option<usize>) -> Moved {
        match next.filter(|next| *next < quest.steps.len()) {
            Some(next) => {
                self.enter(quest, next);
                Moved::Stepped
            }
            None => {
                self.step = None;
                self.done.clear();
                self.state = QuestState::Complete;
                Moved::Completed
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::proto::quest::{
        Quest, QuestChoice, QuestDialogueHooks, QuestObjective, QuestRegistry, QuestStep,
    };

    fn objective(id: &str, amount: i32) -> QuestObjective {
        QuestObjective {
            id: id.into(),
            required_amount: amount,
            ..Default::default()
        }
    }

    fn db() -> (QuestDb, ProtoQuestId) {
        let quest = Quest {
            r#ref: "zero-hour".into(),
            title: "Zero Hour".into(),
            dialogue_hooks: Some(QuestDialogueHooks {
                accept_ref: Some("zero-hour".into()),
                complete_ref: Some("zero-hour-after".into()),
                ..Default::default()
            }),
            steps: vec![
                QuestStep {
                    id: "hold".into(),
                    objectives: vec![objective("drones", 3), objective("look", 1)],
                    ..Default::default()
                },
                QuestStep {
                    id: "call".into(),
                    choices: vec![
                        QuestChoice {
                            id: "fight".into(),
                            next_step_id: Some("up".into()),
                            ..Default::default()
                        },
                        QuestChoice {
                            id: "hide".into(),
                            ..Default::default()
                        },
                    ],
                    dialogue_hooks: Some(QuestDialogueHooks {
                        accept_ref: Some("call-it".into()),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                QuestStep {
                    id: "up".into(),
                    objectives: vec![objective("launch", 1)],
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        let db = QuestDb::from_proto(QuestRegistry {
            quests: vec![quest],
            ..Default::default()
        });
        let id = db.id_for_ref("zero-hour").unwrap();
        (db, id)
    }

    #[test]
    fn a_quest_goes_step_by_step_to_complete_and_is_turned_in_once() {
        let (db, id) = db();
        let mut journal = Journal::default();
        assert!(journal.accept(&db, id));
        assert!(!journal.accept(&db, id), "not twice while under way");
        assert_eq!(journal.count(&db, id, 0, 2), Some(Moved::Counted));
        assert_eq!(journal.count(&db, id, 1, 1), Some(Moved::Counted));
        assert_eq!(journal.count(&db, id, 0, 1), Some(Moved::Stepped));
        assert_eq!(journal.step(&db, id).unwrap().id, "call");
        assert_eq!(journal.choose(&db, id, 0), Some(Moved::Stepped));
        assert_eq!(journal.step(&db, id).unwrap().id, "up");
        assert_eq!(journal.count(&db, id, 0, 1), Some(Moved::Completed));
        assert_eq!(journal.state(id), QuestState::Complete);
        assert!(journal.turn_in(&db, id).is_some());
        assert_eq!(journal.turn_in(&db, id), None, "handed in once");
        assert!(!journal.accept(&db, id), "not repeatable");
    }

    #[test]
    fn a_step_hook_is_heard_over_the_quests() {
        let (db, id) = db();
        let mut journal = Journal::default();
        journal.accept(&db, id);
        assert_eq!(journal.hook(&db, id, Hook::Accept), Some("zero-hour"));
        journal.count(&db, id, 0, 3);
        journal.count(&db, id, 1, 1);
        assert_eq!(journal.hook(&db, id, Hook::Accept), Some("call-it"));
        assert_eq!(
            journal.hook(&db, id, Hook::Complete),
            Some("zero-hour-after")
        );
        assert_eq!(journal.hook(&db, id, Hook::Fail), None);

        let mut fresh = Journal::default();
        fresh.accept(&db, id);
        assert_eq!(
            fresh.entered(&db, id),
            None,
            "the first step names none of its own"
        );
    }

    #[test]
    fn a_quest_offered_opens_on_its_first_steps_hook() {
        let (db, _) = db();
        let mut quest = db.get_by_ref("zero-hour").unwrap().clone();
        quest.steps[0].dialogue_hooks = Some(QuestDialogueHooks {
            accept_ref: Some("hold-it".into()),
            ..Default::default()
        });
        let db = QuestDb::from_proto(QuestRegistry {
            quests: vec![quest],
            ..Default::default()
        });
        let id = db.id_for_ref("zero-hour").unwrap();
        let mut journal = Journal::default();
        assert_eq!(journal.hook(&db, id, Hook::Accept), Some("hold-it"));
        journal.accept(&db, id);
        assert_eq!(journal.hook(&db, id, Hook::Accept), Some("hold-it"));
    }

    fn paying(currency: i32) -> Option<quest::QuestRewards> {
        Some(quest::QuestRewards {
            currency: Some(currency),
            ..Default::default()
        })
    }

    fn one(quest: Quest) -> (QuestDb, ProtoQuestId) {
        let r = quest.r#ref.clone();
        let db = QuestDb::from_proto(QuestRegistry {
            quests: vec![quest],
            ..Default::default()
        });
        let id = db.id_for_ref(&r).unwrap();
        (db, id)
    }

    #[test]
    fn a_turn_in_pays_once_and_a_repeat_pays_its_own_after_the_first() {
        let quest = |repeat_rewards| Quest {
            r#ref: "errand".into(),
            repeatable: Some(true),
            rewards: paying(5),
            repeat_rewards,
            steps: vec![QuestStep {
                id: "do".into(),
                objectives: vec![objective("it", 1)],
                ..Default::default()
            }],
            ..Default::default()
        };
        let paid = |repeat| {
            let (db, id) = one(quest(repeat));
            let mut journal = Journal::default();
            let mut paid = Vec::new();
            for _ in 0..3 {
                assert!(journal.accept(&db, id));
                assert_eq!(journal.turn_in(&db, id), None, "not done");
                journal.count(&db, id, 0, 1);
                paid.push(journal.turn_in(&db, id).unwrap().currency);
                assert_eq!(journal.turn_in(&db, id), None, "paid already");
                journal = Journal::read(&db, &journal.log(&db));
            }
            paid
        };
        let timed = quest::RepeatRewards {
            first_time: paying(9),
            repeat: paying(2),
        };
        assert_eq!(paid(Some(timed)), [Some(9), Some(2), Some(2)]);
        assert_eq!(paid(None), [Some(5); 3]);
    }

    /// A bounty whose mark may be killed or captured.
    fn bounty(term: quest::BountyTerm) -> (QuestDb, ProtoQuestId) {
        let goal = |id: &str, kind: quest::ObjectiveType| QuestObjective {
            r#type: kind as i32,
            is_optional: Some(true),
            ..objective(id, 2)
        };
        let choice = |id: &str| QuestChoice {
            id: id.into(),
            outcome_id: Some(id.into()),
            ..Default::default()
        };
        let outcome = |id: &str, currency| quest::QuestOutcome {
            id: id.into(),
            rewards: paying(currency),
            ..Default::default()
        };
        one(Quest {
            r#ref: "mark".into(),
            category: quest::QuestCategory::Bounty as i32,
            bounty_term: Some(term as i32),
            rewards: paying(1),
            steps: vec![QuestStep {
                id: "bring-in".into(),
                objectives: vec![
                    goal("kill", quest::ObjectiveType::Kill),
                    goal("capture", quest::ObjectiveType::Capture),
                ],
                choices: vec![choice("alive"), choice("dead")],
                ..Default::default()
            }],
            outcomes: vec![outcome("dead", 120), outcome("alive", 200)],
            ..Default::default()
        })
    }

    #[test]
    fn a_bounty_pays_by_how_its_mark_is_brought_in() {
        use quest::BountyTerm::{Alive, Dead, Either};
        let paid = |term, objective| {
            let (db, id) = bounty(term);
            let mut journal = Journal::default();
            journal.accept(&db, id);
            assert_eq!(journal.count(&db, id, objective, 1), Some(Moved::Counted));
            assert_eq!(journal.count(&db, id, objective, 1), Some(Moved::Completed));
            let mut kept = Journal::read(&db, &journal.log(&db));
            kept.turn_in(&db, id).unwrap().currency
        };
        assert_eq!(paid(Either, 0), Some(120), "dead");
        assert_eq!(paid(Either, 1), Some(200), "alive");
        assert_eq!(paid(Dead, 0), Some(120));
        assert_eq!(paid(Alive, 1), Some(200));
    }

    #[test]
    fn a_journal_kept_by_name_reads_back_the_same() {
        let (db, id) = db();
        let mut journal = Journal::default();
        journal.accept(&db, id);
        journal.count(&db, id, 0, 2);
        let log = journal.log(&db);
        assert_eq!(log.quests[0].step_id.as_deref(), Some("hold"));
        assert_eq!(log.quests[0].objectives["drones"], 2);
        assert_eq!(Journal::read(&db, &log), journal);

        journal.count(&db, id, 0, 1);
        journal.count(&db, id, 1, 1);
        journal.choose(&db, id, 1);
        let log = journal.log(&db);
        assert_eq!(log.quests[0].choices, ["call/hide"]);
        assert_eq!(Journal::read(&db, &log), journal);
    }

    #[test]
    fn a_giver_offers_then_takes_in_and_talking_counts_toward_what_names_them() {
        let talk = |id: &str| QuestObjective {
            r#type: quest::ObjectiveType::Interact as i32,
            target_refs: vec!["lucky".into()],
            ..objective(id, 1)
        };
        let quest = |r: &str, before: &[&str]| Quest {
            r#ref: r.into(),
            giver_npc_refs: vec!["lucky".into()],
            prerequisites: Some(quest::QuestPrerequisite {
                quest_refs: before.iter().map(|r| r.to_string()).collect(),
                ..Default::default()
            }),
            steps: vec![QuestStep {
                id: "hear".into(),
                objectives: vec![objective("other", 1), talk("hear")],
                ..Default::default()
            }],
            ..Default::default()
        };
        let db = QuestDb::from_proto(QuestRegistry {
            quests: vec![quest("first", &[]), quest("then", &["first"])],
            ..Default::default()
        });
        let first = db.id_for_ref("first").unwrap();
        let then = db.id_for_ref("then").unwrap();
        let mut journal = Journal::default();
        assert_eq!(journal.errand(&db, "marlow", 0), None);
        assert_eq!(journal.errand(&db, "lucky", 0), Some(Errand::Offer(first)));
        journal.accept(&db, first);
        assert_eq!(
            journal.errand(&db, "lucky", 0),
            Some(Errand::Talk(first)),
            "then waits on first"
        );
        assert_eq!(
            journal.spoken_to(&db, "lucky").collect::<Vec<_>>(),
            [(first, 1)]
        );
        assert_eq!(journal.spoken_to(&db, "marlow").count(), 0);
        journal.count(&db, first, 1, 1);
        assert_eq!(journal.spoken_to(&db, "lucky").count(), 0, "met already");
        assert_eq!(journal.errand(&db, "lucky", 0), None);
        journal.count(&db, first, 0, 1);
        assert_eq!(journal.errand(&db, "lucky", 0), Some(Errand::TurnIn(first)));
        journal.turn_in(&db, first);
        assert_eq!(journal.errand(&db, "lucky", 0), Some(Errand::Offer(then)));
    }

    #[test]
    fn a_kill_counts_toward_only_the_kill_objectives_naming_who_fell() {
        let goal = |id: &str, kind: quest::ObjectiveType| QuestObjective {
            r#type: kind as i32,
            target_refs: vec!["mark".into()],
            ..objective(id, 1)
        };
        let db = QuestDb::from_proto(QuestRegistry {
            quests: vec![Quest {
                r#ref: "hunt".into(),
                steps: vec![QuestStep {
                    id: "kill".into(),
                    objectives: vec![
                        goal("talk", quest::ObjectiveType::Interact),
                        goal("kill", quest::ObjectiveType::Kill),
                    ],
                    ..Default::default()
                }],
                ..Default::default()
            }],
            ..Default::default()
        });
        let hunt = db.id_for_ref("hunt").unwrap();
        let mut journal = Journal::default();
        assert_eq!(journal.slain(&db, "mark").count(), 0, "not taken on");
        journal.accept(&db, hunt);
        assert_eq!(journal.slain(&db, "other").count(), 0);
        assert_eq!(journal.slain(&db, "mark").collect::<Vec<_>>(), [(hunt, 1)]);
        journal.count(&db, hunt, 1, 1);
        assert_eq!(journal.slain(&db, "mark").count(), 0, "met already");
    }

    #[test]
    fn any_broker_posts_and_takes_in_a_bounty_that_names_no_giver() {
        let broker = NpcTypeFlag::Broker as i32 | NpcTypeFlag::QuestGiver as i32;
        let quest = |r: &str, category: quest::QuestCategory| Quest {
            r#ref: r.into(),
            category: category as i32,
            steps: vec![QuestStep {
                id: "kill".into(),
                objectives: vec![objective("mark", 1)],
                ..Default::default()
            }],
            ..Default::default()
        };
        let db = QuestDb::from_proto(QuestRegistry {
            quests: vec![
                quest("bounty", quest::QuestCategory::Bounty),
                quest("errand", quest::QuestCategory::Side),
            ],
            ..Default::default()
        });
        let bounty = db.id_for_ref("bounty").unwrap();
        let mut journal = Journal::default();
        assert_eq!(
            journal.errand(&db, "lucky", NpcTypeFlag::Companion as i32),
            None
        );
        assert_eq!(
            journal.errand(&db, "vex", broker),
            Some(Errand::Offer(bounty))
        );
        assert_eq!(
            journal.offers(&db, "orr", broker).collect::<Vec<_>>(),
            [bounty]
        );
        journal.accept(&db, bounty);
        assert_eq!(journal.offers(&db, "orr", broker).count(), 0, "taken");
        assert_eq!(
            journal.errand(&db, "vex", broker),
            None,
            "the side quest names no giver"
        );
        journal.count(&db, bounty, 0, 1);
        assert_eq!(
            journal.errand(&db, "orr", broker),
            Some(Errand::TurnIn(bounty))
        );
    }

    #[test]
    fn a_quest_the_player_may_not_take_is_passed_over_for_the_next() {
        let broker = NpcTypeFlag::Broker as i32;
        let bounty = |r: &str| Quest {
            r#ref: r.into(),
            category: quest::QuestCategory::Bounty as i32,
            steps: vec![QuestStep {
                id: "kill".into(),
                objectives: vec![objective("mark", 1)],
                ..Default::default()
            }],
            ..Default::default()
        };
        let db = QuestDb::from_proto(QuestRegistry {
            quests: vec![bounty("hard"), bounty("easy")],
            ..Default::default()
        });
        let easy = db.id_for_ref("easy").unwrap();
        let journal = Journal::default();
        assert_eq!(
            journal.errand_where(&db, "vex", broker, |quest| quest.r#ref == "easy"),
            Some(Errand::Offer(easy))
        );
        assert_eq!(journal.errand_where(&db, "vex", broker, |_| false), None);
    }

    #[test]
    fn a_lost_journal_plays_every_quest_again_and_pays_none_a_first_time() {
        let pays = |currency| {
            Some(quest::QuestRewards {
                currency: Some(currency),
                ..Default::default()
            })
        };
        let quest = |r: &str, repeatable| Quest {
            r#ref: r.into(),
            repeatable: Some(repeatable),
            steps: vec![QuestStep {
                id: "do".into(),
                objectives: vec![objective("it", 1)],
                ..Default::default()
            }],
            repeat_rewards: Some(quest::RepeatRewards {
                first_time: pays(50),
                repeat: pays(5),
            }),
            ..Default::default()
        };
        let db = QuestDb::from_proto(QuestRegistry {
            quests: vec![quest("once", false), quest("often", true)],
            ..Default::default()
        });
        let mut journal = Journal::lost(&db);
        for (name, paid) in [("once", None), ("often", Some(5))] {
            let id = db.id_for_ref(name).unwrap();
            assert_eq!(journal.state(id), QuestState::Unspecified);
            journal = Journal::read(&db, &journal.log(&db));
            assert!(journal.accept(&db, id));
            journal = Journal::read(&db, &journal.log(&db));
            assert_eq!(journal.owed(&db, id), paid.is_some());
            journal.count(&db, id, 0, 1);
            assert_eq!(journal.turn_in(&db, id).unwrap().currency, paid, "{name}");
        }
    }

    #[test]
    fn a_kept_quest_the_table_lost_is_let_go() {
        let (db, _) = db();
        let log = QuestLog {
            quests: vec![QuestProgress {
                quest_ref: "gone".into(),
                state: QuestState::Accepted as i32,
                ..Default::default()
            }],
        };
        assert_eq!(Journal::read(&db, &log), Journal::default());
    }
    #[test]
    fn a_saved_completion_count_cannot_wrap_back_to_first_rewards() {
        let (db, id) = db();
        let mut journal = Journal::default();
        assert!(journal.accept(&db, id));
        let mut log = journal.log(&db);
        log.quests[0].state = QuestState::Complete as i32;
        log.quests[0].completions = i32::MAX;
        let mut restored = Journal::read(&db, &log);
        assert!(restored.turn_in(&db, id).is_some());
        assert_eq!(restored.log(&db).quests[0].completions, i32::MAX);
        assert!(!restored.owed(&db, id));
    }

    #[test]
    fn new_objectives_require_reloading_the_journal_before_counting() {
        let (mut db, id) = db();
        let mut journal = Journal::default();
        assert!(journal.accept(&db, id));
        let saved = journal.log(&db);
        let mut quest = db.get(id).unwrap().clone();
        let goals = &mut quest.steps[0].objectives;
        let added = goals.len();
        goals.push(objective("added", 1));
        db.insert(quest);
        assert_eq!(journal.count(&db, id, added, 1), None);
        let mut restored = Journal::read(&db, &saved);
        assert_eq!(restored.count(&db, id, added, 1), Some(Moved::Counted));
    }
}
