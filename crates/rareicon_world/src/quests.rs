//! Quests from `docs/questdb` that rareicon offers: what a player has under
//! way, how far through each step, and what a deed done in the world counts
//! toward. The authority keeps a [`Journal`] per player; a client reads it.

use kbve_proto::kbve::quest::v1::{
    ObjectiveType, Quest, QuestObjective, QuestProgress, QuestRegistry, QuestState, QuestStep,
};
pub use kbve_proto::kbve::quest::v1::{QuestItemReward, QuestLog, QuestRewards};
use prost::Message;

use crate::items::{self, ItemKey};

/// The `games` entry that puts a quest in this world.
pub const GAME: &str = "rareicon";

/// The quest a new player is given on arriving.
pub const FIRST: &str = "rareicon-first-steps";

static QUESTS: once_cell::race::OnceBox<Vec<Quest>> = once_cell::race::OnceBox::new();

fn offered(registry: QuestRegistry) -> Vec<Quest> {
    registry
        .quests
        .into_iter()
        .filter(|quest| quest.games.iter().any(|game| game == GAME))
        .collect()
}

/// Every quest this world offers.
pub fn quests() -> &'static [Quest] {
    QUESTS.get_or_init(|| {
        let registry = QuestRegistry::decode(kbve_registry::QUESTDB)
            .expect("the baked quest registry decodes");
        Box::new(offered(registry))
    })
}

/// The quest whose ref is `slug`.
pub fn quest(slug: &str) -> Option<&'static Quest> {
    quests().iter().find(|quest| quest.r#ref == slug)
}

/// Something a player did that an objective may count.
#[derive(Clone, Debug, PartialEq)]
pub enum Deed {
    /// Spoke to the villager whose row is this.
    Talked(String),
    /// Brought in by gathering.
    Gathered(ItemKey, u32),
    /// Made at a station.
    Made(ItemKey, u32),
    /// Sold to a stall.
    Sold(ItemKey, u32),
    /// Bought from a shop.
    Bought(ItemKey, u32),
    /// A conversation set this flag.
    Flag(String),
    /// Brought down a body of this row.
    Killed(String),
    /// Stood in the place of this ref.
    Visited(String),
}

/// Whether `target` names `key`: by its ref, by `tag:` one of its tags, or
/// `any`.
pub(crate) fn names_item(target: &str, key: ItemKey) -> bool {
    if target == "any" {
        return true;
    }
    let row = items::get(key);
    match target.strip_prefix("tag:") {
        Some(tag) => row.tags.iter().any(|held| held == tag),
        None => row.r#ref == target,
    }
}

/// How much of `objective` `deed` does: none, or a count toward it.
pub fn counts(objective: &QuestObjective, deed: &Deed) -> u32 {
    let kind = ObjectiveType::try_from(objective.r#type).unwrap_or(ObjectiveType::Unspecified);
    let named = |hit: &dyn Fn(&str) -> bool| objective.target_refs.iter().any(|t| hit(t));
    let item = |key: ItemKey, count: u32, prefix: Option<&str>| {
        let hit = |target: &str| match prefix {
            Some(prefix) => target
                .strip_prefix(prefix)
                .is_some_and(|rest| names_item(rest, key)),
            None => names_item(target, key),
        };
        if named(&hit) { count } else { 0 }
    };
    let one = |is: bool| u32::from(is);
    match (kind, deed) {
        (ObjectiveType::Interact, Deed::Talked(who)) => one(named(&|t: &str| t == who.as_str())),
        (ObjectiveType::Collect, Deed::Gathered(key, count)) => item(*key, *count, None),
        (ObjectiveType::Craft, Deed::Made(key, count)) => item(*key, *count, None),
        (ObjectiveType::Kill, Deed::Killed(what)) => {
            one(named(&|t: &str| t == what.as_str() || t == "any"))
        }
        (ObjectiveType::Visit | ObjectiveType::Explore, Deed::Visited(place)) => {
            one(named(&|t: &str| t == place.as_str()))
        }
        (ObjectiveType::Custom, Deed::Sold(key, count)) => item(*key, *count, Some("sell:")),
        (ObjectiveType::Custom, Deed::Bought(key, count)) => item(*key, *count, Some("buy:")),
        (ObjectiveType::Custom, Deed::Flag(flag)) => one(named(&|t: &str| {
            t.strip_prefix("flag:") == Some(flag.as_str())
        })),
        _ => 0,
    }
}

/// One quest under way: which step, and each of its objectives' counts.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Underway {
    /// The quest's ref.
    pub quest: String,
    /// Its step, by index.
    pub step: u16,
    /// That step's objectives' counts, in order.
    pub counts: Vec<u32>,
}

impl Underway {
    fn at(quest: &Quest, step: u16) -> Self {
        let objectives = quest
            .steps
            .get(usize::from(step))
            .map_or(0, |step| step.objectives.len());
        Underway {
            quest: quest.r#ref.clone(),
            step,
            counts: vec![0; objectives],
        }
    }
}

/// What a deed did to a journal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Moved {
    /// A count went up on a step still open.
    Counted(String),
    /// A step, by index, was done and the next begun.
    Stepped(String, u16),
    /// The last step, by index, was done.
    Finished(String, u16),
}

/// A player's quests: under way, and done.
#[cfg_attr(feature = "bevy", derive(bevy_ecs::component::Component))]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Journal {
    /// Whose, by the wire's player id: every client is sent every journal.
    pub player: u64,
    /// Under way, in the order taken.
    pub open: Vec<Underway>,
    /// Finished, by ref.
    pub done: Vec<String>,
}

impl Journal {
    /// Whether `slug` is under way or done and not to be taken again.
    pub fn has(&self, quest: &Quest) -> bool {
        self.open.iter().any(|open| open.quest == quest.r#ref)
            || (!quest.repeatable.unwrap_or(false) && self.done.contains(&quest.r#ref))
    }

    /// `quest` taken up at its first step, unless it is already held.
    pub fn start(&mut self, quest: &Quest) -> bool {
        if self.has(quest) || quest.steps.is_empty() {
            return false;
        }
        self.open.push(Underway::at(quest, 0));
        true
    }

    /// Each quest under way past the last step its row now has put back on it.
    pub fn mend<'q>(&mut self, find: impl Fn(&str) -> Option<&'q Quest>) {
        for open in &mut self.open {
            let Some(quest) = find(&open.quest) else {
                continue;
            };
            if usize::from(open.step) >= quest.steps.len() {
                *open = Underway::at(quest, quest.steps.len().saturating_sub(1) as u16);
            }
        }
    }

    /// This journal by name, which outlives an edit to its quests' rows.
    pub fn kept<'q>(&self, find: impl Fn(&str) -> Option<&'q Quest>) -> QuestLog {
        let open = self.open.iter().filter_map(|open| {
            let step = find(&open.quest)?.steps.get(usize::from(open.step));
            Some(QuestProgress {
                quest_ref: open.quest.clone(),
                state: QuestState::Accepted as i32,
                step_id: step.map(|step| step.id.clone()),
                objectives: step.map_or_else(Default::default, |step| {
                    step.objectives
                        .iter()
                        .zip(&open.counts)
                        .map(|(objective, have)| (objective.id.clone(), *have as i32))
                        .collect()
                }),
                completions: i32::from(self.done.contains(&open.quest)),
                ..Default::default()
            })
        });
        let closed = self
            .done
            .iter()
            .filter(|done| !self.open.iter().any(|open| open.quest == **done))
            .map(|done| QuestProgress {
                quest_ref: done.clone(),
                state: QuestState::TurnedIn as i32,
                completions: 1,
                ..Default::default()
            });
        QuestLog {
            quests: open.chain(closed).collect(),
        }
    }

    /// A kept journal under the rows `find` has: a quest no longer offered is
    /// dropped, unless done, and one whose step is gone begins again.
    pub fn restored<'q>(log: &QuestLog, find: impl Fn(&str) -> Option<&'q Quest>) -> Journal {
        let mut journal = Journal::default();
        for kept in &log.quests {
            if kept.state == QuestState::TurnedIn as i32 || kept.completions > 0 {
                journal.done.push(kept.quest_ref.clone());
            }
            if kept.state != QuestState::Accepted as i32 {
                continue;
            }
            let Some(quest) = find(&kept.quest_ref) else {
                continue;
            };
            let at = quest
                .steps
                .iter()
                .position(|step| kept.step_id.as_deref() == Some(step.id.as_str()))
                .unwrap_or(0);
            let Some(step) = quest.steps.get(at) else {
                continue;
            };
            let mut open = Underway::at(quest, at as u16);
            for (have, objective) in open.counts.iter_mut().zip(&step.objectives) {
                let count = kept.objectives.get(&objective.id).copied().unwrap_or(0);
                *have = count.max(0) as u32;
            }
            // Only a deed that counts moves a step on, and none would count.
            if met(step, &open.counts) {
                open = Underway::at(quest, at as u16);
            }
            journal.open.push(open);
        }
        journal
    }

    /// Each flag an open quest's current step still waits on.
    pub fn flags_wanted<'q>(&self, find: impl Fn(&str) -> Option<&'q Quest>) -> Vec<&'q str> {
        let mut wanted = Vec::new();
        for open in &self.open {
            let Some(step) =
                find(&open.quest).and_then(|quest| quest.steps.get(usize::from(open.step)))
            else {
                continue;
            };
            for (objective, have) in step.objectives.iter().zip(&open.counts) {
                if objective.r#type != ObjectiveType::Custom as i32
                    || *have >= objective.required_amount.max(1) as u32
                {
                    continue;
                }
                for target in &objective.target_refs {
                    if let Some(flag) = target.strip_prefix("flag:")
                        && !wanted.contains(&flag)
                    {
                        wanted.push(flag);
                    }
                }
            }
        }
        wanted
    }

    /// `deed` counted against every open quest's current step, with `find`
    /// naming each quest by ref.
    pub fn hear<'q>(
        &mut self,
        deed: &Deed,
        find: impl Fn(&str) -> Option<&'q Quest>,
    ) -> Vec<Moved> {
        let mut moved = Vec::new();
        let mut finished = Vec::new();
        for open in &mut self.open {
            let Some(quest) = find(&open.quest) else {
                continue;
            };
            let Some(step) = quest.steps.get(usize::from(open.step)) else {
                continue;
            };
            let mut counted = false;
            for (objective, have) in step.objectives.iter().zip(open.counts.iter_mut()) {
                let need = objective.required_amount.max(1) as u32;
                if *have >= need {
                    continue;
                }
                let more = counts(objective, deed);
                if more > 0 {
                    *have = (*have + more).min(need);
                    counted = true;
                }
            }
            if !counted {
                continue;
            }
            if !met(step, &open.counts) {
                moved.push(Moved::Counted(open.quest.clone()));
                continue;
            }
            let done = open.step;
            match next_step(quest, done) {
                Some(next) => {
                    *open = Underway::at(quest, next);
                    moved.push(Moved::Stepped(open.quest.clone(), done));
                }
                None => {
                    finished.push(open.quest.clone());
                    moved.push(Moved::Finished(open.quest.clone(), done));
                }
            }
        }
        self.open.retain(|open| !finished.contains(&open.quest));
        for quest in finished {
            if !self.done.contains(&quest) {
                self.done.push(quest);
            }
        }
        moved
    }

    /// Where `quest`, by ref or ULID text, stands, as
    /// `kbve.common.v1.QuestStatus` numbers it: what a conversation asks.
    pub fn status(&self, quest: &str) -> i32 {
        use kbve_proto::kbve::common::v1::QuestStatus;
        let slug = quests()
            .iter()
            .find(|row| kbve_proto::ulid_text(row.id.as_ref()).as_deref() == Some(quest))
            .map_or(quest, |row| row.r#ref.as_str());
        let status = if self.open.iter().any(|open| open.quest == slug) {
            QuestStatus::Active
        } else if self.done.iter().any(|done| done == slug) {
            QuestStatus::TurnedIn
        } else {
            QuestStatus::Unspecified
        };
        status as i32
    }

    /// The quest to show first: the earliest taken still open.
    pub fn tracked(&self) -> Option<&Underway> {
        self.open.first()
    }
}

/// Whether `counts` are all that `step` needs.
fn met(step: &QuestStep, counts: &[u32]) -> bool {
    step.objectives.iter().zip(counts).all(|(objective, have)| {
        objective.is_optional.unwrap_or(false) || *have >= objective.required_amount.max(1) as u32
    })
}

/// The step after `step`: the one it names, else the next in order.
fn next_step(quest: &Quest, step: u16) -> Option<u16> {
    let at = quest.steps.get(usize::from(step))?;
    match at.next_step_id.as_deref() {
        Some(id) => quest
            .steps
            .iter()
            .position(|step| step.id == id)
            .map(|at| at as u16),
        None => {
            let next = step + 1;
            (usize::from(next) < quest.steps.len()).then_some(next)
        }
    }
}

/// Each objective of a step as the HUD says it: what, how many, of how many.
pub type Wanted = Vec<(String, u32, u32)>;

/// What the HUD says of the step `open` is on: the quest's title, then each
/// objective still wanted.
pub fn told(open: &Underway, quest: &Quest) -> Option<(String, Wanted)> {
    let step = quest.steps.get(usize::from(open.step))?;
    let wanted = step
        .objectives
        .iter()
        .zip(&open.counts)
        .filter(|(objective, _)| !objective.hidden.unwrap_or(false))
        .map(|(objective, have)| {
            (
                objective.description.clone(),
                *have,
                objective.required_amount.max(1) as u32,
            )
        })
        .collect();
    Some((quest.title.clone(), wanted))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::items::item;

    fn objective(kind: ObjectiveType, targets: &[&str], need: i32) -> QuestObjective {
        QuestObjective {
            id: "o".into(),
            description: "do it".into(),
            r#type: kind as i32,
            target_refs: targets.iter().map(|t| t.to_string()).collect(),
            required_amount: need,
            ..Default::default()
        }
    }

    fn step(id: &str, objectives: Vec<QuestObjective>) -> QuestStep {
        QuestStep {
            id: id.into(),
            objectives,
            ..Default::default()
        }
    }

    fn chain() -> Quest {
        Quest {
            r#ref: "chain".into(),
            title: "A chain".into(),
            games: vec![GAME.into()],
            steps: vec![
                step(
                    "talk",
                    vec![objective(ObjectiveType::Interact, &["marlow"], 1)],
                ),
                step(
                    "gather",
                    vec![objective(
                        ObjectiveType::Collect,
                        &[&items::get(item::RUBY).r#ref],
                        2,
                    )],
                ),
                step(
                    "sell",
                    vec![objective(ObjectiveType::Custom, &["sell:any"], 1)],
                ),
            ],
            ..Default::default()
        }
    }

    #[test]
    fn a_chain_steps_through_on_the_deeds_it_names() {
        let quest = chain();
        let find = |slug: &str| (slug == "chain").then_some(&quest);
        let mut journal = Journal::default();
        assert!(journal.start(&quest));
        assert!(!journal.start(&quest), "taken twice");

        assert!(journal.hear(&Deed::Talked("tam".into()), find).is_empty());
        assert_eq!(
            journal.hear(&Deed::Talked("marlow".into()), find),
            vec![Moved::Stepped("chain".into(), 0)]
        );
        assert_eq!(
            journal.hear(&Deed::Gathered(item::RUBY, 1), find),
            vec![Moved::Counted("chain".into())]
        );
        assert_eq!(journal.open[0].counts, vec![1]);
        journal.hear(&Deed::Gathered(item::RUBY, 5), find);
        assert_eq!(journal.open[0].step, 2);
        assert!(journal.hear(&Deed::Bought(item::RUBY, 1), find).is_empty());
        assert_eq!(
            journal.hear(&Deed::Sold(item::RUBY, 1), find),
            vec![Moved::Finished("chain".into(), 2)]
        );
        assert!(journal.open.is_empty());
        assert_eq!(journal.done, vec!["chain".to_string()]);
        assert!(!journal.start(&quest), "done and not repeatable");
    }

    #[test]
    fn a_flag_counts_only_for_its_own_name() {
        let wants = objective(ObjectiveType::Custom, &["flag:marlow_toll_paid"], 1);
        assert_eq!(counts(&wants, &Deed::Flag("marlow_toll_paid".into())), 1);
        assert_eq!(counts(&wants, &Deed::Flag("tam_heard".into())), 0);
    }

    #[test]
    fn only_the_current_steps_unmet_flags_are_wanted() {
        let quest = Quest {
            r#ref: "toll".into(),
            steps: vec![
                step(
                    "talk",
                    vec![objective(ObjectiveType::Interact, &["marlow"], 1)],
                ),
                step(
                    "pay",
                    vec![
                        objective(ObjectiveType::Custom, &["flag:paid", "sell:any"], 1),
                        objective(ObjectiveType::Custom, &["flag:heard", "flag:paid"], 0),
                        objective(ObjectiveType::Interact, &["flag:never"], 1),
                    ],
                ),
                step(
                    "cross",
                    vec![objective(ObjectiveType::Custom, &["flag:crossed"], 1)],
                ),
            ],
            ..Default::default()
        };
        let find = |slug: &str| (slug == "toll").then_some(&quest);
        let mut journal = Journal::default();
        assert!(journal.flags_wanted(find).is_empty());
        journal.start(&quest);
        assert!(journal.flags_wanted(find).is_empty(), "a later step's");
        journal.hear(&Deed::Talked("marlow".into()), find);
        assert_eq!(journal.flags_wanted(find), ["paid", "heard"]);
        journal.open[0].counts = vec![0, 1, 0];
        assert_eq!(journal.flags_wanted(find), ["paid"]);
        journal.open[0].counts = vec![1, 1, 0];
        assert!(journal.flags_wanted(find).is_empty(), "both met");
    }

    #[test]
    fn a_journal_past_its_rows_last_step_is_put_back_on_it() {
        let quest = chain();
        let find = |slug: &str| (slug == "chain").then_some(&quest);
        let mut journal = Journal::default();
        journal.start(&quest);
        let begun = journal.clone();
        journal.mend(find);
        assert_eq!(journal, begun, "one on a step it has is left alone");
        journal.open[0].step = 3;
        journal.open[0].counts = Vec::new();
        journal.mend(find);
        assert_eq!(journal.open[0], Underway::at(&quest, 2));
        journal.hear(&Deed::Sold(item::RUBY, 1), find);
        assert_eq!(journal.done, ["chain"]);
    }

    #[test]
    fn a_kept_journal_reopens_on_its_step_by_name() {
        let mut quest = chain();
        let mut journal = Journal::default();
        journal.start(&quest);
        journal.hear(&Deed::Talked("marlow".into()), |_| Some(&quest));
        journal.hear(&Deed::Gathered(item::RUBY, 1), |_| Some(&quest));
        let kept = journal.kept(|_| Some(&quest));
        assert_eq!(Journal::restored(&kept, |_| Some(&quest)), journal);

        quest.steps.insert(1, step("rest", Vec::new()));
        let back = Journal::restored(&kept, |_| Some(&quest));
        assert_eq!(back.open[0].step, 2);
        assert_eq!(back.open[0].counts, [1]);

        quest.steps.retain(|step| step.id != "gather");
        let back = Journal::restored(&kept, |_| Some(&quest));
        assert_eq!(back.open, [Underway::at(&quest, 0)], "its step is gone");
        assert!(Journal::restored(&kept, |_| None).open.is_empty());
    }

    #[test]
    fn a_kept_step_its_row_now_asks_less_of_can_still_be_done() {
        let mut quest = chain();
        let mut journal = Journal::default();
        journal.start(&quest);
        journal.hear(&Deed::Talked("marlow".into()), |_| Some(&quest));
        journal.hear(&Deed::Gathered(item::RUBY, 1), |_| Some(&quest));
        let kept = journal.kept(|_| Some(&quest));
        quest.steps[1].objectives[0].required_amount = 1;
        let mut back = Journal::restored(&kept, |_| Some(&quest));
        back.hear(&Deed::Gathered(item::RUBY, 1), |_| Some(&quest));
        assert_eq!(back.open[0].step, 2);
    }

    #[test]
    fn a_quest_done_stays_done_and_one_taken_again_is_both() {
        let quest = chain();
        let find = |slug: &str| (slug == "chain").then_some(&quest);
        let mut journal = Journal {
            done: vec!["chain".into(), "old".into()],
            ..Default::default()
        };
        assert_eq!(Journal::restored(&journal.kept(find), find), journal);
        journal.open.push(Underway::at(&quest, 1));
        assert_eq!(Journal::restored(&journal.kept(find), find), journal);
    }

    #[test]
    fn an_item_is_named_by_its_ref_or_a_tag() {
        let row = items::get(item::RUBY);
        let by_ref = objective(ObjectiveType::Craft, &[&row.r#ref], 1);
        assert_eq!(counts(&by_ref, &Deed::Made(item::RUBY, 3)), 3);
        if let Some(tag) = row.tags.first() {
            let by_tag = objective(ObjectiveType::Craft, &[&format!("tag:{tag}")], 1);
            assert_eq!(counts(&by_tag, &Deed::Made(item::RUBY, 1)), 1);
        }
        assert_eq!(counts(&by_ref, &Deed::Gathered(item::RUBY, 1)), 0);
    }

    #[test]
    fn the_hud_is_told_the_step_and_its_counts() {
        let quest = chain();
        let open = Underway {
            quest: "chain".into(),
            step: 1,
            counts: vec![1],
        };
        let (title, wanted) = told(&open, &quest).unwrap();
        assert_eq!(title, "A chain");
        assert_eq!(wanted, vec![("do it".to_string(), 1, 2)]);
    }

    #[test]
    fn every_quest_offered_here_has_steps() {
        for quest in quests() {
            assert!(!quest.steps.is_empty(), "{} has no steps", quest.r#ref);
        }
    }
}
