//! Forwards `scenery::harvest`'s [`Requested`] as a [`DeedRequest`].
//!
//! Held deeds raise `Requested` every frame on a reliable channel, so a deed is
//! sent only when it starts. The server only checks distance; the outcome is
//! still resolved locally.

use bevy::prelude::*;
use lightyear::prelude::*;
use mmorpg_net::GameChannel;
use mmorpg_net::dim2::{Deed as Sent, DeedRequest};

use crate::scenery::harvest::{Asked, Deed, Requested};

pub struct DeedPlugin;

impl Plugin for DeedPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, send_deeds.after(Asked));
    }
}

/// Keyed on the spot too, so walking to the next stone with the key held is a
/// new deed.
#[derive(Default)]
struct Asking(Option<(Sent, Vec2)>);

/// An exhaustive match rather than a cast: the enums live in two crates and
/// this is what keeps them in step. `None` for a deed the server does not
/// hear yet: sitting is this end's until the server seats bodies.
pub(crate) fn on_the_wire(deed: Deed) -> Option<Sent> {
    Some(match deed {
        Deed::Harvest => Sent::Harvest,
        Deed::Collect => Sent::Collect,
        Deed::Till => Sent::Till,
        Deed::Chop => Sent::Chop,
        Deed::Mine => Sent::Mine,
        Deed::Enter => Sent::Enter,
        Deed::Talk => Sent::Talk,
        Deed::Fish => Sent::Fish,
        // Letters are this end's and the post's; the server never hears of them.
        Deed::Sit | Deed::Read => return None,
        // Asked of the server as a `Hitch`, a `Look`, a `Ride`, a `TakeUp`, a
        // `Buy` or a `Sell`, by `net::cart`.
        Deed::Hitch
        | Deed::LetGo
        | Deed::Open
        | Deed::Board
        | Deed::Alight
        | Deed::TakeUp
        | Deed::Buy
        | Deed::Sell
        | Deed::Hail => {
            return None;
        }
    })
}

fn send_deeds(
    mut asked: MessageReader<Requested>,
    mut asking: Local<Asking>,
    mut sender: Query<&mut MessageSender<DeedRequest>, With<Connected>>,
) {
    // Read to the end, or a deed is reported a frame after the fact.
    // Not what the player lacks something for: nothing is done there, and the
    // server would only refuse it.
    // A word is asked from `net::interact`'s menu, which the work key opens.
    let wanted = asked
        .read()
        .filter(|asked| asked.found.lacking.is_none() && asked.deed != Deed::Talk)
        .filter_map(|asked| Some((on_the_wire(asked.deed)?, asked.found.foot)))
        .next();

    // Letting go ends the deed, so the next press at the same spot is sent.
    let Some((deed, at)) = wanted else {
        asking.0 = None;
        return;
    };
    if asking.0 == Some((deed, at)) {
        return;
    }
    asking.0 = Some((deed, at));

    let Ok(mut sender) = sender.single_mut() else {
        // Offline or not yet connected; the deed still happens locally.
        return;
    };
    sender.send::<GameChannel>(DeedRequest { deed, at });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_deed_has_a_name_on_the_wire() {
        for deed in [
            Deed::Harvest,
            Deed::Collect,
            Deed::Till,
            Deed::Chop,
            Deed::Mine,
            Deed::Enter,
            Deed::Talk,
            Deed::Fish,
        ] {
            let sent = on_the_wire(deed).expect("a deed the server hears");
            assert_eq!(
                sent.reach(),
                deed.reach(),
                "{deed:?} reaches differently on the wire"
            );
        }
    }

    /// The two reaches live in two crates; nothing else keeps them equal.
    #[test]
    fn the_wire_reaches_as_far_as_the_prompt_says() {
        assert_eq!(Sent::Chop.reach(), crate::scenery::harvest::TREE_REACH);
        assert_eq!(Sent::Mine.reach(), crate::scenery::harvest::STONE_REACH);
        assert_eq!(Sent::Harvest.reach(), crate::scenery::harvest::REACH);
    }
}
