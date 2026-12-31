//! rareicon-server — the authoritative half of the 2D MMORPG.
//!
//! Headless. No window, no renderer, no asset loading: this process owns where
//! everybody is and tells the clients about it. The art, the tilesheets and the
//! camera are `apps/rareicon/game`'s problem, and none of them are linked here.
//!
//! # What is authoritative
//!
//! Positions. A client sends [`mmorpg_net::dim2::MoveIntent`] -- which keys are
//! down -- and never a position. The server integrates that intent against the
//! same numbers the client predicts with, and the client rolls back when the
//! two disagree. A client that lies about its keys can walk at walking speed in
//! a direction of its choosing, which is what a player can do anyway.
//!
//! # Two halves
//!
//! [`RareiconServer`] is the game: `session` turns a connection into a
//! character, `movement` is the tick that moves one, and everything after it is
//! a rule. It asks for nothing but lightyear's server plugins and the protocol,
//! so the client can run it in-process as the offline game's rulebook.
//!
//! The rest is deployment, behind the `deploy` feature: `listen` opens the game
//! sockets, `door` is the HTTP port a player is admitted through, `account` is
//! who the door believes a signed-in player to be, and `cluster` is how the
//! process talks to Agones. A host inside the client has no port, no runtime
//! and no sidecar, and links none of them.

/// Who Supabase says a bearer token is.
#[cfg(feature = "deploy")]
mod account;
mod airdrop;
mod band;
mod bear;
mod beasts;
#[cfg(any(feature = "bench", test))]
pub mod bench_budget;
#[cfg(feature = "bench")]
pub mod bench_client;
#[cfg(feature = "bench")]
pub mod bench_world;
mod caravans;
mod cart;
mod casts;
pub mod census;
/// Talking to Agones. Behind the `agones` feature.
#[cfg(feature = "agones")]
mod cluster;
mod combat;
mod commuters;
mod companions;
mod conduct;
mod converse;
mod cracks;
mod craft;
mod crew;
mod crowd;
mod deeds;
mod dice;
#[cfg(feature = "deploy")]
mod door;
mod dormant;
mod downed;
mod estate;
mod ground;
mod hours;
mod identity;
#[cfg(any(feature = "bench", test))]
pub mod jitter;
mod labour;
#[cfg(feature = "deploy")]
mod listen;
/// The public rooms hosts have announced, for the site's list.
#[cfg(feature = "deploy")]
mod lobbies;
mod lungs;
mod lying;
mod minions;
mod movement;
mod navigate;
mod near;
mod notches;
mod pack;
mod passage;
mod payout;
mod property;
/// Stall reports, sent. Behind `deploy`: the in-process host has no sockets.
#[cfg(feature = "deploy")]
mod report;
/// Players reported from the game or the site, for review.
#[cfg(feature = "deploy")]
mod reports;
mod route;
#[cfg(feature = "sqlite")]
mod saving;
mod session;
mod wallet;
mod wardens;
pub use companions::Unaccompanied;
pub use session::{ArriveAt, HostKey, HostName, Roster};
mod farm;
mod gather;
mod haul;
mod job;
pub mod places;
mod purse;
mod quests;
mod raid;
mod rents;
mod setdown;
mod sight;
mod spells;
mod squads;
/// Who Steam says a ticket is.
#[cfg(feature = "deploy")]
mod steam;
mod stow;
/// Where walkers stop getting anywhere, held for whatever sends reports.
pub mod stuck;
mod supply;
mod takings;
mod tend;
mod terrain;
mod thievery;
/// How long the run loop's ticks take, held for whatever sends reports.
pub mod ticks;
mod tools;
mod towns;
mod trail;
mod trips;
#[cfg(test)]
mod unwatched;
mod upkeep;
pub mod vault;
mod view;
mod villagers;
mod visits;
mod vitals;
mod wages;
#[cfg(test)]
mod waits;
mod walk;
pub mod war;
mod watch;

use bevy::prelude::*;

#[cfg(feature = "agones")]
pub use cluster::ClusterPlugin;
#[cfg(feature = "deploy")]
pub use door::DoorPlugin;
#[cfg(feature = "deploy")]
pub use listen::ListenPlugin;
#[cfg(feature = "deploy")]
pub use report::ReportPlugin;
pub use ticks::{TickPlugin, on_one_thread};
pub use towns::Deployed;

/// Every rule the server keeps, and nothing about how a client reaches it.
///
/// Needs lightyear's `ServerPlugins`, its `RoomPlugin` and the `dim2` protocol
/// already added, in that order, and a started `Server` entity to mean anything.
pub struct RareiconServer;

impl Plugin for RareiconServer {
    fn build(&self, app: &mut App) {
        // Before the first tick asks where the ground and the houses are and
        // what they block: this thread is the server's own, and may wait on a
        // hosting client already building the ground.
        rareicon_world::drainage::realm_waiting();
        rareicon_world::structures::raise_houses();
        rareicon_world::structures::House::built(|_| ());
        rareicon_world::warm::ROUTES.want();
        rareicon_world::warm::WATCH.want();
        bevy_tasker::spawn(async {
            rareicon_world::warm::routes();
            rareicon_world::warm::watch();
        })
        .detach();
        app.add_plugins(vault::VaultPlugin);
        #[cfg(feature = "sqlite")]
        app.add_plugins(saving::SavingPlugin);
        app.add_plugins((
            session::SessionPlugin,
            movement::MovementPlugin,
            sight::SightPlugin,
            beasts::BeastPlugin,
            (ground::GroundPlugin, notches::NotchPlugin),
            hours::HourPlugin,
            deeds::DeedPlugin,
            spells::SpellPlugin,
            (
                combat::CombatPlugin,
                downed::DownedPlugin,
                band::BandPlugin,
                near::NearPlugin,
                dormant::DormantPlugin,
                bear::BearPlugin,
                tend::TendPlugin,
                conduct::ConductPlugin,
                walk::PacePlugin,
                war::WarPlugin,
            ),
            (
                companions::CompanionPlugin,
                passage::PassagePlugin,
                trips::TripPlugin,
                commuters::CommuterPlugin,
                caravans::CaravanPlugin,
                crowd::CrowdPlugin,
                navigate::NavPlugin,
                supply::SupplyPlugin,
                haul::HaulPlugin,
                farm::FarmPlugin,
                job::JobPlugin,
            ),
            (
                labour::LabourPlugin,
                payout::PayoutPlugin,
                gather::GatherPlugin,
                tools::ToolPlugin,
            ),
            vitals::VitalsPlugin,
            (minions::MinionPlugin, pack::PackPlugin),
            (
                villagers::VillagerPlugin,
                converse::ConversePlugin,
                squads::SquadPlugin,
                crew::CrewPlugin,
                airdrop::AirdropPlugin,
                upkeep::UpkeepPlugin,
            ),
        ))
        .add_plugins((
            thievery::ThieveryPlugin,
            craft::CraftPlugin,
            cart::CartPlugin,
            (quests::QuestsPlugin, visits::VisitsPlugin),
            (
                stow::StowPlugin,
                setdown::SetDownPlugin,
                property::PropertyPlugin,
                wallet::WalletPlugin,
                lying::LyingPlugin,
                wages::WagesPlugin,
                rents::RentsPlugin,
            ),
        ))
        .add_plugins((
            route::RoutePlugin,
            terrain::TerrainPlugin,
            stuck::StuckPlugin,
            towns::TownsPlugin,
            estate::EstatePlugin,
            wardens::WardenPlugin,
            watch::WatchPlugin,
            raid::RaidPlugin,
        ))
        // Settlements and their buildings from docs/mapdb, which the client
        // spawns from the same rows; it is never sent.
        .add_systems(Startup, rareicon_world::settlement::spawn)
        .add_systems(Startup, rareicon_world::structures::spawn);
        // A hosting client may have added it already, and one is enough.
        if !app.is_plugin_added::<rareicon_world::access::AccessPlugin>() {
            app.add_plugins(rareicon_world::access::AccessPlugin);
        }
    }
}
