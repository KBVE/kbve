//! The graphs compiled for walking.
//!
//! The proto is what is authored and shipped; a [`Book`] is what is walked.
//! Every graph, node, choice, flag and counter becomes a number once, at
//! load, so a step through a conversation is indexing and never hashing a
//! string -- which is what lets a server walk thousands of players through
//! them at once, and what lets the wire carry a node as four bytes.
//!
//! The numbers are a function of the registry: the same registry on the
//! server and the client compiles to the same numbers. They are not stable
//! across content changes, so nothing persisted should hold one.

use std::collections::{HashMap, HashSet};
use std::ops::Range;

use prost::Message;

use crate::gate::{Gate, Names, Scope};
use crate::proto::{
    DialogueEffect, DialogueEffectKind, DialogueGraph, DialogueNodeKind, DialogueRegistry,
};

/// A graph, by its place in the [`Book`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct GraphId(pub u16);

/// A node, by its place among every node in the [`Book`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct NodeId(pub u32);

/// A choice, by its place among every choice in the [`Book`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct ChoiceId(pub u32);

/// A world flag a graph reads or sets.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct FlagId(pub u32);

/// A number a graph keeps per speaker -- `respect`, `pestered`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CounterId(pub u16);

/// What a node does, as the walk and a renderer need to tell apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Says its text, then goes on.
    Line,
    /// Says its text and waits for a choice.
    Choice,
    /// Says its text and ends the conversation.
    End,
    /// Goes on without saying anything.
    Goto,
    /// Says one of its texts, picked by whoever draws it.
    RandomLine,
    /// Offers the quest it names.
    QuestOffer,
    /// Takes the quest it names back.
    QuestTurnIn,
    /// Opens the shop it names.
    ShopOpen,
    /// Runs the script it names.
    Script,
}

impl Kind {
    fn of(kind: i32) -> Option<Kind> {
        Some(match DialogueNodeKind::try_from(kind).ok()? {
            DialogueNodeKind::Unspecified => return None,
            DialogueNodeKind::Line => Kind::Line,
            DialogueNodeKind::Choice => Kind::Choice,
            DialogueNodeKind::End => Kind::End,
            DialogueNodeKind::Goto => Kind::Goto,
            DialogueNodeKind::RandomLine => Kind::RandomLine,
            DialogueNodeKind::QuestOffer => Kind::QuestOffer,
            DialogueNodeKind::QuestTurnIn => Kind::QuestTurnIn,
            DialogueNodeKind::ShopOpen => Kind::ShopOpen,
            DialogueNodeKind::Script => Kind::Script,
        })
    }
}

/// One conversation.
#[derive(Debug)]
pub struct Graph {
    /// The authored ref, e.g. `marlow`.
    pub r#ref: Box<str>,
    /// Who it is with, for a heading.
    pub name: Box<str>,
    /// The speaker's ULID, for nodes that do not name their own.
    pub speaker: Option<u128>,
    /// Highest priority first.
    pub(crate) entries: Box<[Entry]>,
    pub(crate) nodes: Range<u32>,
}

#[derive(Debug)]
pub(crate) struct Entry {
    pub node: NodeId,
    pub gate: Gate,
}

/// One node.
#[derive(Debug)]
pub struct Node {
    /// The graph it is in.
    pub graph: GraphId,
    /// Its authored id, unique within its graph.
    pub id: Box<str>,
    /// What it does.
    pub kind: Kind,
    /// What it says: one entry, or several for [`Kind::RandomLine`].
    pub texts: Box<[Box<str>]>,
    /// Its own speaker, when it is not the graph's.
    pub speaker: Option<u128>,
    /// The quest, shop or script it is about.
    pub subject: Option<Box<str>>,
    pub(crate) gate: Gate,
    pub(crate) next: Option<NodeId>,
    pub(crate) choices: Range<u32>,
    pub(crate) on_enter: Box<[Effect]>,
    pub(crate) on_exit: Box<[Effect]>,
    pub(crate) once: bool,
    /// Whether anything asks if it was seen. Only these are remembered, so a
    /// player's memory grows with what the content reads, not with how much
    /// they have talked.
    pub(crate) watched: bool,
}

/// One thing the player can say back.
#[derive(Debug)]
pub struct Choice {
    /// The node it is offered at.
    pub node: NodeId,
    /// Its authored id, unique within its node.
    pub id: Box<str>,
    /// What the player reads.
    pub label: Box<str>,
    pub(crate) gate: Gate,
    pub(crate) show_closed: bool,
    pub(crate) effects: Box<[Effect]>,
    pub(crate) next: Option<NodeId>,
    pub(crate) once: bool,
}

/// An effect the walk applies itself, or hands to the game.
#[derive(Debug)]
pub(crate) enum Effect {
    Flag(FlagId, bool),
    Bump(CounterId, i32),
    Game(DialogueEffect),
}

/// Every graph, compiled.
#[derive(Debug, Default)]
pub struct Book {
    pub(crate) graphs: Box<[Graph]>,
    pub(crate) nodes: Box<[Node]>,
    pub(crate) choices: Box<[Choice]>,
    by_ref: HashMap<Box<str>, GraphId>,
    by_ulid: HashMap<u128, GraphId>,
    flags: Names,
    counters: Names,
}

/// A graph that cannot be compiled: which, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fault {
    /// The graph's ref, or empty when the registry itself would not decode.
    pub graph: String,
    /// What is wrong with it.
    pub why: String,
}

impl std::fmt::Display for Fault {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.graph, self.why)
    }
}

impl std::error::Error for Fault {}

impl Book {
    /// Decodes and compiles an encoded `DialogueRegistry`.
    pub fn from_bytes(bytes: &[u8]) -> Result<Book, Fault> {
        let registry = DialogueRegistry::decode(bytes).map_err(|why| Fault {
            graph: String::new(),
            why: why.to_string(),
        })?;
        Book::compile(registry.graphs)
    }

    /// Compiles graphs, in the order given: the order is the numbering.
    pub fn compile(graphs: impl IntoIterator<Item = DialogueGraph>) -> Result<Book, Fault> {
        let mut book = Book::default();
        let mut graphs_out = Vec::new();
        let mut nodes = Vec::new();
        let mut choices = Vec::new();
        for graph in graphs {
            let id = u16::try_from(graphs_out.len())
                .ok()
                .map(GraphId)
                .ok_or_else(|| Fault {
                    graph: graph.r#ref.clone(),
                    why: "more graphs than a GraphId holds".into(),
                })?;
            let fault = |why: String| Fault {
                graph: graph.r#ref.clone(),
                why,
            };
            if book
                .by_ref
                .insert(graph.r#ref.as_str().into(), id)
                .is_some()
            {
                return Err(fault("ref twice".into()));
            }
            if let Some(ulid) = graph.id.as_ref().and_then(ulid128) {
                book.by_ulid.insert(ulid, id);
            }
            graphs_out.push(
                compile_graph(
                    id,
                    &graph,
                    &mut nodes,
                    &mut choices,
                    &mut book.flags,
                    &mut book.counters,
                )
                .map_err(fault)?,
            );
        }
        book.graphs = graphs_out.into();
        book.nodes = nodes.into();
        book.choices = choices.into();
        Ok(book)
    }

    /// A graph by its authored ref.
    pub fn graph_id(&self, r#ref: &str) -> Option<GraphId> {
        self.by_ref.get(r#ref).copied()
    }

    /// A graph by the ULID a creature row points at.
    pub fn graph_by_ulid(&self, ulid: u128) -> Option<GraphId> {
        self.by_ulid.get(&ulid).copied()
    }

    /// A graph.
    pub fn graph(&self, id: GraphId) -> Option<&Graph> {
        self.graphs.get(usize::from(id.0))
    }

    /// A node.
    pub fn node(&self, id: NodeId) -> Option<&Node> {
        self.nodes.get(id.0 as usize)
    }

    /// A choice.
    pub fn choice(&self, id: ChoiceId) -> Option<&Choice> {
        self.choices.get(id.0 as usize)
    }

    /// The choice in `slot` at `node`, as the wire names it.
    pub fn slot(&self, node: NodeId, slot: u8) -> Option<ChoiceId> {
        let range = &self.node(node)?.choices;
        let at = range.start + u32::from(slot);
        range.contains(&at).then_some(ChoiceId(at))
    }

    /// A flag by name, for the game to set from outside a conversation. A
    /// flag no graph mentions has no id, and nothing would read it.
    pub fn flag(&self, name: &str) -> Option<FlagId> {
        self.flags.get(name).map(FlagId)
    }

    /// A flag's name.
    pub fn flag_name(&self, id: FlagId) -> &str {
        self.flags.name(id.0)
    }

    /// A counter by name.
    pub fn counter(&self, name: &str) -> Option<CounterId> {
        self.counters
            .get(name)
            .and_then(|id| u16::try_from(id).ok().map(CounterId))
    }

    /// A counter's name.
    pub fn counter_name(&self, id: CounterId) -> &str {
        self.counters.name(u32::from(id.0))
    }

    /// A node of a graph by its authored id.
    pub fn node_named(&self, graph: GraphId, id: &str) -> Option<NodeId> {
        let nodes = self.graph(graph)?.nodes.clone();
        nodes
            .into_iter()
            .find(|&at| &*self.nodes[at as usize].id == id)
            .map(NodeId)
    }

    /// A choice of a node by its authored id.
    pub fn choice_named(&self, node: NodeId, id: &str) -> Option<ChoiceId> {
        let choices = self.node(node)?.choices.clone();
        choices
            .into_iter()
            .find(|&at| &*self.choices[at as usize].id == id)
            .map(ChoiceId)
    }

    /// How many graphs there are.
    pub fn len(&self) -> usize {
        self.graphs.len()
    }

    /// Whether there are none.
    pub fn is_empty(&self) -> bool {
        self.graphs.is_empty()
    }
}

fn compile_graph(
    id: GraphId,
    graph: &DialogueGraph,
    nodes: &mut Vec<Node>,
    choices: &mut Vec<Choice>,
    flags: &mut Names,
    counters: &mut Names,
) -> Result<Graph, String> {
    let base = u32::try_from(nodes.len()).map_err(|_| "more nodes than a NodeId holds")?;
    let mut local: HashMap<&str, NodeId> = HashMap::new();
    for (at, node) in graph.nodes.iter().enumerate() {
        let here = NodeId(base + at as u32);
        if local.insert(node.id.as_str(), here).is_some() {
            return Err(format!("node {} twice", node.id));
        }
    }
    let next = |said: Option<&String>, at: &str| -> Result<Option<NodeId>, String> {
        match said.map(String::as_str).filter(|id| !id.is_empty()) {
            None => Ok(None),
            Some(id) => local
                .get(id)
                .copied()
                .map(Some)
                .ok_or_else(|| format!("{at} goes to {id}, which no node is")),
        }
    };
    let mut watched = HashSet::new();
    let mut scope = Scope {
        local: &local,
        flags,
        counters,
        watched: &mut watched,
    };

    let mut entries = Vec::new();
    let mut ordered: Vec<_> = graph.entries.iter().collect();
    ordered.sort_by_key(|entry| std::cmp::Reverse(entry.priority.unwrap_or(0)));
    for entry in ordered {
        entries.push(Entry {
            node: next(Some(&entry.node_id), "an entry")?.ok_or("an entry names no node")?,
            gate: Gate::compile(entry.condition.as_ref(), &mut scope)?,
        });
    }

    for (at, node) in graph.nodes.iter().enumerate() {
        let here = NodeId(base + at as u32);
        let kind = Kind::of(node.kind).ok_or_else(|| format!("{} has no kind", node.id))?;
        let mut offered: Vec<_> = node.choices.iter().collect();
        offered.sort_by_key(|choice| choice.order.unwrap_or(0));
        if offered.len() > usize::from(u8::MAX) + 1 {
            return Err(format!(
                "{} offers more choices than a slot reaches",
                node.id
            ));
        }
        let first =
            u32::try_from(choices.len()).map_err(|_| "more choices than a ChoiceId holds")?;
        for (slot, choice) in offered.iter().enumerate() {
            if offered[..slot].iter().any(|seen| seen.id == choice.id) {
                return Err(format!("{} offers {} twice", node.id, choice.id));
            }
            choices.push(Choice {
                node: here,
                id: choice.id.as_str().into(),
                label: choice.label.as_str().into(),
                gate: Gate::compile(choice.condition.as_ref(), &mut scope)?,
                show_closed: choice.show_when_unavailable.unwrap_or(false),
                effects: effects(&choice.effects, &mut scope)?,
                next: next(
                    choice.next_node_id.as_ref(),
                    &format!("{}.{}", node.id, choice.id),
                )?,
                once: choice.once.unwrap_or(false),
            });
        }
        let once = node.once.unwrap_or(false);
        if once {
            scope.watched.insert(here);
        }
        nodes.push(Node {
            graph: id,
            id: node.id.as_str().into(),
            kind,
            texts: node.texts.iter().map(|text| text.as_str().into()).collect(),
            speaker: node.speaker_ref.as_ref().and_then(ulid128),
            subject: node
                .quest_ref
                .as_ref()
                .and_then(|quest| kbve_proto::ulid_text(Some(quest)))
                .or_else(|| node.shop_ref.clone())
                .or_else(|| node.script_ref.clone())
                .map(Into::into),
            gate: Gate::compile(node.condition.as_ref(), &mut scope)?,
            next: next(node.next_node_id.as_ref(), &node.id)?,
            choices: first..first + offered.len() as u32,
            on_enter: effects(&node.on_enter, &mut scope)?,
            on_exit: effects(&node.on_exit, &mut scope)?,
            once,
            watched: false,
        });
    }
    for here in watched {
        nodes[here.0 as usize].watched = true;
    }

    Ok(Graph {
        r#ref: graph.r#ref.as_str().into(),
        name: graph.name.as_str().into(),
        speaker: graph.default_speaker_ref.as_ref().and_then(ulid128),
        entries: entries.into(),
        nodes: base..base + graph.nodes.len() as u32,
    })
}

fn effects(said: &[DialogueEffect], scope: &mut Scope) -> Result<Box<[Effect]>, String> {
    said.iter()
        .map(|effect| {
            let kind = DialogueEffectKind::try_from(effect.kind)
                .unwrap_or(DialogueEffectKind::Unspecified);
            Ok(match kind {
                DialogueEffectKind::SetFlag | DialogueEffectKind::ClearFlag => {
                    let flag = effect
                        .flag
                        .as_deref()
                        .ok_or("a flag effect names no flag")?;
                    Effect::Flag(scope.flag(flag), kind == DialogueEffectKind::SetFlag)
                }
                // A disposition named by slug is a counter the speaker keeps;
                // one aimed at an NPC by ULID is the game's to apply.
                DialogueEffectKind::NpcDisposition if effect.slug.is_some() => Effect::Bump(
                    scope.counter(effect.slug.as_deref().unwrap_or_default())?,
                    effect.value.unwrap_or(1),
                ),
                _ => Effect::Game(effect.clone()),
            })
        })
        .collect()
}

pub(crate) fn ulid128(id: &kbve_proto::kbve::r#type::v1::Ulid) -> Option<u128> {
    <[u8; 16]>::try_from(id.value.as_slice())
        .ok()
        .map(u128::from_be_bytes)
}
