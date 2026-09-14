//! The numbers a dummy's behaviour is tuned by.
//!
//! In one place because both ends read them. A client that thinks the leash is
//! 22 m and a server that thinks it is 20 m disagree about where an NPC is
//! allowed to be, and the disagreement shows up as a body that snaps back.

/// Half-width in cells of the navigation grid around the origin.
///
/// The posts sit 9 m out and the leash is 22 m, so 48 covers everywhere a
/// dummy can legally be with room for the player to stand beyond it. Doubling
/// it quadruples the startup cost for ground no dummy can reach.
pub const GRID_RADIUS: i32 = 48;

/// How close the player must come before a dummy reacts.
pub const AGGRO_RANGE: f32 = 14.0;

/// How far a dummy will stray from its post before giving up.
pub const LEASH_RANGE: f32 = 22.0;

/// Close enough to the post to count as home.
pub const HOME_TOLERANCE: f32 = 1.2;

/// How far from an intruder a dummy stops closing.
///
/// The auto-attack reaches 150cm and two capsules touching are 64cm apart, so
/// anywhere in between is a dummy that can hit the player without standing
/// inside them. Sitting nearer the far end leaves room for the player to move
/// without immediately being shoved.
pub const STANDOFF: f32 = 1.15;

/// How far past [`STANDOFF`] a dummy tolerates before closing again.
///
/// Without a band the dummy re-decides every frame at exactly the standoff
/// distance and shuffles on the spot: physics nudges it a millimetre out, it
/// steps in, the step carries it a millimetre past, it steps out. The band is
/// wide enough that ordinary jostling stays inside it.
pub const STANDOFF_BAND: f32 = 0.35;

/// How close two dummies get before they push apart.
///
/// A flow field answers one question -- which way to the player -- and answers
/// it identically for everyone standing in the same cell, so a crowd converges
/// on one point and grinds there. Separation is what turns that into a ring.
/// Slightly wider than two touching capsules so they spread before they collide
/// rather than after.
pub const SEPARATION_RANGE: f32 = 0.9;

/// How hard separation pulls compared with heading for the target.
///
/// Below one, so a dummy being crowded still makes progress toward the player
/// instead of being pushed in circles by its neighbours.
pub const SEPARATION_WEIGHT: f32 = 0.6;

/// Distance within which a dummy steers at the player directly.
///
/// The flow field's last step is the player's own cell, so following it to the
/// end walks into them. Close in there is nothing to route around anyway.
pub const DIRECT_STEER_RANGE: f32 = 3.0;

/// How close a dummy has to be before it swings.
///
/// The auto-attack reaches 150cm and [`STANDOFF`] stops a dummy at 1.15m, so
/// one that has arrived is already inside this. The margin covers the frames
/// either side of arriving, where waiting for the exact standoff would drop a
/// swing the dummy was in reach for.
pub const STRIKE_RANGE: f32 = 1.5;

/// How close an NPC gets to a waypoint before taking the next one.
///
/// Under a cell, so arrival is decided before the body is standing on the
/// centre: steering at a point already underfoot gives a direction that spins.
pub const WAYPOINT_REACH: f32 = 0.6;

/// Routes recomputed per frame, across every NPC.
///
/// A search is cheap and a stampede of them is not, and they arrive together by
/// construction -- a crowd told to go home is told at the same instant. Spread
/// over frames the delay is invisible; the NPC keeps walking its old route, or
/// walks straight for a frame, and neither reads as a pause.
pub const ROUTES_PER_FRAME: usize = 4;
