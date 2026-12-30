//! Walking a conversation: where it opens, what is offered, what a choice
//! does, and where it goes on to.
//!
//! The walk owns nothing. The caller holds the [`Memory`] and where the
//! player is ([`NodeId`]), and gets back the effects only the game can apply
//! -- a quest started, an item given -- through a callback, so a step
//! allocates nothing.
//!
//! A node whose condition fails falls through to the next node in the order
//! the graph was written, which is how a graph says "greet a stranger like
//! this, a regular like that": the variants are written one after another and
//! the first that holds is the one said.

use crate::book::{Book, ChoiceId, Effect, GraphId, Kind, NodeId};
use crate::gate::Facts;
use crate::memory::Memory;
use crate::proto::DialogueEffect;

/// Where a step leaves the conversation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// At this node: say it, and offer what it offers.
    At(NodeId),
    /// Over.
    End,
}

/// A choice as it is offered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Offer {
    /// Its place at the node, which is what the player sends back.
    pub slot: u8,
    /// The choice.
    pub choice: ChoiceId,
    /// False when it is shown but cannot be taken.
    pub open: bool,
}

/// Why a step was not taken.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    /// The node is not in the book.
    NoNode,
    /// The node offers nothing in that slot.
    NoChoice,
    /// The choice is not open to this player now.
    Closed,
    /// The node is waiting for a choice.
    MustChoose,
}

impl Book {
    /// Opens a conversation, or `None` when the graph has nothing to say to
    /// this player now.
    pub fn open<F: Facts + ?Sized>(
        &self,
        graph: GraphId,
        memory: &mut Memory,
        facts: &F,
        game: &mut impl FnMut(&DialogueEffect),
    ) -> Option<NodeId> {
        let start = self
            .graph(graph)?
            .entries
            .iter()
            .filter(|entry| entry.gate.holds(graph, memory, facts))
            .find_map(|entry| self.settle(entry.node, memory, facts))?;
        memory.visit(graph);
        match self.enter(start, memory, facts, game) {
            Step::At(node) => Some(node),
            Step::End => None,
        }
    }

    /// What `at` offers this player, in display order.
    pub fn offered<'a, F: Facts + ?Sized>(
        &'a self,
        at: NodeId,
        memory: &'a Memory,
        facts: &'a F,
    ) -> impl Iterator<Item = Offer> + 'a {
        let (graph, range) = self.node(at).map_or((GraphId(0), 0..0), |node| {
            (node.graph, node.choices.clone())
        });
        range.enumerate().filter_map(move |(slot, at)| {
            let choice = &self.choices[at as usize];
            let id = ChoiceId(at);
            if choice.once && memory.taken(id) {
                return None;
            }
            let open = choice.gate.holds(graph, memory, facts);
            (open || choice.show_closed).then_some(Offer {
                slot: slot as u8,
                choice: id,
                open,
            })
        })
    }

    /// Takes the choice in `slot` at `at`.
    pub fn take<F: Facts + ?Sized>(
        &self,
        at: NodeId,
        slot: u8,
        memory: &mut Memory,
        facts: &F,
        game: &mut impl FnMut(&DialogueEffect),
    ) -> Result<Step, Refused> {
        let node = self.node(at).ok_or(Refused::NoNode)?;
        let id = self.slot(at, slot).ok_or(Refused::NoChoice)?;
        let choice = &self.choices[id.0 as usize];
        if (choice.once && memory.taken(id)) || !choice.gate.holds(node.graph, memory, facts) {
            return Err(Refused::Closed);
        }
        if choice.once {
            memory.take(id);
        }
        apply(node.graph, &choice.effects, memory, game);
        apply(node.graph, &node.on_exit, memory, game);
        Ok(self.arrive(choice.next, memory, facts, game))
    }

    /// Goes on from a node that is not waiting for a choice.
    pub fn go_on<F: Facts + ?Sized>(
        &self,
        at: NodeId,
        memory: &mut Memory,
        facts: &F,
        game: &mut impl FnMut(&DialogueEffect),
    ) -> Result<Step, Refused> {
        let node = self.node(at).ok_or(Refused::NoNode)?;
        if self.offered(at, memory, facts).any(|offer| offer.open) {
            return Err(Refused::MustChoose);
        }
        apply(node.graph, &node.on_exit, memory, game);
        if node.kind == Kind::End {
            return Ok(Step::End);
        }
        Ok(self.arrive(node.next, memory, facts, game))
    }

    fn arrive<F: Facts + ?Sized>(
        &self,
        next: Option<NodeId>,
        memory: &mut Memory,
        facts: &F,
        game: &mut impl FnMut(&DialogueEffect),
    ) -> Step {
        match next.and_then(|next| self.settle(next, memory, facts)) {
            Some(node) => self.enter(node, memory, facts, game),
            None => Step::End,
        }
    }

    /// `from`, or the first node written after it that is open.
    fn settle<F: Facts + ?Sized>(
        &self,
        from: NodeId,
        memory: &Memory,
        facts: &F,
    ) -> Option<NodeId> {
        let end = self.graph(self.node(from)?.graph)?.nodes.end;
        (from.0..end).map(NodeId).find(|&at| {
            let node = &self.nodes[at.0 as usize];
            !(node.once && memory.seen(at)) && node.gate.holds(node.graph, memory, facts)
        })
    }

    /// Arrives at `at`, and on through any goto. A goto loop ends the
    /// conversation rather than the server.
    fn enter<F: Facts + ?Sized>(
        &self,
        mut at: NodeId,
        memory: &mut Memory,
        facts: &F,
        game: &mut impl FnMut(&DialogueEffect),
    ) -> Step {
        for _ in 0..self.nodes.len() {
            let node = &self.nodes[at.0 as usize];
            if node.watched {
                memory.see(at);
            }
            apply(node.graph, &node.on_enter, memory, game);
            if node.kind != Kind::Goto {
                return Step::At(at);
            }
            apply(node.graph, &node.on_exit, memory, game);
            match node.next.and_then(|next| self.settle(next, memory, facts)) {
                Some(next) => at = next,
                None => return Step::End,
            }
        }
        Step::End
    }
}

fn apply(
    graph: GraphId,
    effects: &[Effect],
    memory: &mut Memory,
    game: &mut impl FnMut(&DialogueEffect),
) {
    for effect in effects {
        match effect {
            Effect::Flag(flag, on) => memory.set_flag(*flag, *on),
            Effect::Bump(counter, by) => memory.bump(graph, *counter, *by),
            Effect::Game(effect) => game(effect),
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::proto::{DialogueEntry, DialogueGraph, DialogueNode, DialogueNodeKind};

    // Small wire-format fixture shared by traversal and persistence tests.
    pub(crate) fn book() -> Book {
        use crate::{DialogueChoice, DialogueCondition, DialogueEffectKind, DialogueRegistry};
        use prost::Message;

        let choice = |id: &str, next: &str| DialogueChoice {
            id: id.into(),
            next_node_id: Some(next.into()),
            ..Default::default()
        };
        let paid = "marlow_toll_paid".to_string();
        let mut ask_toll = choice("ask_toll", "toll");
        ask_toll.condition = Some(DialogueCondition {
            blocked_flags: vec![paid.clone()],
            ..Default::default()
        });
        let mut mechs = choice("ask_mechs", "menu");
        mechs.condition = Some(DialogueCondition {
            required_flags: vec![paid.clone()],
            ..Default::default()
        });
        let mut crossing = choice("take_the_crossing", "menu");
        crossing.condition = Some(DialogueCondition {
            expression: Some("quest.friendslop-third-plank<=1".into()),
            ..Default::default()
        });
        crossing.effects.push(DialogueEffect {
            kind: DialogueEffectKind::StartQuest as i32,
            slug: Some("friendslop-third-plank".into()),
            ..Default::default()
        });
        let mut pay = choice("pay", "toll_paid");
        pay.effects.push(DialogueEffect {
            kind: DialogueEffectKind::SetFlag as i32,
            flag: Some(paid.clone()),
            ..Default::default()
        });
        let to_menu = |id| DialogueNode {
            next_node_id: Some("menu".into()),
            ..line(id, None)
        };
        let mut marlow = graph(vec![
            to_menu("greet"),
            to_menu("greet_again"),
            DialogueNode {
                kind: DialogueNodeKind::Choice as i32,
                choices: vec![
                    choice("ask_bridge", "menu"),
                    choice("ask_river", "menu"),
                    ask_toll,
                    mechs,
                    crossing,
                    choice("leave", "farewell"),
                ],
                ..line("menu", None)
            },
            DialogueNode {
                kind: DialogueNodeKind::Choice as i32,
                choices: vec![pay],
                ..line("toll", None)
            },
            to_menu("toll_paid"),
            DialogueNode {
                condition: Some(DialogueCondition {
                    blocked_flags: vec![paid],
                    ..Default::default()
                }),
                ..line("farewell", None)
            },
            line("farewell_paid", None),
        ]);
        marlow.r#ref = "marlow".into();
        marlow.entries.push(DialogueEntry {
            node_id: "greet_again".into(),
            priority: Some(1),
            condition: Some(DialogueCondition {
                expression: Some("seen:greet".into()),
                ..Default::default()
            }),
            ..Default::default()
        });
        let mut villager = graph(vec![line("greet", None)]);
        villager.r#ref = "villager".into();
        let registry = DialogueRegistry {
            graphs: vec![marlow, villager],
            ..Default::default()
        };
        Book::from_bytes(&registry.encode_to_vec()).unwrap()
    }

    #[test]
    fn invalid_links_and_duplicate_nodes_are_rejected() {
        let mut a = line("a", None);
        a.next_node_id = Some("missing".into());
        assert!(Book::compile([graph(vec![a])]).is_err());
        assert!(Book::compile([graph(vec![line("a", None), line("a", None)])]).is_err());
        assert!(Book::from_bytes(&[0x0a, 0x05, 0x01]).is_err());
    }

    fn at(book: &Book, step: Step) -> &str {
        match step {
            Step::At(node) => &book.node(node).unwrap().id,
            Step::End => "(end)",
        }
    }

    fn offered(book: &Book, node: NodeId, memory: &Memory) -> Vec<String> {
        book.offered(node, memory, &())
            .map(|offer| book.choice(offer.choice).unwrap().id.to_string())
            .collect()
    }

    fn slot(book: &Book, node: NodeId, memory: &Memory, id: &str) -> u8 {
        book.offered(node, memory, &())
            .find(|offer| &*book.choice(offer.choice).unwrap().id == id)
            .unwrap_or_else(|| panic!("{id} is not offered"))
            .slot
    }

    fn quiet(_: &DialogueEffect) {}

    #[test]
    fn both_fixture_conversations_compile() {
        assert!(book().graph_id("villager").is_some());
    }

    #[test]
    fn marlow_greets_a_stranger_then_a_regular() {
        let book = book();
        let marlow = book.graph_id("marlow").unwrap();
        let mut memory = Memory::default();
        let first = book.open(marlow, &mut memory, &(), &mut quiet).unwrap();
        assert_eq!(at(&book, Step::At(first)), "greet");
        let again = book.open(marlow, &mut memory, &(), &mut quiet).unwrap();
        assert_eq!(at(&book, Step::At(again)), "greet_again");
        assert_eq!(memory.visits(marlow), 2);
    }

    #[test]
    fn paying_marlow_opens_a_question_and_closes_another() {
        let book = book();
        let marlow = book.graph_id("marlow").unwrap();
        let mut memory = Memory::default();
        let greet = book.open(marlow, &mut memory, &(), &mut quiet).unwrap();
        let Step::At(menu) = book.go_on(greet, &mut memory, &(), &mut quiet).unwrap() else {
            panic!("the greeting goes on to the menu");
        };
        assert_eq!(
            offered(&book, menu, &memory),
            [
                "ask_bridge",
                "ask_river",
                "ask_toll",
                "take_the_crossing",
                "leave"
            ]
        );
        assert_eq!(
            book.go_on(menu, &mut memory, &(), &mut quiet),
            Err(Refused::MustChoose)
        );

        let toll = slot(&book, menu, &memory, "ask_toll");
        let Step::At(toll) = book.take(menu, toll, &mut memory, &(), &mut quiet).unwrap() else {
            panic!("asking about the toll goes somewhere");
        };
        let pay = slot(&book, toll, &memory, "pay");
        let paid = book.take(toll, pay, &mut memory, &(), &mut quiet).unwrap();
        assert_eq!(at(&book, paid), "toll_paid");
        assert!(memory.flag(book.flag("marlow_toll_paid").unwrap()));

        let Step::At(paid) = paid else { unreachable!() };
        let Step::At(menu) = book.go_on(paid, &mut memory, &(), &mut quiet).unwrap() else {
            panic!("back to the menu");
        };
        let now = offered(&book, menu, &memory);
        assert!(now.contains(&"ask_mechs".to_string()));
        assert!(!now.contains(&"ask_toll".to_string()));

        // `farewell` is closed to a payer, so the line said is the one written
        // after it.
        let leave = slot(&book, menu, &memory, "leave");
        let bye = book
            .take(menu, leave, &mut memory, &(), &mut quiet)
            .unwrap();
        assert_eq!(at(&book, bye), "farewell_paid");
        let Step::At(bye) = bye else { unreachable!() };
        assert_eq!(book.go_on(bye, &mut memory, &(), &mut quiet), Ok(Step::End));
    }

    #[test]
    fn a_quest_choice_reads_the_game_and_hands_it_the_quest() {
        struct Started;
        impl Facts for Started {
            fn quest(&self, quest: &str) -> i32 {
                if quest == "friendslop-third-plank" {
                    3
                } else {
                    0
                }
            }
        }
        let book = book();
        let marlow = book.graph_id("marlow").unwrap();
        let mut memory = Memory::default();
        let greet = book.open(marlow, &mut memory, &(), &mut quiet).unwrap();
        let Ok(Step::At(menu)) = book.go_on(greet, &mut memory, &(), &mut quiet) else {
            panic!("the greeting goes on");
        };

        let crossing = slot(&book, menu, &memory, "take_the_crossing");
        let mut given = Vec::new();
        book.take(
            menu,
            crossing,
            &mut memory,
            &(),
            &mut |effect: &DialogueEffect| {
                given.push(effect.slug.clone().unwrap_or_default());
            },
        )
        .unwrap();
        assert_eq!(given, ["friendslop-third-plank"]);

        assert!(
            book.offered(menu, &memory, &Started).all(|offer| &*book
                .choice(offer.choice)
                .unwrap()
                .id
                != "take_the_crossing"),
            "a quest already underway is not offered again"
        );
    }

    #[test]
    fn a_choice_from_a_client_is_held_to_what_was_offered() {
        let book = book();
        let marlow = book.graph_id("marlow").unwrap();
        let mut memory = Memory::default();
        let greet = book.open(marlow, &mut memory, &(), &mut quiet).unwrap();
        let Ok(Step::At(menu)) = book.go_on(greet, &mut memory, &(), &mut quiet) else {
            panic!("the greeting goes on");
        };
        let before = book.offered(menu, &memory, &()).count();
        // ask_mechs is written but hidden: its slot exists and is refused.
        let hidden = (0..=u8::MAX)
            .find(|&slot| {
                book.slot(menu, slot)
                    .is_some_and(|id| &*book.choice(id).unwrap().id == "ask_mechs")
            })
            .unwrap();
        assert_eq!(
            book.take(menu, hidden, &mut memory, &(), &mut quiet),
            Err(Refused::Closed)
        );
        assert_eq!(
            book.take(menu, 200, &mut memory, &(), &mut quiet),
            Err(Refused::NoChoice)
        );
        assert_eq!(book.offered(menu, &memory, &()).count(), before);
    }

    fn graph(nodes: Vec<DialogueNode>) -> DialogueGraph {
        DialogueGraph {
            r#ref: "test".into(),
            entries: vec![DialogueEntry {
                node_id: nodes[0].id.clone(),
                ..Default::default()
            }],
            nodes,
            ..Default::default()
        }
    }

    fn line(id: &str, expression: Option<&str>) -> DialogueNode {
        DialogueNode {
            id: id.into(),
            kind: DialogueNodeKind::Line as i32,
            condition: expression.map(|said| crate::proto::DialogueCondition {
                expression: Some(said.into()),
                ..Default::default()
            }),
            ..Default::default()
        }
    }

    #[test]
    fn an_expression_this_cannot_read_fails_the_compile() {
        for bad in [
            "seen:nowhere",
            "respect~2",
            "!respect>=2",
            ">=2",
            "respect>=lots",
        ] {
            assert!(
                Book::compile([graph(vec![line("a", Some(bad))])]).is_err(),
                "{bad} compiled"
            );
        }
        assert!(
            Book::compile([graph(vec![line(
                "a",
                Some("seen:a && respect>=2 && quest.x<=1")
            )])])
            .is_ok()
        );
    }

    #[test]
    fn a_goto_loop_ends_the_conversation() {
        let mut a = line("a", None);
        a.kind = DialogueNodeKind::Goto as i32;
        a.next_node_id = Some("b".into());
        let mut b = line("b", None);
        b.kind = DialogueNodeKind::Goto as i32;
        b.next_node_id = Some("a".into());
        let book = Book::compile([graph(vec![a, b])]).unwrap();
        assert_eq!(
            book.open(GraphId(0), &mut Memory::default(), &(), &mut quiet),
            None
        );
    }

    #[test]
    fn only_what_is_asked_after_is_remembered() {
        let book = book();
        let marlow = book.graph_id("marlow").unwrap();
        let mut memory = Memory::default();
        let greet = book.open(marlow, &mut memory, &(), &mut quiet).unwrap();
        book.go_on(greet, &mut memory, &(), &mut quiet).unwrap();
        let menu = book.graph(marlow).unwrap().nodes.start
            + book.nodes[book.graph(marlow).unwrap().nodes.clone().start as usize..]
                .iter()
                .position(|node| &*node.id == "menu")
                .unwrap() as u32;
        assert!(memory.seen(greet), "seen:greet is asked, so greet is kept");
        assert!(!memory.seen(NodeId(menu)), "nothing asks after menu");
    }
}
