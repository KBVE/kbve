//! The Vibeshine routes against the machine inventory.

use std::time::Instant;

use jedi::machine_access::{Inventory, Machine, SharedInventory};

use super::*;
use crate::machines::Vibeshine;

fn row(slug: &str, kind: &str, upstream: &str, status: &str, staff: i32) -> Machine {
    Machine::from_row(slug, kind, upstream, status, staff, 0, 4).unwrap()
}

/// win-2-gmktec as 20261214040520 marks it, and hosts this proxy holds no
/// credentials for.
pub fn loaded() -> Arc<SharedInventory> {
    let inv = SharedInventory::default();
    inv.store(
        Inventory::new([
            row(
                "win-2-gmktec",
                "vibeshine_host",
                "vibeshine-config",
                "active",
                223,
            ),
            row("win-3", "vibeshine_host", "vibeshine-win-3", "active", 223),
            row(
                "win-maint",
                "vibeshine_host",
                "vibeshine-maint",
                "maintenance",
                223,
            ),
            row(
                "windows-builder",
                "kubevirt_vm",
                "angelscript/windows-builder",
                "active",
                71,
            ),
        ]),
        Instant::now(),
    );
    Arc::new(inv)
}

pub fn gmktec(inventory: Arc<SharedInventory>) -> Vibeshine {
    Vibeshine {
        inventory,
        slug: "win-2-gmktec".into(),
        secret: "vibeshine-config".into(),
    }
}

fn with(state: Arc<AppState>, machine: Vibeshine) -> Arc<AppState> {
    let Ok(mut state) = Arc::try_unwrap(state) else {
        panic!("the fixture's state is shared");
    };
    state.vibeshine_machine = machine;
    Arc::new(state)
}

const ROUTES: [(&str, &str); 3] = [
    ("GET", "/api/v1/vibeshine/status"),
    ("POST", "/api/v1/vibeshine/webrtc/sessions"),
    ("GET", "/dashboard/vibeshine/proxy/api/apps"),
];

async fn statuses(state: &Arc<AppState>) -> Vec<u16> {
    let manager = bearer(&mint("manager", 3600, SIGNING_PEM));
    let mut got = Vec::new();
    for (method, uri) in ROUTES {
        let r = send(state, method, uri, &[("authorization", &manager)]).await;
        got.push(r.status.as_u16());
    }
    got
}

#[tokio::test]
async fn nothing_reaches_the_host_until_the_inventory_is_loaded() {
    let f = fixture().await;
    let state = with(f.state, gmktec(Arc::new(SharedInventory::default())));
    assert_eq!(statuses(&state).await, [503, 503, 503]);
}

#[tokio::test]
async fn a_host_the_inventory_does_not_tie_to_these_credentials_is_refused() {
    for (slug, secret) in [
        ("nope", "vibeshine-config"),
        ("win-3", "vibeshine-config"),
        ("windows-builder", "angelscript/windows-builder"),
        ("win-2-gmktec", "vibeshine-other"),
    ] {
        let f = fixture().await;
        let machine = Vibeshine {
            inventory: loaded(),
            slug: slug.into(),
            secret: secret.into(),
        };
        let state = with(f.state, machine);
        assert_eq!(statuses(&state).await, [404, 404, 404], "{slug} {secret}");
    }
}

#[tokio::test]
async fn a_host_in_maintenance_is_open_only_to_manage() {
    let f = fixture().await;
    let machine = Vibeshine {
        inventory: loaded(),
        slug: "win-maint".into(),
        secret: "vibeshine-maint".into(),
    };
    let state = with(f.state, machine);
    let viewer = bearer(&mint("viewer", 3600, SIGNING_PEM));
    let r = send(
        &state,
        "GET",
        "/api/v1/vibeshine/status",
        &[("authorization", &viewer)],
    )
    .await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);
    assert_eq!(statuses(&state).await, [200, 200, 200]);
}

#[tokio::test]
async fn staff_who_may_only_end_streams_end_another_s_without_view() {
    let f = fixture().await;
    let inv = SharedInventory::default();
    inv.store(
        Inventory::new([row(
            "win-2-gmktec",
            "vibeshine_host",
            "vibeshine-config",
            "active",
            129,
        )]),
        Instant::now(),
    );
    let state = with(f.state, gmktec(Arc::new(inv)));
    state.vibeshine_sessions.opened(ONE, "someone").unwrap();
    let manager = bearer(&mint("manager", 3600, SIGNING_PEM));
    let one = format!("/api/v1/vibeshine/webrtc/sessions/{ONE}");
    for (method, uri, want) in [
        ("GET", one.clone(), 200),
        ("POST", "/api/v1/vibeshine/webrtc/sessions".to_string(), 403),
        ("DELETE", one.clone(), 403),
        ("DELETE", format!("{one}?force=1"), 200),
    ] {
        let r = send(&state, method, &uri, &[("authorization", &manager)]).await;
        assert_eq!(r.status.as_u16(), want, "{method} {uri}");
    }
}

#[tokio::test]
async fn a_host_that_grants_no_control_opens_no_stream() {
    let f = fixture().await;
    let inv = SharedInventory::default();
    inv.store(
        Inventory::new([row(
            "win-2-gmktec",
            "vibeshine_host",
            "vibeshine-config",
            "active",
            3,
        )]),
        Instant::now(),
    );
    let state = with(f.state, gmktec(Arc::new(inv)));
    assert_eq!(statuses(&state).await, [200, 403, 200]);
}
