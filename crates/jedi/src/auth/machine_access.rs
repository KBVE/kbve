//! Who may do what on a machine of the `machine.machines` inventory: the Rust
//! side of `machine.staff_caps_for`, and the snapshot the proxies decide from.

use std::collections::HashMap;
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

use kbve_proto::kbve::vm::v1::MachineCap as P;

use super::jwt_cache::staff_perm;

/// `kbve.vm.v1.MachineCap` bits, from the compiled proto so they cannot drift.
pub mod cap {
    use super::P;

    pub const LIST: u32 = P::List as u32;
    pub const VIEW: u32 = P::View as u32;
    pub const CONTROL: u32 = P::Control as u32;
    pub const CLIPBOARD: u32 = P::Clipboard as u32;
    pub const AUDIO: u32 = P::Audio as u32;
    pub const FILES: u32 = P::Files as u32;
    pub const POWER: u32 = P::Power as u32;
    pub const END_SESSIONS: u32 = P::EndSessions as u32;

    /// What DASHBOARD_VIEW reaches without DASHBOARD_MANAGE.
    pub const VIEW_STAFF: u32 = LIST | VIEW | CONTROL | CLIPBOARD | AUDIO;
    pub const ALL: u32 = VIEW_STAFF | FILES | POWER | END_SESSIONS;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    VibeshineHost,
    KubevirtVm,
    KasmWorkspace,
}

impl Kind {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "vibeshine_host" => Some(Kind::VibeshineHost),
            "kubevirt_vm" => Some(Kind::KubevirtVm),
            "kasm_workspace" => Some(Kind::KasmWorkspace),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Active,
    Maintenance,
    Retired,
}

impl Status {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "active" => Some(Status::Active),
            "maintenance" => Some(Status::Maintenance),
            "retired" => Some(Status::Retired),
            _ => None,
        }
    }
}

/// The columns `machine_reader` may read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Machine {
    pub slug: String,
    pub kind: Kind,
    pub upstream_ref: String,
    pub status: Status,
    pub staff_caps: u32,
    pub rental_caps: u32,
    pub seats: u16,
}

impl Machine {
    /// None for a kind, status or mask this build does not know.
    pub fn from_row(
        slug: &str,
        kind: &str,
        upstream_ref: &str,
        status: &str,
        staff_caps: i32,
        rental_caps: i32,
        seats: i16,
    ) -> Option<Self> {
        let mask = |m: i32| u32::try_from(m).ok().filter(|m| m & !cap::ALL == 0);
        Some(Self {
            slug: slug.to_string(),
            kind: Kind::parse(kind)?,
            upstream_ref: upstream_ref.to_string(),
            status: Status::parse(status)?,
            staff_caps: mask(staff_caps)?,
            rental_caps: mask(rental_caps)?,
            seats: u16::try_from(seats).ok().filter(|s| *s >= 1)?,
        })
    }
}

/// `machine.staff_caps_for`, case for case.
#[allow(clippy::if_same_then_else)]
pub fn staff_caps_for(
    staff_caps: u32,
    rental_caps: u32,
    status: Status,
    view: bool,
    manage: bool,
) -> u32 {
    if !view || status == Status::Retired {
        0
    } else if !manage && (status == Status::Maintenance || rental_caps != 0) {
        0
    } else if manage {
        staff_caps
    } else {
        staff_caps & cap::VIEW_STAFF
    }
}

fn holds(staff_permissions: i32, flag: i32) -> bool {
    staff_permissions & staff_perm::SUPERADMIN != 0 || staff_permissions & flag != 0
}

/// The MachineCap bits a caller with `staff_permissions` holds on `machine`.
pub fn decide(staff_permissions: i32, machine: &Machine) -> u32 {
    staff_caps_for(
        machine.staff_caps,
        machine.rental_caps,
        machine.status,
        holds(staff_permissions, staff_perm::DASHBOARD_VIEW),
        holds(staff_permissions, staff_perm::DASHBOARD_MANAGE),
    )
}

/// Whether `need`, one bit, is held. A mask of several bits or none is refused.
pub fn allows(staff_permissions: i32, machine: &Machine, need: u32) -> bool {
    need.is_power_of_two() && decide(staff_permissions, machine) & need == need
}

#[derive(Debug, Default)]
pub struct Inventory {
    by_slug: HashMap<String, Arc<Machine>>,
    by_upstream: HashMap<(Kind, String), Arc<Machine>>,
}

impl Inventory {
    pub fn new(machines: impl IntoIterator<Item = Machine>) -> Self {
        let mut inv = Self::default();
        for m in machines {
            let m = Arc::new(m);
            inv.by_upstream
                .insert((m.kind, m.upstream_ref.clone()), m.clone());
            inv.by_slug.insert(m.slug.clone(), m);
        }
        inv
    }

    pub fn by_slug(&self, slug: &str) -> Option<&Arc<Machine>> {
        self.by_slug.get(slug)
    }

    pub fn by_upstream(&self, kind: Kind, upstream_ref: &str) -> Option<&Arc<Machine>> {
        self.by_upstream.get(&(kind, upstream_ref.to_string()))
    }

    pub fn len(&self) -> usize {
        self.by_slug.len()
    }

    pub fn is_empty(&self) -> bool {
        self.by_slug.is_empty()
    }
}

/// A staff machine stays reachable on the last good copy this long after the
/// refreshes start failing; a rentable one not at all.
pub const STALE_AFTER: Duration = Duration::from_secs(300);

struct Loaded {
    inv: Arc<Inventory>,
    at: Instant,
    fresh: bool,
}

/// The inventory as last read. Refuses every machine until the first read.
#[derive(Default)]
pub struct SharedInventory {
    loaded: RwLock<Option<Loaded>>,
}

impl SharedInventory {
    pub fn store(&self, inv: Inventory, now: Instant) {
        let mut slot = self.loaded.write().unwrap_or_else(|e| e.into_inner());
        *slot = Some(Loaded {
            inv: Arc::new(inv),
            at: now,
            fresh: true,
        });
    }

    pub fn failed(&self) {
        let mut slot = self.loaded.write().unwrap_or_else(|e| e.into_inner());
        if let Some(l) = slot.as_mut() {
            l.fresh = false;
        }
    }

    pub fn is_loaded(&self, now: Instant) -> bool {
        self.usable(now).is_some()
    }

    fn usable(&self, now: Instant) -> Option<(Arc<Inventory>, bool)> {
        let slot = self.loaded.read().unwrap_or_else(|e| e.into_inner());
        let l = slot.as_ref()?;
        (now.saturating_duration_since(l.at) <= STALE_AFTER).then(|| (l.inv.clone(), l.fresh))
    }

    fn pick(
        &self,
        now: Instant,
        find: impl FnOnce(&Inventory) -> Option<&Arc<Machine>>,
    ) -> Option<Arc<Machine>> {
        let (inv, fresh) = self.usable(now)?;
        find(&inv).filter(|m| fresh || m.rental_caps == 0).cloned()
    }

    pub fn by_slug(&self, slug: &str, now: Instant) -> Option<Arc<Machine>> {
        self.pick(now, |inv| inv.by_slug(slug))
    }

    pub fn by_upstream(
        &self,
        kind: Kind,
        upstream_ref: &str,
        now: Instant,
    ) -> Option<Arc<Machine>> {
        self.pick(now, |inv| inv.by_upstream(kind, upstream_ref))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const VIC: i32 = 256;
    const MGR: i32 = 768;
    const SUE: i32 = 1_073_741_824;
    const PAT: i32 = 0;

    fn row(
        slug: &str,
        kind: &str,
        upstream: &str,
        status: &str,
        staff: i32,
        rental: i32,
    ) -> Machine {
        Machine::from_row(slug, kind, upstream, status, staff, rental, 1).unwrap()
    }

    // Copied from schemas/sql/dbmate/migration-tests/20261214040520_machine_caps.test.sql:
    // its rows after up, and what kbve_machine_list gives vic, max, sue and pat
    // on each (0 where the list leaves the row out). mx-rent under Manage is
    // its staff_caps_for assert, the list never showing a rentable row.
    fn sql_rows() -> Vec<(Machine, [u32; 4])> {
        vec![
            (
                row(
                    "kasm-vpn",
                    "kasm_workspace",
                    "kasm/kasm-vpn",
                    "active",
                    95,
                    0,
                ),
                [31, 95, 95, 0],
            ),
            (
                row(
                    "mx-old-rent",
                    "kubevirt_vm",
                    "rentals/mx-old-rent",
                    "active",
                    0,
                    31,
                ),
                [0, 0, 0, 0],
            ),
            (
                row(
                    "win-2-gmktec",
                    "vibeshine_host",
                    "vibeshine-config",
                    "active",
                    223,
                    0,
                ),
                [31, 223, 223, 0],
            ),
            (
                row(
                    "windows-builder",
                    "kubevirt_vm",
                    "angelscript/windows-builder",
                    "active",
                    71,
                    0,
                ),
                [7, 71, 71, 0],
            ),
            (
                row(
                    "mx-rent",
                    "kubevirt_vm",
                    "rentals/mx-rent",
                    "active",
                    1 | 64 | 128,
                    31,
                ),
                [0, 193, 193, 0],
            ),
            (
                row(
                    "mx-maint",
                    "kubevirt_vm",
                    "angelscript/mx-maint",
                    "maintenance",
                    255,
                    0,
                ),
                [0, 255, 255, 0],
            ),
            (
                row(
                    "mx-retired",
                    "kubevirt_vm",
                    "angelscript/mx-retired",
                    "retired",
                    255,
                    0,
                ),
                [0, 0, 0, 0],
            ),
            (
                row(
                    "mx-hidden",
                    "kubevirt_vm",
                    "angelscript/mx-hidden",
                    "active",
                    0,
                    0,
                ),
                [0, 0, 0, 0],
            ),
        ]
    }

    #[test]
    fn decide_matches_the_sql_list() {
        for (m, want) in sql_rows() {
            for (perms, want) in [VIC, MGR, SUE, PAT].into_iter().zip(want) {
                assert_eq!(decide(perms, &m), want, "{} for {perms}", m.slug);
            }
        }
    }

    // The staff_caps_for asserts of the same SQL test, verbatim.
    #[test]
    fn staff_caps_for_matches_the_sql_asserts() {
        for (caps, rental, status, view, manage, want) in [
            (1 | 64 | 128, 31, Status::Active, true, false, 0),
            (1 | 64 | 128, 31, Status::Active, true, true, 1 | 64 | 128),
            (255, 0, Status::Active, false, true, 0),
            (255, 0, Status::Retired, true, true, 0),
        ] {
            assert_eq!(staff_caps_for(caps, rental, status, view, manage), want);
        }
    }

    #[test]
    fn caps_are_the_proto_bits() {
        assert_eq!(
            [
                cap::LIST,
                cap::VIEW,
                cap::CONTROL,
                cap::CLIPBOARD,
                cap::AUDIO,
                cap::FILES,
                cap::POWER,
                cap::END_SESSIONS
            ],
            [1, 2, 4, 8, 16, 32, 64, 128]
        );
        assert_eq!(cap::VIEW_STAFF, 31);
    }

    #[test]
    fn rows_this_build_does_not_know_are_refused() {
        let ok = |k, s, c, r, seats| Machine::from_row("m", k, "a/b", s, c, r, seats).is_some();
        assert!(ok("kubevirt_vm", "active", 67, 0, 4));
        assert!(!ok("bare_metal", "active", 67, 0, 4));
        assert!(!ok("kubevirt_vm", "leased", 67, 0, 4));
        assert!(!ok("kubevirt_vm", "Active", 67, 0, 4));
        assert!(!ok("kubevirt_vm", "active", 256 | 3, 0, 4));
        assert!(!ok("kubevirt_vm", "active", -1, 0, 4));
        assert!(!ok("kubevirt_vm", "active", 3, -1, 4));
        assert!(!ok("kubevirt_vm", "active", 3, 0, 0));
    }

    #[test]
    fn allows_one_bit_at_a_time() {
        let m = row(
            "no-input",
            "kubevirt_vm",
            "angelscript/no-input",
            "active",
            67,
            0,
        );
        assert!(allows(VIC, &m, cap::VIEW));
        assert!(!allows(VIC, &m, cap::CONTROL));
        assert!(!allows(VIC, &m, cap::POWER));
        assert!(allows(MGR, &m, cap::POWER));
        assert!(!allows(MGR, &m, cap::CONTROL));
        assert!(!allows(MGR, &m, 0));
        assert!(!allows(MGR, &m, cap::LIST | cap::VIEW));
    }

    #[test]
    fn nothing_is_reachable_until_loaded_or_once_stale() {
        let shared = SharedInventory::default();
        let t0 = Instant::now();
        assert!(!shared.is_loaded(t0));
        assert!(shared.by_slug("windows-builder", t0).is_none());

        shared.store(Inventory::new(sql_rows().into_iter().map(|(m, _)| m)), t0);
        assert!(shared.by_slug("windows-builder", t0).is_some());
        assert!(
            shared
                .by_upstream(Kind::KubevirtVm, "angelscript/windows-builder", t0)
                .is_some()
        );
        assert!(
            shared
                .by_upstream(Kind::KasmWorkspace, "angelscript/windows-builder", t0)
                .is_none()
        );
        assert!(shared.by_slug("nope", t0).is_none());
        assert!(shared.by_slug("mx-rent", t0).is_some());

        shared.failed();
        assert!(
            shared.by_slug("windows-builder", t0).is_some(),
            "staff keep the last copy"
        );
        assert!(
            shared.by_slug("mx-rent", t0).is_none(),
            "a rentable machine does not"
        );

        let later = t0 + STALE_AFTER + Duration::from_secs(1);
        assert!(!shared.is_loaded(later));
        assert!(shared.by_slug("windows-builder", later).is_none());
    }
}
