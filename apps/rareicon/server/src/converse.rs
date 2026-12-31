//! Conversations: somebody spoken to opens their graph for the one player who
//! spoke, and the player answers it from a panel only they see.
//!
//! A creature's graph is the first of its row's `dialogue_graph_refs`, else
//! the one with its row's ref; one without falls back to `villager`. Where each player is in a conversation sits on their
//! link, so a speaker can be in as many conversations as there are players
//! around them, and walking off ends a player's own. What it has left behind
//! is kept by their number.

use std::sync::Arc;

use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy_kbve_dialogue::{
    Book, DialogueEffect, DialogueEffectKind, Facts, GraphId, Memory, NodeId, Step,
};
use lightyear::prelude::*;
use mmorpg_net::dim2::{Companion, Deed, Driven, Heard, Position, REACH_SLACK, Reply};
use mmorpg_net::{GameChannel, PlayerId};

use crate::quests::{Journals, Offered};
use crate::session::Claim;
use rareicon_world::sheet::NpcId;

/// The graph a creature with none of its own is given.
const FALLBACK: &str = "villager";

/// How far past talking reach a player can drift before the conversation is
/// over, as a multiple of it: a step back to let somebody pass is not leaving.
const WALKED_OFF: f32 = 2.5;

/// Somebody answering a player who spoke to them.
#[derive(Message, Clone, Debug)]
pub struct Addressed {
    pub link: Entity,
    /// Who was spoken to.
    pub body: Entity,
    pub npc: NpcId,
    pub name: &'static str,
    /// The graph they answer from, where it is not their row's.
    pub graph: Option<&'static str>,
    /// What the blanks in their lines read as.
    pub words: Vec<(&'static str, String)>,
}

#[derive(Resource)]
pub(crate) struct Lines {
    pub(crate) book: Arc<Book>,
    by_npc: HashMap<NpcId, GraphId>,
    fallback: Option<GraphId>,
}

impl Lines {
    fn baked() -> Lines {
        let book =
            Book::from_bytes(kbve_registry::DIALOGUEDB).expect("the baked conversations compile");
        let by_npc = (0..book.len())
            .filter_map(|at| {
                let id = GraphId(u16::try_from(at).ok()?);
                Some((NpcId::of(&book.graph(id)?.r#ref), id))
            })
            .collect();
        Lines {
            fallback: book.graph_id(FALLBACK),
            book: Arc::new(book),
            by_npc,
        }
    }

    fn of(&self, npc: NpcId, graph: Option<&str>) -> Option<GraphId> {
        graph
            .or(npc.graph())
            .and_then(|graph| self.book.graph_id(graph))
            .or_else(|| self.by_npc.get(&npc).copied())
            .or(self.fallback)
    }
}

/// What each player's conversations have left behind, by their number.
#[derive(Resource, Default)]
pub(crate) struct Memories(pub(crate) HashMap<u64, Memory>);

/// On a link: the conversation it is in.
#[derive(Component, Debug)]
struct Conversing {
    at: NodeId,
    with: Entity,
}

pub struct ConversePlugin;

impl Plugin for ConversePlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(Lines::baked())
            .init_resource::<Memories>()
            .add_observer(forget)
            .add_message::<Addressed>()
            .add_systems(Update, (open, hear_replies).chain())
            .add_systems(
                FixedUpdate,
                walk_off.run_if(any_with_component::<Conversing>),
            );
    }
}

/// A keyless player's number is their connection's, and may be another
/// person's later.
fn forget(
    left: On<Remove<PlayerId>>,
    keyless: Query<&PlayerId, (Without<Claim>, Without<Companion>)>,
    mut memories: ResMut<Memories>,
) {
    if let Ok(id) = keyless.get(left.entity) {
        memories.0.remove(&id.0);
    }
}

/// What an item given in a conversation does. Nothing yet owns those on this
/// server, so they are said rather than dropped silently.
fn unowned(effect: &DialogueEffect) {
    debug!("converse: an effect nothing applies yet: {effect:?}");
}

/// What a conversation asks of the quests of the player it is with.
struct Asked<'a> {
    journals: Option<&'a Journals>,
    player: Option<u64>,
}

impl Facts for Asked<'_> {
    fn quest(&self, quest: &str) -> i32 {
        match (self.journals, self.player) {
            (Some(journals), Some(player)) => journals.state(player, quest),
            _ => 0,
        }
    }
}

/// The quests a step started, kept to be offered once it is taken.
fn effects(offered: &mut Vec<String>) -> impl FnMut(&DialogueEffect) + '_ {
    move |effect: &DialogueEffect| match (DialogueEffectKind::try_from(effect.kind), &effect.slug) {
        (Ok(DialogueEffectKind::StartQuest), Some(slug)) => offered.push(slug.clone()),
        _ => unowned(effect),
    }
}

type Players<'w, 's> =
    Query<'w, 's, (&'static PlayerId, &'static ControlledBy), Without<Companion>>;

fn player_on(players: &Players, link: Entity) -> Option<u64> {
    players
        .iter()
        .find(|(_, by)| by.owner == link)
        .map(|(id, _)| id.0)
}

/// Each quest in `offered` offered to the player on `link`.
fn offer(offers: &mut Option<ResMut<Messages<Offered>>>, link: Entity, offered: Vec<String>) {
    let Some(offers) = offers.as_deref_mut() else {
        return;
    };
    for quest in offered {
        offers.write(Offered { link, quest });
    }
}

fn tell(book: &Book, at: Option<NodeId>, memory: &Memory, facts: &impl Facts) -> Heard {
    Heard {
        node: at.map(|node| node.0),
        offers: at
            .map(|node| {
                book.offered(node, memory, facts)
                    .map(|offer| (offer.slot, offer.open))
                    .collect()
            })
            .unwrap_or_default(),
        who: None,
        words: Vec::new(),
    }
}

#[allow(clippy::too_many_arguments)]
fn open(
    mut commands: Commands,
    lines: Res<Lines>,
    mut addressed: MessageReader<Addressed>,
    mut memories: ResMut<Memories>,
    mut senders: Query<&mut MessageSender<Heard>>,
    journals: Option<Res<Journals>>,
    players: Players,
    mut offers: Option<ResMut<Messages<Offered>>>,
    mut did: crate::quests::Tell,
) {
    for asked in addressed.read() {
        if let Some(slug) = asked.npc.slug_if_known() {
            let talked = rareicon_world::quests::Deed::Talked(slug.to_string());
            crate::quests::tell(&mut did, asked.link, talked);
        }
        let Some(graph) = lines.of(asked.npc, asked.graph) else {
            continue;
        };
        let player = player_on(&players, asked.link);
        let facts = Asked {
            journals: journals.as_deref(),
            player,
        };
        let mut fresh = Memory::default();
        let memory = match player {
            Some(player) => memories.0.entry(player).or_default(),
            None => &mut fresh,
        };
        let mut offered = Vec::new();
        let at = lines
            .book
            .open(graph, memory, &facts, &mut effects(&mut offered));
        offer(&mut offers, asked.link, offered);
        let mut heard = tell(&lines.book, at, memory, &facts);
        heard.who = Some(asked.name.to_string());
        heard.words = asked
            .words
            .iter()
            .map(|(blank, said)| (blank.to_string(), said.clone()))
            .collect();
        let Some(at) = at else {
            continue;
        };
        commands.entity(asked.link).insert(Conversing {
            at,
            with: asked.body,
        });
        if let Ok(mut sender) = senders.get_mut(asked.link) {
            sender.send::<GameChannel>(heard);
        }
    }
}

type Links<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static mut MessageReceiver<Reply>,
        &'static mut MessageSender<Heard>,
        Option<&'static mut Conversing>,
    ),
>;

fn hear_replies(
    mut commands: Commands,
    lines: Res<Lines>,
    mut links: Links,
    journals: Option<Res<Journals>>,
    players: Players,
    mut offers: Option<ResMut<Messages<Offered>>>,
    mut memories: ResMut<Memories>,
) {
    for (link, mut replies, mut sender, mut conversing) in &mut links {
        let player = player_on(&players, link);
        let facts = Asked {
            journals: journals.as_deref(),
            player,
        };
        for reply in replies.receive() {
            let memory = player.and_then(|player| memories.0.get_mut(&player));
            let (Some(talk), Some(memory)) = (conversing.as_deref_mut(), memory) else {
                debug!("converse: a reply with no conversation: {reply:?}");
                continue;
            };
            let book = &lines.book;
            let mut offered = Vec::new();
            let step = match reply {
                Reply::Leave => Ok(Step::End),
                Reply::Take(slot) => {
                    book.take(talk.at, slot, memory, &facts, &mut effects(&mut offered))
                }
                Reply::GoOn => book.go_on(talk.at, memory, &facts, &mut effects(&mut offered)),
            };
            offer(&mut offers, link, offered);
            let at = match step {
                Ok(Step::At(next)) => Some(next),
                Ok(Step::End) => None,
                Err(refused) => {
                    // Told where it stands again, so a client that raced the
                    // server settles back onto what is true.
                    debug!("converse: refused {reply:?}: {refused:?}");
                    Some(talk.at)
                }
            };
            sender.send::<GameChannel>(tell(book, at, memory, &facts));
            match at {
                Some(next) => talk.at = next,
                None => {
                    commands.entity(link).remove::<Conversing>();
                    break;
                }
            }
        }
    }
}

fn walk_off(
    mut commands: Commands,
    talking: Query<(Entity, &Conversing)>,
    bodies: Query<(&ControlledBy, &Position), With<Driven>>,
    spots: Query<&Position>,
    mut senders: Query<&mut MessageSender<Heard>>,
) {
    let reach = (Deed::Talk.reach() + REACH_SLACK) * WALKED_OFF;
    let standing: HashMap<Entity, Vec2> = bodies
        .iter()
        .map(|(owner, at)| (owner.owner, at.0))
        .collect();
    for (link, talk) in &talking {
        let near = match (standing.get(&link), spots.get(talk.with)) {
            (Some(player), Ok(them)) => player.distance(them.0) <= reach,
            _ => false,
        };
        if near {
            continue;
        }
        commands.entity(link).remove::<Conversing>();
        if let Ok(mut sender) = senders.get_mut(link) {
            sender.send::<GameChannel>(Heard {
                node: None,
                offers: Vec::new(),
                who: None,
                words: Vec::new(),
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_creature_with_no_graph_of_its_own_gets_the_villagers() {
        let lines = Lines::baked();
        let villager = lines.of(NpcId::of("villager"), None).unwrap();
        assert_eq!(lines.of(NpcId::of("goblin"), None), Some(villager));
        let marlow = lines.of(NpcId::of("marlow-fordham"), None).unwrap();
        assert_ne!(marlow, villager, "a row with its own graph keeps it");
        let baker = lines.of(NpcId::of("baker"), None).unwrap();
        assert_ne!(baker, villager, "a trade talks about its trade");
    }

    #[test]
    fn a_tower_keeper_talks_about_the_berths_not_the_engines() {
        let lines = Lines::baked();
        let hand = NpcId::of("goblin-engineer");
        let aboard = lines.of(hand, None).unwrap();
        let keeper = lines.of(hand, Some(rareicon_world::crew::KEEPER)).unwrap();
        assert_ne!(aboard, lines.fallback.unwrap(), "the crew has its own");
        assert_ne!(aboard, keeper);
    }

    #[test]
    fn paying_marlow_sets_the_flag_his_quest_waits_on() {
        let lines = Lines::baked();
        let book = &lines.book;
        let marlow = lines.of(NpcId::of("marlow-fordham"), None).unwrap();
        let mut memory = Memory::default();
        let greet = book.open(marlow, &mut memory, &(), &mut unowned).unwrap();
        let Ok(Step::At(menu)) = book.go_on(greet, &mut memory, &(), &mut unowned) else {
            panic!("the greeting goes on to the menu");
        };
        let choice = |at: NodeId, memory: &Memory, id: &str| {
            book.offered(at, memory, &())
                .find(|offer| &*book.choice(offer.choice).unwrap().id == id)
                .map(|offer| offer.slot)
                .unwrap_or_else(|| panic!("{id} is offered"))
        };
        let ask = choice(menu, &memory, "ask_toll");
        let Ok(Step::At(toll)) = book.take(menu, ask, &mut memory, &(), &mut unowned) else {
            panic!("asking goes to the toll");
        };
        let paid = book.flag("marlow_toll_paid").unwrap();
        assert!(!memory.flag(paid));
        let pay = choice(toll, &memory, "pay");
        book.take(toll, pay, &mut memory, &(), &mut unowned)
            .unwrap();
        assert!(memory.flag(paid));
    }

    /// Opens `npc`'s own graph and takes each choice in `ids` from its menu,
    /// back at the menu after each; the quests the walk started.
    fn walk(lines: &Lines, npc: &str, memory: &mut Memory, ids: &[&str]) -> Vec<String> {
        let book = &lines.book;
        let graph = lines.of(NpcId::of(npc), None).unwrap();
        assert_ne!(Some(graph), lines.fallback, "{npc} has a graph of its own");
        let mut started = Vec::new();
        let greet = book
            .open(graph, memory, &(), &mut effects(&mut started))
            .unwrap();
        let Ok(Step::At(mut menu)) = book.go_on(greet, memory, &(), &mut effects(&mut started))
        else {
            panic!("{npc}'s greeting goes on to the menu");
        };
        for id in ids {
            let slot = book
                .offered(menu, memory, &())
                .find(|offer| &*book.choice(offer.choice).unwrap().id == *id)
                .map(|offer| offer.slot)
                .unwrap_or_else(|| panic!("{npc} offers {id}"));
            let Ok(Step::At(line)) = book.take(menu, slot, memory, &(), &mut effects(&mut started))
            else {
                panic!("{id} goes to a line");
            };
            let Ok(Step::At(back)) = book.go_on(line, memory, &(), &mut effects(&mut started))
            else {
                panic!("{id} comes back to the menu");
            };
            menu = back;
        }
        started
    }

    #[test]
    fn the_crossings_errands_start_with_one_villager_and_end_with_another() {
        let lines = Lines::baked();
        let flag = |name: &str| lines.book.flag(name).unwrap();
        let mut memory = Memory::default();
        let wren = walk(
            &lines,
            "wren-reedley",
            &mut memory,
            &["ask_doing", "carry_word"],
        );
        assert_eq!(wren, ["friendslop-bitterroot"]);
        walk(&lines, "maren-ashwell", &mut memory, &["tell_bitterroot"]);
        assert!(memory.flag(flag("cleric_taught_the_dressing")));
        memory.set_flag(flag("marlow_toll_paid"), true);
        let tam = walk(
            &lines,
            "tam-holloway",
            &mut memory,
            &["tell_mechs", "ask_mechs_again", "take_the_guess"],
        );
        assert_eq!(tam, ["friendslop-mech-watch"]);
        walk(&lines, "ambrose-coldridge", &mut memory, &["tell_boy"]);
        assert!(memory.flag(flag("mage_weighed_the_guess")));
    }

    #[test]
    fn speaking_to_somebody_counts_toward_a_players_quests() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, ConversePlugin))
            .add_message::<crate::quests::Did>();
        let link = app.world_mut().spawn_empty().id();
        let body = app.world_mut().spawn_empty().id();
        app.world_mut().write_message(Addressed {
            link,
            body,
            npc: NpcId::of("marlow-fordham"),
            name: "Marlow Fordham",
            graph: None,
            words: Vec::new(),
        });
        app.update();
        let did: Vec<_> = app
            .world_mut()
            .resource_mut::<Messages<crate::quests::Did>>()
            .drain()
            .map(|did| (did.link, did.deed))
            .collect();
        assert_eq!(
            did,
            [(
                link,
                rareicon_world::quests::Deed::Talked("marlow-fordham".into())
            )]
        );
    }

    #[test]
    fn every_line_the_villagers_open_on_offers_a_way_out() {
        let lines = Lines::baked();
        let graph = lines.fallback.unwrap();
        let mut memory = Memory::default();
        let book = &lines.book;
        let greet = book.open(graph, &mut memory, &(), &mut unowned).unwrap();
        let Ok(Step::At(menu)) = book.go_on(greet, &mut memory, &(), &mut unowned) else {
            panic!("the greeting goes on to the menu");
        };
        let heard = tell(book, Some(menu), &memory, &());
        assert!(heard.offers.len() >= 4, "town, work, news, and away");
        assert!(heard.offers.iter().all(|(_, open)| *open));
    }
}
