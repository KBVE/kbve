//! The conversations as a story reads them: the shared walk
//! (`bevy_kbve_dialogue`), and beside it what the walk does not carry -- how
//! each node is staged, who speaks, and the line in the player's language.

use std::collections::HashMap;

use bevy::prelude::*;
use bevy_kbve_dialogue::{Book, GraphId, NodeId};
use kbve_i18n::Catalog;
use kbve_proto::kbve::dialogue::v1::{DialoguePresentation, StageCue};
use kbve_proto::kbve::r#type::v1::Ulid;
use kbve_registry::translations;

/// The npcdb row the player is, on stage.
pub const PLAYER: &str = "rentearth-technician";

/// Someone who can be on stage: an npcdb row, whose ref is also the name its
/// sprites are kept under.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Member {
    pub name: String,
    /// The first conversation the row names.
    pub graph: Option<GraphId>,
}

/// Someone, and a face of theirs.
pub type Shown = (String, String);

#[derive(Default)]
struct Staging {
    opening: Option<DialoguePresentation>,
    entries: HashMap<Box<str>, DialoguePresentation>,
    nodes: HashMap<Box<str>, DialoguePresentation>,
}

#[derive(Resource)]
pub struct Script {
    pub book: Book,
    staging: HashMap<GraphId, Staging>,
    refs: HashMap<u128, String>,
    members: HashMap<String, Member>,
    /// Where each node can lead, and where each conversation can begin.
    leads: Vec<Vec<NodeId>>,
    begins: HashMap<GraphId, Vec<NodeId>>,
    words: Option<Catalog>,
}

fn number(id: &Ulid) -> Option<u128> {
    <[u8; 16]>::try_from(id.value.as_slice())
        .ok()
        .map(u128::from_be_bytes)
}

impl Script {
    /// The baked conversations, with lines in `locale` where it has them.
    pub fn baked(locale: &str) -> Self {
        let mut script = Self::english();
        script.speak(locale);
        script
    }

    fn english() -> Self {
        let registry = crate::base::rows::dialogues();
        let npcs = crate::base::rows::npcs();
        let mut staged = Vec::new();
        let mut lead: HashMap<(String, String), Vec<String>> = HashMap::new();
        let mut begin: HashMap<String, Vec<String>> = HashMap::new();
        for graph in &registry.graphs {
            let of = |p: &Option<DialoguePresentation>| p.clone();
            for node in &graph.nodes {
                let chosen = node.choices.iter().filter_map(|c| c.next_node_id.clone());
                let next = node.next_node_id.iter().cloned().chain(chosen);
                lead.insert((graph.r#ref.clone(), node.id.clone()), next.collect());
            }
            let entries = graph.entries.iter().map(|e| e.node_id.clone());
            begin.insert(graph.r#ref.clone(), entries.collect());
            staged.push((
                graph.r#ref.clone(),
                Staging {
                    opening: of(&graph.opening),
                    entries: graph
                        .entries
                        .iter()
                        .filter_map(|e| Some((e.node_id.as_str().into(), of(&e.presentation)?)))
                        .collect(),
                    nodes: graph
                        .nodes
                        .iter()
                        .filter_map(|n| Some((n.id.as_str().into(), of(&n.presentation)?)))
                        .collect(),
                },
            ));
        }
        let book = Book::compile(registry.graphs.clone()).expect("the baked conversations compile");
        let mut ids: HashMap<(GraphId, &str), NodeId> = HashMap::new();
        let nodes = || (0..).map(NodeId).map_while(|at| Some((at, book.node(at)?)));
        for (at, node) in nodes() {
            ids.insert((node.graph, &node.id), at);
        }
        let of = |graph: GraphId, names: Option<&Vec<String>>| -> Vec<NodeId> {
            let names = names.into_iter().flatten();
            names
                .filter_map(|name| ids.get(&(graph, name.as_str())).copied())
                .collect()
        };
        let leads = nodes()
            .map(|(_, node)| {
                let graph = &book.graph(node.graph).expect("a node's own graph").r#ref;
                of(
                    node.graph,
                    lead.get(&(graph.to_string(), node.id.to_string())),
                )
            })
            .collect();
        let begins = begin
            .iter()
            .filter_map(|(graph, names)| {
                let id = book.graph_id(graph)?;
                Some((id, of(id, Some(names))))
            })
            .collect();
        let staging = staged
            .into_iter()
            .filter_map(|(slug, staging)| Some((book.graph_id(&slug)?, staging)))
            .collect();
        let mut refs = HashMap::new();
        let mut members = HashMap::new();
        for npc in &npcs.npcs {
            if let Some(id) = npc.id.as_ref().and_then(number) {
                refs.insert(id, npc.r#ref.clone());
            }
            members.insert(
                npc.r#ref.clone(),
                Member {
                    name: npc.name.clone(),
                    graph: npc
                        .dialogue_graph_refs
                        .first()
                        .and_then(|graph| book.graph_id(graph)),
                },
            );
        }
        Self {
            book,
            staging,
            refs,
            members,
            leads,
            begins,
            words: None,
        }
    }

    /// Its lines in `locale` from now on, where it has them.
    pub fn speak(&mut self, locale: &str) {
        self.words = translations::BAKED
            .iter()
            .find(|(code, _)| *code == locale)
            .map(|(_, json)| Catalog::from_json(json).expect("a baked catalog reads"));
    }

    fn said<'a>(&'a self, key: &str, english: &'a str) -> &'a str {
        self.words
            .as_ref()
            .and_then(|words| words.get(key))
            .unwrap_or(english)
    }

    fn graph_ref(&self, node: NodeId) -> Option<&str> {
        let graph = self.book.node(node)?.graph;
        Some(&self.book.graph(graph)?.r#ref)
    }

    /// The `at`th line of a node, in the player's language.
    pub fn text(&self, node: NodeId, at: usize) -> Option<&str> {
        let english = self.book.node(node)?.texts.get(at)?;
        let id = &self.book.node(node)?.id;
        let key = translations::node_text(self.graph_ref(node)?, id, at);
        Some(self.said(&key, english))
    }

    pub fn label(&self, choice: bevy_kbve_dialogue::ChoiceId) -> Option<&str> {
        let choice = self.book.choice(choice)?;
        let node = &self.book.node(choice.node)?.id;
        let key = translations::choice_label(self.graph_ref(choice.node)?, node, &choice.id);
        Some(self.said(&key, &choice.label))
    }

    /// The npcdb ref of whoever speaks at `node`.
    pub fn speaker(&self, node: NodeId) -> Option<&str> {
        let at = self.book.node(node)?;
        let id = at
            .speaker
            .or_else(|| self.book.graph(at.graph).and_then(|g| g.speaker))?;
        self.refs.get(&id).map(String::as_str)
    }

    pub fn name(&self, who: &str) -> Option<&str> {
        let member = self.members.get(who)?;
        let key = translations::key("npcdb", who, "name");
        Some(self.said(&key, &member.name))
    }

    pub fn member(&self, who: &str) -> Option<&Member> {
        self.members.get(who)
    }

    /// Whom a cue is about.
    pub fn actor<'a>(&'a self, cue: &StageCue) -> Option<&'a str> {
        if cue.is_player() {
            return Some(PLAYER);
        }
        self.refs
            .get(&number(cue.actor_ref.as_ref()?)?)
            .map(String::as_str)
    }

    /// How a node is staged.
    pub fn presentation(&self, node: NodeId) -> Option<&DialoguePresentation> {
        let at = self.book.node(node)?;
        self.staging.get(&at.graph)?.nodes.get(&at.id)
    }

    /// What is staged before a conversation's first node: the graph's
    /// opening, then the way in's.
    pub fn opening(&self, first: NodeId) -> impl Iterator<Item = &DialoguePresentation> {
        let at = self.book.node(first);
        let staging = at.and_then(|at| self.staging.get(&at.graph));
        staging
            .and_then(|s| s.opening.as_ref())
            .into_iter()
            .chain(staging.and_then(|s| s.entries.get(&at?.id)))
    }

    /// Every staging a graph has, for what it needs loaded.
    pub fn stagings(&self, graph: GraphId) -> impl Iterator<Item = &DialoguePresentation> {
        self.staging.get(&graph).into_iter().flat_map(|s| {
            s.opening
                .iter()
                .chain(s.entries.values())
                .chain(s.nodes.values())
        })
    }

    /// Every face someone shows in a graph: each cue's, and each speaker's.
    pub fn faces(&self, graph: GraphId) -> Vec<(String, String)> {
        let mut faces = Vec::new();
        let Some(staging) = self.staging.get(&graph) else {
            return faces;
        };
        for shown in self.stagings(graph) {
            for cue in &shown.stage {
                if let (Some(who), Some(face)) = (self.actor(cue), &cue.expression) {
                    faces.push((who.to_string(), face.clone()));
                }
            }
        }
        for at in (0..).map(NodeId) {
            let Some(node) = self.book.node(at) else {
                break;
            };
            let face = staging
                .nodes
                .get(&node.id)
                .filter(|_| node.graph == graph)
                .and_then(|shown| shown.expression.clone());
            if let (Some(face), Some(who)) = (face, self.speaker(at)) {
                faces.push((who.to_string(), face));
            }
        }
        faces
    }

    /// What a staging and whoever speaks under it show.
    fn shown(&self, staging: &DialoguePresentation, speaker: Option<&str>) -> Vec<Shown> {
        let cued = staging.stage.iter().filter_map(|cue| {
            let face = cue.expression.as_deref().unwrap_or("neutral");
            Some((self.actor(cue)?.to_string(), face.to_string()))
        });
        let said = speaker.zip(staging.expression.as_deref());
        cued.chain(said.map(|(who, face)| (who.to_string(), face.to_string())))
            .collect()
    }

    fn reach(&self, from: &[NodeId], lines: u32, ahead: &mut Vec<(u32, Shown)>) {
        let mut seen: Vec<NodeId> = from.to_vec();
        let mut now = from.to_vec();
        for off in 0..=lines {
            for at in &now {
                if let Some(staging) = self.presentation(*at) {
                    let shown = self.shown(staging, self.speaker(*at));
                    ahead.extend(shown.into_iter().map(|shown| (off, shown)));
                }
            }
            let next = now.iter().filter_map(|at| self.leads.get(at.0 as usize));
            let mut next: Vec<NodeId> = next.flatten().copied().collect();
            next.retain(|at| !seen.contains(at));
            next.sort();
            next.dedup();
            seen.extend(&next);
            now = next;
        }
    }

    /// Every face that can be up within so many lines of a node, whatever is
    /// picked, with how many lines off it is.
    pub fn ahead(&self, from: NodeId, lines: u32) -> Vec<(u32, Shown)> {
        let mut ahead = Vec::new();
        self.reach(&[from], lines, &mut ahead);
        ahead
    }

    /// The same of a conversation yet to be opened.
    pub fn ahead_of(&self, graph: GraphId, lines: u32) -> Vec<(u32, Shown)> {
        let mut ahead = Vec::new();
        let from = self.begins.get(&graph).cloned().unwrap_or_default();
        for staging in from.iter().flat_map(|at| self.opening(*at)) {
            let shown = self.shown(staging, None);
            ahead.extend(shown.into_iter().map(|shown| (0, shown)));
        }
        self.reach(&from, lines, &mut ahead);
        ahead
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy_kbve_dialogue::{Memory, Step};

    fn quiet(_: &bevy_kbve_dialogue::DialogueEffect) {}

    #[test]
    fn lucky_s_row_names_her_lines_and_zero_hour_opens() {
        let script = Script::baked("en");
        let lines = script.member("rentearth-lucky").unwrap().graph.unwrap();
        assert!(script.book.node_named(lines, "greet").is_some());
        let graph = script.book.graph_id("zero-hour").unwrap();
        let first = script
            .book
            .open(graph, &mut Memory::default(), &(), &mut quiet)
            .unwrap();
        assert_eq!(&*script.book.node(first).unwrap().id, "cold_open");
        assert!(script.presentation(first).is_some());
    }

    #[test]
    fn a_call_once_made_is_remembered_by_the_next_visit() {
        let script = Script::baked("en");
        let graph = script.book.graph_id("zero-hour").unwrap();
        let mut memory = Memory::default();
        let mut at = script.book.open(graph, &mut memory, &(), &mut quiet);
        let mut said = 0;
        while let Some(node) = at {
            said += 1;
            assert!(said < 40, "the scene ends");
            let offers = script.book.offered(node, &memory, &()).next();
            let step = match offers {
                Some(offer) => script
                    .book
                    .take(node, offer.slot, &mut memory, &(), &mut quiet),
                None => script.book.go_on(node, &mut memory, &(), &mut quiet),
            };
            at = match step.unwrap() {
                Step::At(next) => Some(next),
                Step::End => None,
            };
        }
        let again = script
            .book
            .open(graph, &mut memory, &(), &mut quiet)
            .unwrap();
        assert_eq!(&*script.book.node(again).unwrap().id, "again");
        assert_eq!(script.opening(again).count(), 1);
    }

    #[test]
    fn a_line_is_said_in_the_locale_and_in_english_where_it_has_none() {
        let english = Script::baked("en");
        let spanish = Script::baked("es");
        let hindi = Script::baked("xx");
        let graph = english.book.graph_id("zero-hour").unwrap();
        let first = english
            .book
            .open(graph, &mut Memory::default(), &(), &mut quiet)
            .unwrap();
        let line = |script: &Script| script.text(first, 0).unwrap().to_string();
        assert_ne!(line(&english), line(&spanish));
        assert_eq!(line(&english), line(&hindi));
    }

    #[test]
    fn everyone_cued_is_a_row_there_is() {
        let script = Script::baked("en");
        for at in 0..script.book.len() as u16 {
            for staging in script.stagings(GraphId(at)) {
                for cue in &staging.stage {
                    let who = script.actor(cue).expect("a cue names an npcdb row");
                    assert!(script.name(who).is_some(), "{who} has a name");
                }
            }
        }
    }

    #[test]
    fn a_scene_is_read_ahead_down_every_branch_and_no_further_than_asked() {
        let script = Script::baked("en");
        let graph = script.book.graph_id("zero-hour").unwrap();
        let far = |ahead: &[(u32, Shown)], who: &str, face: &str| {
            let of = |(_, (w, f)): &&(u32, Shown)| w == who && f == face;
            ahead.iter().filter(of).map(|(off, _)| *off).min()
        };
        let lucky = "rentearth-lucky";
        let start = script.ahead_of(graph, 2);
        assert_eq!(far(&start, lucky, "smirk"), Some(0), "the other way in");
        assert_eq!(far(&start, lucky, "worried"), Some(1));
        assert_eq!(far(&start, PLAYER, "confused"), Some(2));
        assert_eq!(far(&start, lucky, "shocked"), None, "further off");
        let id = |name: &str| {
            let mut all = (0..).map(NodeId);
            all.find(|at| &*script.book.node(*at).unwrap().id == name)
                .unwrap()
        };
        let choice = script.ahead(id("call_it"), 1);
        for (who, face) in [
            (PLAYER, "furious"),
            (PLAYER, "thinking"),
            (lucky, "embarrassed"),
        ] {
            assert_eq!(far(&choice, who, face), Some(1), "{who} {face}");
        }
        // A conversation that comes back on itself is gone round once.
        assert!(script.ahead(id("scared"), 50).len() < 40);
    }

    /// A face not drawn falls back to a still one, and nothing would say so.
    #[test]
    fn every_face_a_scene_shows_is_one_drawn_of_whoever_shows_it() {
        let script = Script::baked("en");
        let sheets = super::super::panel::Sheets::read();
        for at in 0..script.book.len() as u16 {
            for (who, face) in script.faces(GraphId(at)) {
                assert!(sheets.drawn(&who, &face), "{who} has no {face} drawn");
            }
        }
    }

    /// The shocks of a scene are sprung into, and nothing would say one is not.
    #[test]
    fn every_shock_a_scene_shows_is_drawn_being_sprung_into() {
        const SHOCKS: [&str; 5] = ["shocked", "surprised", "scared", "furious", "laugh"];
        let script = Script::baked("en");
        let sheets = super::super::panel::Sheets::read();
        for at in 0..script.book.len() as u16 {
            for (who, face) in script.faces(GraphId(at)) {
                let drawn = !SHOCKS.contains(&&*face) || sheets.acted(&who, &face);
                assert!(drawn, "{who} is not acted into {face}: see acting.json");
            }
        }
    }

    /// What is drawn is drawn from the presets, whatever set was put there.
    #[test]
    fn everyone_drawn_is_drawn_with_every_preset() {
        let presets: HashMap<String, serde_json::Value> =
            serde_json::from_str(include_str!("../../../../bake/expressions.json")).unwrap();
        for who in [PLAYER, "rentearth-lucky"] {
            let sheets = super::super::panel::Sheets::read();
            // A shape is laid over a face, and is none itself.
            let shape = |name: &str| name == "blink" || name.starts_with("talk_");
            for face in presets.keys().filter(|name| !shape(name)) {
                assert!(sheets.drawn(who, face), "{who} has no {face} drawn");
            }
        }
    }
}
