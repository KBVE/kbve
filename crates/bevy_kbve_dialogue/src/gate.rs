//! Conditions, compiled: a node's or a choice's condition as a list of tests
//! that read numbers, with the `expression` escape hatch parsed once at load
//! rather than on every look.
//!
//! What an expression may say:
//!
//! - `seen:<node>` / `!seen:<node>` -- a node in the same graph was entered
//! - `flag:<name>` / `!flag:<name>`
//! - `<counter> <op> <n>` -- a number this speaker keeps, e.g. `respect>=2`
//! - `visits <op> <n>`, `level <op> <n>`
//! - `quest.<slug> <op> <n>` -- the quest's status, as `QuestStatus` numbers it
//!
//! joined by `&&`, with `op` one of `>= <= == != > <`. Anything else is a
//! compile fault: an author typo should fail the bake, not quietly gate a
//! choice shut for everyone.

use std::collections::{HashMap, HashSet};

use kbve_proto::kbve::common::v1::QuestStatus;

use crate::book::{CounterId, FlagId, GraphId, NodeId, ulid128};
use crate::memory::Memory;
use crate::proto::DialogueCondition;

/// What the game knows about a player that a condition can ask.
///
/// Flags, counters, visits and seen nodes are the conversation's own, in
/// [`Memory`]; this is the rest, which lives in the game's systems. Every
/// answer defaults to "nothing", so a game wires only what its graphs ask.
pub trait Facts {
    /// The player's level.
    fn level(&self) -> i32 {
        0
    }
    /// A quest's status as `QuestStatus` numbers it, by the slug or ULID text
    /// the graph names it with. 0 for a quest the player has never met.
    fn quest(&self, quest: &str) -> i32 {
        let _ = quest;
        0
    }
    /// Whether the player carries the item.
    fn carries(&self, item: u128) -> bool {
        let _ = item;
        false
    }
    /// The player's class.
    fn class(&self) -> Option<&str> {
        None
    }
    /// The player's standing with a faction.
    fn reputation(&self, faction: u128) -> Option<i32> {
        let _ = faction;
        None
    }
    /// What an NPC thinks of the player.
    fn disposition(&self, npc: u128) -> Option<i32> {
        let _ = npc;
        None
    }
    /// The player's score in a skill.
    fn skill(&self, skill: &str) -> i32 {
        let _ = skill;
        0
    }
}

/// Knows nothing.
impl Facts for () {}

/// Interned names: a name becomes a number the first time it is seen.
#[derive(Debug, Default)]
pub(crate) struct Names {
    by_name: HashMap<Box<str>, u32>,
    names: Vec<Box<str>>,
}

impl Names {
    pub fn intern(&mut self, name: &str) -> u32 {
        if let Some(&id) = self.by_name.get(name) {
            return id;
        }
        let id = self.names.len() as u32;
        self.names.push(name.into());
        self.by_name.insert(name.into(), id);
        id
    }

    pub fn get(&self, name: &str) -> Option<u32> {
        self.by_name.get(name).copied()
    }

    pub fn name(&self, id: u32) -> &str {
        self.names.get(id as usize).map_or("", |name| name)
    }
}

/// What a graph's conditions are compiled against.
pub(crate) struct Scope<'a> {
    pub local: &'a HashMap<&'a str, NodeId>,
    pub flags: &'a mut Names,
    pub counters: &'a mut Names,
    pub watched: &'a mut HashSet<NodeId>,
}

impl Scope<'_> {
    pub fn flag(&mut self, name: &str) -> FlagId {
        FlagId(self.flags.intern(name))
    }

    /// `u16::MAX` is visits' own key in [`Memory`].
    pub fn counter(&mut self, name: &str) -> Result<CounterId, String> {
        u16::try_from(self.counters.intern(name))
            .ok()
            .filter(|&id| id != u16::MAX)
            .map(CounterId)
            .ok_or_else(|| "more counters than a CounterId holds".into())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Cmp {
    Lt,
    Le,
    Eq,
    Ne,
    Ge,
    Gt,
}

impl Cmp {
    fn holds(self, have: i32, want: i32) -> bool {
        match self {
            Cmp::Lt => have < want,
            Cmp::Le => have <= want,
            Cmp::Eq => have == want,
            Cmp::Ne => have != want,
            Cmp::Ge => have >= want,
            Cmp::Gt => have > want,
        }
    }
}

#[derive(Debug)]
pub(crate) enum Test {
    Flag(FlagId, bool),
    Seen(NodeId, bool),
    Count(CounterId, Cmp, i32),
    Visits(Cmp, i32),
    Level(Cmp, i32),
    Quest(Box<str>, Cmp, i32),
    /// Any of these states; none written means any the player has reached.
    QuestIn(Box<str>, Box<[i32]>),
    Carries(u128),
    Class(Box<str>),
    Reputation(u128, i32),
    Disposition(u128, i32),
    Skill(Box<str>, i32),
    /// A condition naming something that cannot be: it never holds, which
    /// is the safe way for a guard to be wrong.
    Never,
}

/// Every test must hold; none means always.
#[derive(Debug, Default)]
pub(crate) struct Gate(Box<[Test]>);

impl Gate {
    pub fn compile(said: Option<&DialogueCondition>, scope: &mut Scope) -> Result<Gate, String> {
        let Some(c) = said else {
            return Ok(Gate::default());
        };
        let mut tests = Vec::new();
        for flag in &c.required_flags {
            tests.push(Test::Flag(scope.flag(flag), true));
        }
        for flag in &c.blocked_flags {
            tests.push(Test::Flag(scope.flag(flag), false));
        }
        for quest in &c.quests {
            tests.push(match kbve_proto::ulid_text(quest.quest_ref.as_ref()) {
                Some(name) => Test::QuestIn(name.into(), quest.states.as_slice().into()),
                None => Test::Never,
            });
        }
        if let Some(min) = c.min_level {
            tests.push(Test::Level(Cmp::Ge, min));
        }
        if let Some(max) = c.max_level {
            tests.push(Test::Level(Cmp::Le, max));
        }
        for item in &c.required_item_refs {
            tests.push(ulid128(item).map_or(Test::Never, Test::Carries));
        }
        if let Some(class) = &c.required_class {
            tests.push(Test::Class(class.as_str().into()));
        }
        let about = c.faction_ref.as_ref().and_then(ulid128);
        if let Some(min) = c.min_reputation {
            tests.push(about.map_or(Test::Never, |faction| Test::Reputation(faction, min)));
        }
        if let Some(min) = c.min_disposition {
            tests.push(about.map_or(Test::Never, |npc| Test::Disposition(npc, min)));
        }
        if let Some(check) = &c.skill_check {
            let (skill, min) = check
                .split_once(':')
                .and_then(|(skill, min)| Some((skill.trim(), min.trim().parse().ok()?)))
                .ok_or_else(|| format!("skill check '{check}' is not skill:number"))?;
            tests.push(Test::Skill(skill.into(), min));
        }
        if let Some(min) = c.min_visits {
            tests.push(Test::Visits(Cmp::Ge, min));
        }
        if let Some(max) = c.max_visits {
            tests.push(Test::Visits(Cmp::Le, max));
        }
        if let Some(said) = &c.expression {
            expression(said, scope, &mut tests)?;
        }
        Ok(Gate(tests.into()))
    }

    pub fn holds<F: Facts + ?Sized>(&self, graph: GraphId, memory: &Memory, facts: &F) -> bool {
        self.0.iter().all(|test| match test {
            Test::Flag(flag, want) => memory.flag(*flag) == *want,
            Test::Seen(node, want) => memory.seen(*node) == *want,
            Test::Count(counter, cmp, n) => cmp.holds(memory.count(graph, *counter), *n),
            Test::Visits(cmp, n) => cmp.holds(memory.visits(graph), *n),
            Test::Level(cmp, n) => cmp.holds(facts.level(), *n),
            Test::Quest(quest, cmp, n) => cmp.holds(facts.quest(quest), *n),
            Test::QuestIn(quest, states) => {
                let state = facts.quest(quest);
                if states.is_empty() {
                    state != QuestStatus::Unspecified as i32 && state != QuestStatus::Locked as i32
                } else {
                    states.contains(&state)
                }
            }
            Test::Carries(item) => facts.carries(*item),
            Test::Class(class) => facts.class() == Some(&**class),
            Test::Reputation(faction, min) => facts.reputation(*faction).is_some_and(|r| r >= *min),
            Test::Disposition(npc, min) => facts.disposition(*npc).is_some_and(|d| d >= *min),
            Test::Skill(skill, min) => facts.skill(skill) >= *min,
            Test::Never => false,
        })
    }
}

fn expression(said: &str, scope: &mut Scope, tests: &mut Vec<Test>) -> Result<(), String> {
    for term in said.split("&&").map(str::trim) {
        let (want, bare) = match term.strip_prefix('!') {
            Some(rest) => (false, rest.trim()),
            None => (true, term),
        };
        if let Some(node) = bare.strip_prefix("seen:") {
            let node = *scope
                .local
                .get(node.trim())
                .ok_or_else(|| format!("'{term}' names no node in this graph"))?;
            scope.watched.insert(node);
            tests.push(Test::Seen(node, want));
            continue;
        }
        if let Some(flag) = bare.strip_prefix("flag:") {
            tests.push(Test::Flag(scope.flag(flag.trim()), want));
            continue;
        }
        if !want {
            return Err(format!("'{term}' cannot be negated"));
        }
        let (name, cmp, n) =
            comparison(bare).ok_or_else(|| format!("'{term}' is not an expression this reads"))?;
        tests.push(match name.strip_prefix("quest.") {
            Some(quest) => Test::Quest(quest.into(), cmp, n),
            None if name == "visits" => Test::Visits(cmp, n),
            None if name == "level" => Test::Level(cmp, n),
            None => Test::Count(scope.counter(name)?, cmp, n),
        });
    }
    Ok(())
}

fn comparison(term: &str) -> Option<(&str, Cmp, i32)> {
    const OPS: [(&str, Cmp); 6] = [
        (">=", Cmp::Ge),
        ("<=", Cmp::Le),
        ("==", Cmp::Eq),
        ("!=", Cmp::Ne),
        (">", Cmp::Gt),
        ("<", Cmp::Lt),
    ];
    OPS.iter().find_map(|(op, cmp)| {
        let (name, n) = term.split_once(op)?;
        let name = name.trim();
        let valid = !name.is_empty()
            && name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'));
        valid.then_some((name, *cmp, n.trim().parse().ok()?))
    })
}
