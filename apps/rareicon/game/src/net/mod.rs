//! Playing against `apps/rareicon/server`.
//!
//! [`NetPlugin`] is added unconditionally and is empty without the `net`
//! feature, because a `#[cfg]` cannot go inside `main.rs`'s plugin tuple.
//!
//! The browser modules are always built with `net`; whether to connect is a
//! runtime decision made by [`wanted`].

#[cfg(feature = "net")]
mod admission;
#[cfg(feature = "net")]
mod beasts;
#[cfg(feature = "net")]
pub mod bodies;
#[cfg(feature = "net")]
mod cart;
#[cfg(feature = "net")]
mod chatter;
#[cfg(feature = "net")]
mod connect;
pub(crate) use connect::Me;
#[cfg(feature = "net")]
mod converse;
#[cfg(feature = "net")]
mod craft;
#[cfg(feature = "net")]
mod deeds;
#[cfg(feature = "net")]
mod felt;
mod gate;
#[cfg(feature = "net")]
mod ground;
#[cfg(feature = "host")]
mod host;
#[cfg(feature = "net")]
mod hours;
#[cfg(feature = "net")]
mod intent;
#[cfg(feature = "net")]
mod interact;
mod view;
mod war;
#[cfg(all(feature = "host", not(target_arch = "wasm32")))]
pub(crate) use war::glimpse::{Glimpse, glimpse as war_glimpse};
mod war_marks;
#[cfg(all(feature = "clock", feature = "host", not(target_arch = "wasm32")))]
mod war_soak;

#[cfg(all(feature = "steam", not(target_arch = "wasm32")))]
mod lobby;
#[cfg(feature = "net")]
mod lying;
#[cfg(feature = "net")]
mod mail;
#[cfg(feature = "net")]
mod minions;
#[cfg(all(feature = "login", not(target_arch = "wasm32")))]
mod naming;
#[cfg(feature = "net")]
mod pack;
#[cfg(feature = "net")]
mod party;
#[cfg(feature = "net")]
mod pay;
#[cfg(all(test, feature = "net", not(target_arch = "wasm32")))]
mod playbot;
#[cfg(feature = "net")]
mod pools;
#[cfg(feature = "net")]
mod probe;
#[cfg(all(feature = "login", not(target_arch = "wasm32")))]
pub mod signin;
#[cfg(feature = "net")]
mod slain;
#[cfg(feature = "net")]
mod spells;
#[cfg(feature = "net")]
mod status;
#[cfg(all(feature = "steam", not(target_arch = "wasm32")))]
pub mod steam;
#[cfg(feature = "net")]
mod strike;
mod talk;
#[cfg(feature = "net")]
mod thievery;
#[cfg(feature = "net")]
mod toil;
#[cfg(feature = "net")]
mod unshare;
#[cfg(feature = "net")]
mod venom;
#[cfg(feature = "net")]
mod windup;

use bevy::prelude::*;

use crate::front::Way;

/// `actor::player` must not spawn a local character when this is present: a
/// second `Player` breaks `read_input`'s `single_mut`. Declared without the
/// `net` feature so callers need no `#[cfg]`.
#[derive(Resource)]
pub struct Online;

pub struct NetPlugin;

impl Plugin for NetPlugin {
    #[cfg(feature = "net")]
    fn build(&self, app: &mut App) {
        #[cfg(all(feature = "steam", not(target_arch = "wasm32")))]
        app.add_plugins(steam::SteamPlugin);

        // Hosting is still `Online`: the offline rules this end keeps are
        // exactly the ones the in-process server now answers instead.
        let way = crate::front::decided();
        if way == Some(Way::Alone) && !cfg!(feature = "host") {
            info!("playing alone: nothing asked for a server");
            return;
        }

        #[cfg(all(feature = "clock", feature = "host", not(target_arch = "wasm32")))]
        app.add_plugins(war_soak::WarSoakPlugin);

        ways(app, way);

        unshare::install();
        app.insert_resource(Online).add_plugins((
            intent::IntentPlugin,
            deeds::DeedPlugin,
            beasts::NetBeastPlugin,
            (ground::GroundPlugin, pay::PayPlugin),
            hours::NetHourPlugin,
            minions::NetMinionPlugin,
            bodies::BodiesPlugin,
            strike::StrikePlugin,
            pools::PoolsPlugin,
            party::NetPartyPlugin,
            probe::ProbePlugin,
            status::StatusPlugin,
            spells::NetSpellPlugin,
            interact::NetInteractPlugin,
            (
                toil::ToilPlugin,
                venom::NetVenomPlugin,
                pack::NetPackPlugin,
                lying::NetLyingPlugin,
                talk::TalkPlugin,
                chatter::ChatterPlugin,
                converse::NetConversePlugin,
                thievery::NetThieveryPlugin,
                slain::NetSlainPlugin,
                craft::NetCraftPlugin,
                cart::NetCartPlugin,
                gate::NetGatePlugin,
                felt::FeltPlugin,
                windup::WindupPlugin,
            ),
        ));

        app.add_plugins((war::NetWarPlugin, view::NetViewPlugin));

        // Only a desktop signs in through this: the browser has a page for it,
        // and the page owns the session -- see `web/astro/src/lib/play-auth.ts`.
        #[cfg(all(feature = "login", not(target_arch = "wasm32")))]
        app.add_plugins(signin::SignInPlugin);
    }

    #[cfg(not(feature = "net"))]
    fn build(&self, _app: &mut App) {}
}

/// Both ways are built and only the chosen one runs, since the menu chooses
/// after this. The client is added once, as both share it, except where the
/// server lives inside this app and goes between.
#[cfg(feature = "net")]
fn ways(app: &mut App, way: Option<Way>) {
    #[cfg(feature = "host")]
    let within = way == Some(Way::Alone) && host::within();
    #[cfg(not(feature = "host"))]
    let within = false;
    if !within {
        connect::client(app, |_, _| {});
    }
    // A page's menu can come back and choose the other way in place.
    let either = cfg!(target_arch = "wasm32") && !within;
    #[cfg(feature = "host")]
    if way != Some(Way::Realm) || either {
        app.add_plugins(host::HostPlugin);
    }
    if way != Some(Way::Alone) || either {
        app.add_plugins((connect::ConnectPlugin, mail::NetMailPlugin));
    }
    #[cfg(target_arch = "wasm32")]
    if either {
        app.add_systems(Update, chosen_on_the_page.run_if(in_state(Way::Choosing)));
    }
    crate::front::on_leaving(app, connect::leave);
    app.insert_resource(status::Status::Asking)
        .init_resource::<status::Tries>()
        .add_systems(OnEnter(Way::Alone), |mut status: ResMut<status::Status>| {
            *status = status::Status::Dialing;
        })
        .add_systems(OnEnter(Way::Realm), |mut status: ResMut<status::Status>| {
            *status = status::Status::Asking;
        })
        .add_systems(OnEnter(Way::Lobby), |mut status: ResMut<status::Status>| {
            *status = status::Status::Dialing;
        });
}

/// The page's menu, raised again over this app, answered: `off` is alone,
/// `museum` the hall, anything else a realm whose tags the page has already
/// swapped in.
#[cfg(all(feature = "net", target_arch = "wasm32"))]
fn chosen_on_the_page(mut next: ResMut<NextState<Way>>) {
    if let Some(net) = crate::page::asked_to_play() {
        info!("the page chose {net}");
        next.set(match net.as_str() {
            "off" => Way::Alone,
            "museum" => Way::Museum,
            _ => Way::Realm,
        });
    }
}

/// Whether the hosted server is part of this app rather than a thread or a
/// worker of its own, which only a page with no pool does.
#[cfg(all(feature = "host", target_arch = "wasm32"))]
pub fn hosted_within() -> bool {
    host::within()
}

/// How to play when nothing chose: host where this build can and nothing is
/// named to dial, otherwise dial, otherwise the offline copy.
pub fn fallback() -> Way {
    #[cfg(feature = "net")]
    {
        #[cfg(feature = "host")]
        if host::wanted() {
            return Way::Alone;
        }
        if wanted() {
            return Way::Realm;
        }
    }
    Way::Alone
}

/// Nothing in the environment names a server or a door.
#[cfg(all(feature = "net", not(target_arch = "wasm32")))]
fn unnamed() -> bool {
    std::env::var_os("RAREICON_SERVER").is_none()
        && std::env::var_os("RAREICON_TOKEN_URL").is_none()
}

/// Whether a realm with nothing named is the live one. A Steam download has
/// nobody to set the environment, so with nothing named it plays in the live
/// world rather than hosting one, and a player who picked a realm from the
/// menu meant that world too; anything named still wins, so either can be
/// pointed at a local server. Otherwise unnamed is the local dev server, as it
/// is in a test, which must never knock on the live door.
#[cfg(all(feature = "net", not(target_arch = "wasm32")))]
fn live() -> bool {
    !cfg!(test) && unnamed() && (cfg!(feature = "steam") || crate::front::decided().is_none())
}

/// Native: always. Browser: only if the page carries a `rareicon:server-url`
/// tag. Never a query parameter, since anyone can send a player a link.
#[cfg(feature = "net")]
fn wanted() -> bool {
    #[cfg(not(target_arch = "wasm32"))]
    {
        true
    }
    #[cfg(target_arch = "wasm32")]
    {
        connect::server_meta().is_some()
    }
}

#[cfg(all(test, feature = "host", not(target_arch = "wasm32")))]
mod tests {
    use bevy::state::app::StatesPlugin;
    use lightyear::prelude::Authentication;

    use super::admission::Admitted;
    use super::host::Hosted;
    use super::status::Status;
    use super::*;

    /// Both ways built, as a desktop with nothing named builds them, with the
    /// ground not yet laid so nothing can start before it is asked to.
    fn undecided() -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin, crate::mail::MailPlugin))
            .insert_state(Way::Choosing);
        ways(&mut app, None);
        app.finish();
        app.cleanup();
        app.update();
        app
    }

    /// A token for a server nobody runs: `connect` spends it if it runs.
    fn admitted(app: &mut App) {
        app.insert_resource(Admitted {
            auth: Authentication::Manual {
                server_addr: std::net::SocketAddr::from(([127, 0, 0, 1], 9)),
                client_id: 7,
                private_key: [0; 32],
                protocol_id: mmorpg_net::dim2::PROTOCOL_ID,
            },
            name: None,
        });
    }

    fn choose(app: &mut App, way: Way) {
        app.world_mut().resource_mut::<NextState<Way>>().set(way);
        app.update();
    }

    fn dialled(app: &mut App) -> bool {
        let mut names = app.world_mut().query::<&Name>();
        names
            .iter(app.world())
            .any(|name| name.as_str() == "server")
    }

    fn lay_the_ground(app: &mut App) {
        rareicon_world::drainage::realm();
        for _ in 0..3 {
            app.update();
        }
    }

    #[test]
    fn nothing_dials_or_hosts_while_the_player_chooses() {
        let mut app = undecided();
        admitted(&mut app);
        lay_the_ground(&mut app);

        assert!(!dialled(&mut app), "dialled from the menu");
        assert!(!app.world().contains_resource::<Hosted>());
        assert_eq!(*app.world().resource::<Status>(), Status::Asking);
        assert!(app.world().contains_resource::<Admitted>());
    }

    #[test]
    fn a_realm_dials_and_hosts_nothing() {
        let mut app = undecided();
        choose(&mut app, Way::Realm);
        lay_the_ground(&mut app);

        // With no door in a test, admission mints a token and `connect`
        // spends it on a socket to nobody.
        assert_ne!(
            *app.world().resource::<Status>(),
            Status::Asking,
            "a realm was chosen and nobody asked to be let in"
        );
        assert!(
            !app.world().contains_resource::<Admitted>(),
            "a realm was chosen and nothing dialled"
        );
        assert!(!app.world().contains_resource::<Hosted>());
    }

    #[test]
    fn alone_dials_nothing() {
        let mut app = undecided();
        // Held as hosted before the choice, so `host` starts no server thread
        // in the suite: another test may have laid the ground already.
        app.insert_resource(Hosted);
        admitted(&mut app);
        choose(&mut app, Way::Alone);
        assert_eq!(*app.world().resource::<Status>(), Status::Dialing);
        lay_the_ground(&mut app);

        assert!(!dialled(&mut app), "alone, and it dialled out");
        assert!(
            app.world().contains_resource::<Admitted>(),
            "alone, and a token was spent on a realm"
        );
        assert_eq!(*app.world().resource::<Status>(), Status::Dialing);
    }
}
