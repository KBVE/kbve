//! What a dummy decides to do, given what it can see.
//!
//! No ECS and no physics: a [`DummyView`] goes in and a list of [`NpcAction`]
//! comes out. That is the whole of the contract, and it is what lets the same
//! decision run on the client for a prediction and on the server for the
//! authoritative answer -- two implementations of "when does a dummy swing"
//! would eventually disagree, and the disagreement would look like a body
//! rubber-banding rather than like a rule.
//!
//! `bevy_behavior` supplies the tree; it knows nothing about this game, so the
//! observation type, the action type and the leaves live here.

use bevy::math::Vec3;
use bevy_behavior::{
    Aware, BehaviorContext, BehaviorNode, EntitySnapshot, Healthed, NodeStatus, Positioned,
    Selector, Sequence, TickCooldown, Ticked,
};

use crate::tuning::{AGGRO_RANGE, HOME_TOLERANCE, LEASH_RANGE, STRIKE_RANGE};

/// What a dummy decided to do this frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum NpcAction {
    /// Walk to a world position, and stand on it.
    Approach(Vec3),
    /// Close with a hostile at that position, stopping at
    /// [`crate::tuning::STANDOFF`].
    ///
    /// Separate from [`NpcAction::Approach`] because the destination is not the
    /// position given: a dummy told to engage wants to end up at arm's length
    /// from it, and one told to approach its post wants to end up on the post.
    Engage(Vec3),
    /// Stand still.
    Hold,
    /// Swing at the entity with this id.
    ///
    /// The id rather than the entity, because a behaviour tree sees the world
    /// through [`EntitySnapshot`] and an id is what a snapshot carries. The
    /// steering system turns it back into whatever it calls an entity.
    ///
    /// Emitted alongside an [`NpcAction::Engage`] rather than instead of it: a
    /// dummy that stopped walking in order to swing would be shaken off by a
    /// player who simply kept moving.
    Strike(u64),
}

/// Everything a dummy can see, as the tree sees it.
pub struct DummyView {
    position: Vec3,
    home: Vec3,
    health: f32,
    max_health: f32,
    nearby: Vec<EntitySnapshot>,
    tick: u64,
}

impl DummyView {
    /// Assembles a view from whatever the caller's world calls these things.
    ///
    /// A constructor rather than public fields: the caller is an ECS on one
    /// side and a headless simulation on the other, and neither should be able
    /// to leave a field out and get a default that quietly changes a decision.
    pub fn new(
        position: Vec3,
        home: Vec3,
        health: f32,
        max_health: f32,
        nearby: Vec<EntitySnapshot>,
        tick: u64,
    ) -> Self {
        Self {
            position,
            home,
            health,
            max_health,
            nearby,
            tick,
        }
    }

    /// The nearest hostile inside `range`, if there is one.
    ///
    /// Public because the tree is not its only caller: the steering asks the
    /// same question to decide whether a dummy walks or runs, and asking it
    /// twice in two ways is how the two answers start to differ.
    pub fn intruder(&self, range: f32) -> Option<(u64, Vec3)> {
        self.nearby
            .iter()
            .filter(|entity| entity.is_hostile)
            .map(|entity| {
                (
                    entity.entity_id,
                    Vec3::new(
                        entity.position[0] as f32,
                        entity.position[1] as f32,
                        entity.position[2] as f32,
                    ),
                )
            })
            .filter(|(_, position)| position.distance(self.position) <= range)
            .min_by(|(_, a), (_, b)| {
                a.distance_squared(self.position)
                    .total_cmp(&b.distance_squared(self.position))
            })
    }

    fn distance_from_post(&self) -> f32 {
        self.position.distance(self.home)
    }
}

impl Positioned for DummyView {
    fn position(&self) -> [f64; 3] {
        [
            self.position.x as f64,
            self.position.y as f64,
            self.position.z as f64,
        ]
    }
}

impl Healthed for DummyView {
    fn current_health(&self) -> f32 {
        self.health
    }

    fn max_health(&self) -> f32 {
        self.max_health
    }
}

impl Aware for DummyView {
    fn nearby_entities(&self) -> &[EntitySnapshot] {
        &self.nearby
    }
}

impl Ticked for DummyView {
    fn tick(&self) -> u64 {
        self.tick
    }
}

/// Chase the nearest intruder, so long as the post is still within reach.
struct GuardPost;

impl BehaviorNode<DummyView, NpcAction> for GuardPost {
    fn evaluate(
        &self,
        view: &DummyView,
        _ctx: &mut BehaviorContext<'_>,
    ) -> (NodeStatus, Vec<NpcAction>) {
        if view.distance_from_post() >= LEASH_RANGE {
            return (NodeStatus::Failure, vec![]);
        }

        let Some((id, target)) = view.intruder(AGGRO_RANGE) else {
            return (NodeStatus::Failure, vec![]);
        };

        let mut actions = vec![NpcAction::Engage(target)];
        if target.distance(view.position) <= STRIKE_RANGE {
            actions.push(NpcAction::Strike(id));
        }

        (NodeStatus::Running, actions)
    }
}

/// Walk back to the post, and report success only once standing on it.
struct ReturnToPost;

impl BehaviorNode<DummyView, NpcAction> for ReturnToPost {
    fn evaluate(
        &self,
        view: &DummyView,
        _ctx: &mut BehaviorContext<'_>,
    ) -> (NodeStatus, Vec<NpcAction>) {
        if view.distance_from_post() <= HOME_TOLERANCE {
            return (NodeStatus::Failure, vec![]);
        }

        (NodeStatus::Running, vec![NpcAction::Approach(view.home)])
    }
}

/// Stand still. The last child of the selector, so it runs when nothing else
/// wanted to.
struct Idle;

impl BehaviorNode<DummyView, NpcAction> for Idle {
    fn evaluate(
        &self,
        _view: &DummyView,
        _ctx: &mut BehaviorContext<'_>,
    ) -> (NodeStatus, Vec<NpcAction>) {
        (NodeStatus::Success, vec![NpcAction::Hold])
    }
}

/// The shared tree. Priority order, highest first.
pub struct DummyBrain {
    tree: Box<dyn BehaviorNode<DummyView, NpcAction>>,
    cooldown: TickCooldown,
    global: TickCooldown,
}

impl Default for DummyBrain {
    fn default() -> Self {
        Self {
            tree: Box::new(Selector {
                children: vec![
                    Box::new(Sequence {
                        children: vec![Box::new(GuardPost)],
                    }),
                    Box::new(ReturnToPost),
                    Box::new(Idle),
                ],
            }),
            cooldown: TickCooldown::new(0),
            global: TickCooldown::new(0),
        }
    }
}

impl DummyBrain {
    /// Runs the tree for one dummy.
    pub fn decide(&mut self, view: &DummyView) -> Vec<NpcAction> {
        let mut ctx = BehaviorContext {
            current_tick: view.tick,
            per_npc: &mut self.cooldown,
            global: &mut self.global,
        };
        self.tree.evaluate(view, &mut ctx).1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view(position: Vec3, home: Vec3, intruder: Option<Vec3>) -> DummyView {
        DummyView::new(
            position,
            home,
            220.0,
            220.0,
            intruder
                .map(|p| EntitySnapshot {
                    entity_id: 1,
                    entity_type: "player".to_string(),
                    position: [p.x as f64, p.y as f64, p.z as f64],
                    health: 1.0,
                    is_hostile: true,
                })
                .into_iter()
                .collect(),
            0,
        )
    }

    fn decide(view: &DummyView) -> Vec<NpcAction> {
        DummyBrain::default().decide(view)
    }

    #[test]
    fn a_dummy_alone_at_its_post_stands_still() {
        let home = Vec3::ZERO;
        assert_eq!(decide(&view(home, home, None)), vec![NpcAction::Hold]);
    }

    #[test]
    fn a_dummy_chases_someone_who_comes_close() {
        let home = Vec3::ZERO;
        let intruder = Vec3::new(5.0, 0.0, 0.0);
        assert_eq!(
            decide(&view(home, home, Some(intruder))),
            vec![NpcAction::Engage(intruder)]
        );
    }

    #[test]
    fn a_dummy_swings_once_the_intruder_is_in_reach() {
        let home = Vec3::ZERO;
        let intruder = Vec3::new(STRIKE_RANGE * 0.5, 0.0, 0.0);
        let actions = decide(&view(home, home, Some(intruder)));

        assert!(
            actions.contains(&NpcAction::Strike(1)),
            "a dummy stood in arm's reach and never swung: {actions:?}"
        );
        assert!(
            actions.contains(&NpcAction::Engage(intruder)),
            "a dummy that swung stopped chasing, so walking away would shake it: {actions:?}"
        );
    }

    #[test]
    fn a_dummy_closing_the_gap_does_not_swing_yet() {
        let home = Vec3::ZERO;
        let intruder = Vec3::new(STRIKE_RANGE + 1.0, 0.0, 0.0);
        let actions = decide(&view(home, home, Some(intruder)));

        assert_eq!(
            actions,
            vec![NpcAction::Engage(intruder)],
            "a dummy swung at someone it could not reach"
        );
    }

    /// The leash is checked before the intruder, so a dummy dragged past it
    /// goes home rather than fighting on -- the swing must not have given it a
    /// way around that.
    #[test]
    fn a_dummy_past_its_leash_does_not_swing() {
        let home = Vec3::ZERO;
        let position = Vec3::new(LEASH_RANGE + 1.0, 0.0, 0.0);
        let intruder = position + Vec3::new(STRIKE_RANGE * 0.5, 0.0, 0.0);
        let actions = decide(&view(position, home, Some(intruder)));

        assert_eq!(
            actions,
            vec![NpcAction::Approach(home)],
            "a dummy past its leash swung instead of going home"
        );
    }

    #[test]
    fn a_dummy_ignores_someone_out_of_range() {
        let home = Vec3::ZERO;
        let far = Vec3::new(AGGRO_RANGE + 5.0, 0.0, 0.0);
        assert_eq!(decide(&view(home, home, Some(far))), vec![NpcAction::Hold]);
    }

    #[test]
    fn the_leash_beats_the_chase() {
        let home = Vec3::ZERO;
        let position = Vec3::new(LEASH_RANGE + 1.0, 0.0, 0.0);
        let intruder = position + Vec3::new(2.0, 0.0, 0.0);

        assert_eq!(
            decide(&view(position, home, Some(intruder))),
            vec![NpcAction::Approach(home)],
            "a dummy past its leash chased instead of going home"
        );
    }

    #[test]
    fn a_dummy_off_its_post_walks_back() {
        let home = Vec3::ZERO;
        let position = Vec3::new(6.0, 0.0, 0.0);
        assert_eq!(
            decide(&view(position, home, None)),
            vec![NpcAction::Approach(home)]
        );
    }

    #[test]
    fn the_nearest_intruder_is_the_one_chased() {
        let home = Vec3::ZERO;
        let hostile = |id: u64, x: f32| EntitySnapshot {
            entity_id: id,
            entity_type: "player".to_string(),
            position: [x as f64, 0.0, 0.0],
            health: 1.0,
            is_hostile: true,
        };
        let v = DummyView::new(
            home,
            home,
            220.0,
            220.0,
            vec![hostile(1, 9.0), hostile(2, 3.0)],
            0,
        );

        assert_eq!(
            DummyBrain::default().decide(&v),
            vec![NpcAction::Engage(Vec3::new(3.0, 0.0, 0.0))],
            "the dummy walked past the nearer intruder"
        );
    }

    #[test]
    fn close_enough_to_the_post_counts_as_home() {
        let home = Vec3::ZERO;
        let position = Vec3::new(HOME_TOLERANCE * 0.5, 0.0, 0.0);
        assert_eq!(
            decide(&view(position, home, None)),
            vec![NpcAction::Hold],
            "a dummy already home kept shuffling toward its post"
        );
    }
}
