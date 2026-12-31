//! A town's post box: its deed opens the letters, and walking off shuts them.

use bevy::prelude::*;

use super::{Open, Panel};
use crate::GameSet;
use crate::actor::player::Player;
use crate::scenery::harvest::{Asked, Deed, Requested, What};

pub struct PostPlugin;

impl Plugin for PostPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<Requested>()
            .init_resource::<PostBox>()
            .add_systems(
                Update,
                (read_letters.after(Asked), walk_off)
                    .chain()
                    .in_set(GameSet::Simulate),
            );
    }
}

/// The post box the letters were opened at.
#[derive(Resource, Default, Debug)]
pub struct PostBox(pub Option<Vec2>);

/// Past reach, with room to shuffle, so stepping round the box keeps it open.
const SHUT_PAST: f32 = 2.0 * crate::scenery::harvest::REACH;

fn read_letters(
    mut asked: MessageReader<Requested>,
    mut open: ResMut<Open>,
    mut post: ResMut<PostBox>,
) {
    for asked in asked.read() {
        if asked.deed != Deed::Read || !asked.found.in_reach {
            continue;
        }
        let What::Piece(piece) = asked.found.what else {
            continue;
        };
        post.0 = Some(piece.at);
        if !open.is_open(Panel::Mail) {
            open.toggle(Panel::Mail);
        }
    }
}

fn walk_off(
    mut open: ResMut<Open>,
    mut post: ResMut<PostBox>,
    player: Query<&Transform, With<Player>>,
) {
    if !open.is_open(Panel::Mail) {
        if post.0.is_some() {
            post.0 = None;
        }
        return;
    }
    let Some(at) = post.0 else {
        return;
    };
    let Ok(body) = player.single() else {
        return;
    };
    if body.translation.truncate().distance(at) > SHUT_PAST {
        open.toggle(Panel::Mail);
        post.0 = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scenery::harvest::Focused;

    fn post_box(at: Vec2) -> What {
        What::Piece(rareicon_world::furnished::Piece {
            at,
            name: "Post Box",
            half: 8.0,
            shop: false,
            open: false,
            vessel: None,
            vault: false,
            yours: false,
            post: true,
            deal: None,
            lying: None,
            sells: &[],
        })
    }

    fn app(standing: Vec2) -> App {
        let mut app = App::new();
        app.init_resource::<Open>().add_plugins(PostPlugin);
        app.world_mut()
            .spawn((Player, Transform::from_translation(standing.extend(0.0))));
        app
    }

    fn read(app: &mut App, at: Vec2, in_reach: bool) {
        app.world_mut().write_message(Requested {
            deed: Deed::Read,
            found: Focused {
                entity: Entity::PLACEHOLDER,
                foot: at,
                what: post_box(at),
                in_reach,
                pointed: true,
                lacking: None,
            },
        });
        app.update();
    }

    #[test]
    fn a_post_box_offers_the_letters_and_nothing_else() {
        assert_eq!(post_box(Vec2::ZERO).deeds(), [Some(Deed::Read), None, None]);
    }

    #[test]
    fn the_letters_open_at_the_box_and_shut_once_walked_off() {
        let at = Vec2::new(100.0, 100.0);
        let mut app = app(at + Vec2::X * 10.0);
        read(&mut app, at, true);
        assert!(app.world().resource::<Open>().is_open(Panel::Mail));

        let mut player = app
            .world_mut()
            .query_filtered::<&mut Transform, With<Player>>();
        player.single_mut(app.world_mut()).unwrap().translation.x += SHUT_PAST;
        app.update();
        assert!(!app.world().resource::<Open>().is_open(Panel::Mail));
    }

    #[test]
    fn a_box_out_of_reach_opens_nothing() {
        let at = Vec2::new(100.0, 100.0);
        let mut app = app(at + Vec2::X * 300.0);
        read(&mut app, at, false);
        assert!(!app.world().resource::<Open>().is_open(Panel::Mail));
    }
}
