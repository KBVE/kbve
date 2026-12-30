//! What one player's conversations leave behind.
//!
//! Sorted vectors of small numbers rather than sets of strings: a player who
//! has talked to everyone is a few hundred bytes, a lookup is a binary search
//! over one cache line or two, and the whole of it copies and serializes as
//! flat arrays. The numbers are [`Book`](crate::Book) numbers, so this is the
//! live form; [`Kept`] is the one a save keeps.

use crate::book::{Book, ChoiceId, CounterId, FlagId, GraphId, NodeId};
use crate::{DialogueCount, DialogueKept};

/// Visits share the counters' table under this key.
const VISITS: u16 = u16::MAX;

/// One player's flags, counters, visits and once-only marks.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Memory {
    flags: Marks,
    seen: Marks,
    taken: Marks,
    /// By `graph << 16 | counter`, so every count a speaker keeps is
    /// adjacent.
    counts: Vec<(u32, i32)>,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
struct Marks(Vec<u32>);

impl Marks {
    fn has(&self, key: u32) -> bool {
        self.0.binary_search(&key).is_ok()
    }

    fn set(&mut self, key: u32, on: bool) {
        match (self.0.binary_search(&key), on) {
            (Err(at), true) => self.0.insert(at, key),
            (Ok(at), false) => {
                self.0.remove(at);
            }
            _ => {}
        }
    }
}

fn key(graph: GraphId, counter: u16) -> u32 {
    u32::from(graph.0) << 16 | u32::from(counter)
}

impl Memory {
    /// Whether a flag is set.
    pub fn flag(&self, flag: FlagId) -> bool {
        self.flags.has(flag.0)
    }

    /// Every flag set.
    pub fn flags(&self) -> impl Iterator<Item = FlagId> + '_ {
        self.flags.0.iter().map(|&id| FlagId(id))
    }

    /// Sets or clears a flag.
    pub fn set_flag(&mut self, flag: FlagId, on: bool) {
        self.flags.set(flag.0, on);
    }

    /// Whether a watched node has been entered.
    pub fn seen(&self, node: NodeId) -> bool {
        self.seen.has(node.0)
    }

    pub(crate) fn see(&mut self, node: NodeId) {
        self.seen.set(node.0, true);
    }

    /// Whether a once-only choice has been taken.
    pub fn taken(&self, choice: ChoiceId) -> bool {
        self.taken.has(choice.0)
    }

    pub(crate) fn take(&mut self, choice: ChoiceId) {
        self.taken.set(choice.0, true);
    }

    /// A counter this graph's speaker keeps. 0 until something moves it.
    pub fn count(&self, graph: GraphId, counter: CounterId) -> i32 {
        self.get(key(graph, counter.0))
    }

    /// Moves a counter.
    pub fn bump(&mut self, graph: GraphId, counter: CounterId, by: i32) {
        self.add(key(graph, counter.0), by);
    }

    /// How many times a graph has been opened.
    pub fn visits(&self, graph: GraphId) -> i32 {
        self.get(key(graph, VISITS))
    }

    pub(crate) fn visit(&mut self, graph: GraphId) {
        self.add(key(graph, VISITS), 1);
    }

    fn get(&self, key: u32) -> i32 {
        self.counts
            .binary_search_by_key(&key, |&(k, _)| k)
            .map_or(0, |at| self.counts[at].1)
    }

    fn add(&mut self, key: u32, by: i32) {
        match self.counts.binary_search_by_key(&key, |&(k, _)| k) {
            Ok(at) => self.counts[at].1 = self.counts[at].1.saturating_add(by),
            Err(at) => self.counts.insert(at, (key, by)),
        }
    }
}

/// A [`Memory`] by name, which outlives the [`Book`] it was kept under: a
/// graph, node or choice since renamed or removed is forgotten, not misread.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Kept {
    /// Flags set.
    pub flags: Vec<String>,
    /// Watched nodes entered, as `graph/node`.
    pub seen: Vec<String>,
    /// Once-only choices taken, as `graph/node/choice`.
    pub taken: Vec<String>,
    /// Counters by graph and name; no name is the graph's visits.
    pub counts: Vec<(String, Option<String>, i32)>,
}

impl From<Kept> for DialogueKept {
    fn from(kept: Kept) -> Self {
        let counts = kept.counts.into_iter();
        Self {
            flags: kept.flags,
            seen: kept.seen,
            taken: kept.taken,
            counts: counts
                .map(|(graph_ref, counter, count)| DialogueCount {
                    graph_ref,
                    counter,
                    count,
                })
                .collect(),
        }
    }
}

impl From<DialogueKept> for Kept {
    fn from(kept: DialogueKept) -> Self {
        let counts = kept.counts.into_iter();
        Self {
            flags: kept.flags,
            seen: kept.seen,
            taken: kept.taken,
            counts: counts
                .map(|count| (count.graph_ref, count.counter, count.count))
                .collect(),
        }
    }
}

impl Memory {
    /// This memory by name.
    pub fn kept(&self, book: &Book) -> Kept {
        let node = |id: u32| {
            let node = book.node(NodeId(id))?;
            Some((
                book.graph(node.graph)?.r#ref.to_string(),
                node.id.to_string(),
            ))
        };
        Kept {
            flags: self
                .flags
                .0
                .iter()
                .map(|&id| book.flag_name(FlagId(id)).to_string())
                .collect(),
            seen: self
                .seen
                .0
                .iter()
                .filter_map(|&id| node(id))
                .map(|(g, n)| format!("{g}/{n}"))
                .collect(),
            taken: self
                .taken
                .0
                .iter()
                .filter_map(|&id| {
                    let choice = book.choice(ChoiceId(id))?;
                    let (g, n) = node(choice.node.0)?;
                    Some(format!("{g}/{n}/{}", choice.id))
                })
                .collect(),
            counts: self
                .counts
                .iter()
                .filter_map(|&(key, by)| {
                    let graph = book.graph(GraphId((key >> 16) as u16))?.r#ref.to_string();
                    let counter = (key & 0xFFFF) as u16;
                    let name = (counter != VISITS)
                        .then(|| book.counter_name(CounterId(counter)).to_string());
                    Some((graph, name, by))
                })
                .collect(),
        }
    }

    /// A kept memory under `book`, less whatever it no longer has.
    pub fn restored(book: &Book, kept: &Kept) -> Memory {
        let node = |at: &str| {
            let (graph, node) = at.split_once('/')?;
            book.node_named(book.graph_id(graph)?, node)
        };
        let mut memory = Memory::default();
        for flag in kept.flags.iter().filter_map(|name| book.flag(name)) {
            memory.set_flag(flag, true);
        }
        for seen in kept.seen.iter().filter_map(|at| node(at)) {
            memory.see(seen);
        }
        for taken in kept.taken.iter().filter_map(|at| {
            let (at, choice) = at.rsplit_once('/')?;
            book.choice_named(node(at)?, choice)
        }) {
            memory.take(taken);
        }
        for (graph, name, by) in &kept.counts {
            let Some(graph) = book.graph_id(graph) else {
                continue;
            };
            let counter = match name {
                None => VISITS,
                Some(name) => match book.counter(name) {
                    Some(counter) => counter.0,
                    None => continue,
                },
            };
            memory.add(key(graph, counter), *by);
        }
        memory
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::DialogueEffect;
    use prost::Message as _;

    fn quiet(_: &DialogueEffect) {}

    fn through_the_wire(kept: &Kept) -> Kept {
        let bytes = DialogueKept::from(kept.clone()).encode_to_vec();
        DialogueKept::decode(bytes.as_slice()).unwrap().into()
    }

    #[test]
    fn a_kept_memory_comes_back_as_it_was() {
        let book = crate::walk::tests::book();
        let marlow = book.graph_id("marlow").unwrap();
        let mut memory = Memory::default();
        let greet = book.open(marlow, &mut memory, &(), &mut quiet).unwrap();
        let crate::Step::At(menu) = book.go_on(greet, &mut memory, &(), &mut quiet).unwrap() else {
            panic!("the greeting goes on to the menu");
        };
        let toll = book
            .offered(menu, &memory, &())
            .find(|offer| &*book.choice(offer.choice).unwrap().id == "ask_toll")
            .unwrap();
        let crate::Step::At(toll) = book
            .take(menu, toll.slot, &mut memory, &(), &mut quiet)
            .unwrap()
        else {
            panic!("asking about the toll goes somewhere");
        };
        let pay = book
            .offered(toll, &memory, &())
            .find(|offer| &*book.choice(offer.choice).unwrap().id == "pay")
            .unwrap();
        book.take(toll, pay.slot, &mut memory, &(), &mut quiet)
            .unwrap();

        let kept = memory.kept(&book);
        assert!(kept.flags.contains(&"marlow_toll_paid".to_string()));
        assert!(kept.counts.contains(&("marlow".into(), None, 1)));
        assert_eq!(Memory::restored(&book, &kept), memory);
    }

    #[test]
    fn what_a_book_no_longer_has_is_forgotten() {
        let book = crate::walk::tests::book();
        let kept = Kept {
            flags: vec!["no_such_flag".into()],
            seen: vec!["marlow/no_such_node".into(), "no_such_graph/greet".into()],
            taken: vec!["marlow/greet/no_such_choice".into()],
            counts: vec![("no_such_graph".into(), None, 3)],
        };
        assert_eq!(Memory::restored(&book, &kept), Memory::default());
    }

    #[test]
    fn a_save_read_back_is_the_same_kept() {
        let kept = Kept {
            flags: vec!["marlow_toll_paid".into()],
            seen: vec!["marlow/greet".into()],
            taken: vec!["marlow/toll/pay".into()],
            counts: vec![
                ("marlow".into(), None, 2),
                ("marlow".into(), Some("disposition".into()), -5),
            ],
        };
        assert_eq!(through_the_wire(&kept), kept);
        assert_eq!(through_the_wire(&Kept::default()), Kept::default());
    }

    #[test]
    fn a_node_renamed_since_the_save_is_forgotten_not_misread() {
        let graph = |nodes: [&str; 2]| crate::DialogueGraph {
            r#ref: "mara".into(),
            nodes: nodes
                .map(|id| crate::DialogueNode {
                    id: id.into(),
                    kind: crate::DialogueNodeKind::End as i32,
                    once: Some(true),
                    ..Default::default()
                })
                .into(),
            ..Default::default()
        };
        let book = |nodes| {
            let registry = crate::DialogueRegistry {
                graphs: vec![graph(nodes)],
                ..Default::default()
            };
            Book::from_bytes(&registry.encode_to_vec()).unwrap()
        };
        let at = |book: &Book, node| book.node_named(book.graph_id("mara").unwrap(), node);

        let before = book(["greet", "farewell"]);
        let mut memory = Memory::default();
        memory.see(at(&before, "greet").unwrap());
        memory.see(at(&before, "farewell").unwrap());
        let kept = through_the_wire(&memory.kept(&before));

        let after = book(["farewell", "welcome"]);
        let back = Memory::restored(&after, &kept);
        assert!(back.seen(at(&after, "farewell").unwrap()));
        assert!(!back.seen(at(&after, "welcome").unwrap()));
    }
}
