//! Routes against the machine inventory: unknown and unloaded machines are
//! refused, and each route asks its one MachineCap bit.

use std::time::Instant;

use jedi::machine_access::{Inventory, Machine, SharedInventory};

use super::*;

fn row(slug: &str, kind: &str, upstream: &str, status: &str, staff: i32) -> Machine {
    Machine::from_row(slug, kind, upstream, status, staff, 0, 4).unwrap()
}

/// windows-builder and kasm-vpn as 20261214040520 marks them; watch-only
/// is windows-builder without CONTROL.
pub fn loaded() -> Arc<SharedInventory> {
    let inv = SharedInventory::default();
    inv.store(
        Inventory::new([
            row(
                VM,
                "kubevirt_vm",
                &format!("angelscript/{VM}"),
                "active",
                223,
            ),
            row(
                "stopped",
                "kubevirt_vm",
                "angelscript/stopped",
                "active",
                223,
            ),
            row(
                "windows-builder",
                "kubevirt_vm",
                "angelscript/windows-builder",
                "active",
                71,
            ),
            row(
                "watch-only",
                "kubevirt_vm",
                "angelscript/watch-only",
                "active",
                67,
            ),
            row(
                "mx-maint",
                "kubevirt_vm",
                "angelscript/mx-maint",
                "maintenance",
                255,
            ),
            row(
                "mx-retired",
                "kubevirt_vm",
                "angelscript/mx-retired",
                "retired",
                255,
            ),
            row(
                "unreachable",
                "kubevirt_vm",
                "angelscript/unreachable",
                "active",
                223,
            ),
            row("kasm-vpn", "kasm_workspace", "kasm/kasm-vpn", "active", 95),
        ]),
        Instant::now(),
    );
    Arc::new(inv)
}

async fn status(
    state: &Arc<AppState>,
    who: &str,
    method: &str,
    uri: &str,
    body: Option<Value>,
) -> u16 {
    let auth = bearer(&mint(who, 3600, SIGNING_PEM));
    send(state, method, uri, &[("authorization", &auth)], body)
        .await
        .status
        .as_u16()
}

#[tokio::test]
async fn a_machine_the_inventory_does_not_know_is_refused() {
    let f = fixture().await;
    let take = || Some(json!({"action": "take", "viewer_id": "v"}));
    for (method, uri, body) in [
        ("GET", "/dashboard/vm/vnc-info/nope", None),
        ("GET", "/dashboard/vm/vnc/nope", None),
        ("POST", "/dashboard/vm/vnc-control/nope", take()),
        (
            "PUT",
            "/dashboard/kasm/scale/nope",
            Some(json!({"replicas": 1})),
        ),
        (
            "POST",
            "/dashboard/kasm/launch-url/nope",
            Some(json!({"url": "https://example.com/"})),
        ),
    ] {
        assert_eq!(
            status(&f.state, "manager", method, uri, body).await,
            404,
            "{method} {uri}"
        );
    }
    assert_eq!(f.mock.count("scale:"), 0);
    assert_eq!(f.mock.count("nav:"), 0);
}

#[tokio::test]
async fn nothing_is_reached_until_the_inventory_is_loaded() {
    let f = fixture().await;
    let Ok(mut state) = Arc::try_unwrap(f.state) else {
        panic!("the fixture's state is shared");
    };
    state.machines = Arc::new(SharedInventory::default());
    let state = Arc::new(state);
    for (method, uri, body) in [
        ("GET", format!("/dashboard/vm/vnc-info/{VM}"), None),
        ("GET", "/dashboard/vm/vnc-sessions".into(), None),
        ("GET", "/dashboard/kasm/workspaces".into(), None),
        ("GET", "/dashboard/kasm/proxy/vnc.html".into(), None),
        (
            "PUT",
            "/dashboard/kasm/scale/kasm-vpn".into(),
            Some(json!({"replicas": 1})),
        ),
    ] {
        assert_eq!(
            status(&state, "manager", method, &uri, body).await,
            503,
            "{method} {uri}"
        );
    }
}

#[tokio::test]
async fn each_route_asks_its_own_bit() {
    let f = fixture().await;
    let take = || Some(json!({"action": "take", "viewer_id": "v"}));
    for (who, method, uri, body, want) in [
        (
            "viewer",
            "GET",
            "/dashboard/vm/vnc-info/windows-builder",
            None,
            200,
        ),
        (
            "viewer",
            "POST",
            "/dashboard/vm/vnc-control/watch-only",
            take(),
            403,
        ),
        (
            "manager",
            "POST",
            "/dashboard/vm/vnc-control/watch-only",
            take(),
            403,
        ),
        (
            "viewer",
            "GET",
            "/dashboard/vm/vnc-info/watch-only",
            None,
            200,
        ),
        (
            "viewer",
            "GET",
            "/dashboard/vm/vnc-info/mx-maint",
            None,
            403,
        ),
        (
            "manager",
            "GET",
            "/dashboard/vm/vnc-info/mx-maint",
            None,
            200,
        ),
        (
            "manager",
            "GET",
            "/dashboard/vm/vnc-info/mx-retired",
            None,
            403,
        ),
        (
            "viewer",
            "POST",
            "/dashboard/kasm/launch-url/kasm-vpn",
            Some(json!({"url": "https://example.com/"})),
            200,
        ),
        (
            "manager",
            "PUT",
            "/dashboard/kasm/scale/kasm-vpn",
            Some(json!({"replicas": 1})),
            200,
        ),
    ] {
        assert_eq!(
            status(&f.state, who, method, uri, body).await,
            want,
            "{who} {method} {uri}"
        );
    }
}

async fn opened(state: &Arc<AppState>, machine: &str, who: &str, viewer_id: &str) -> String {
    let path = format!("/dashboard/vm/vnc/{machine}");
    let id = ticket(state, who, &path).await;
    format!("{path}?ticket={id}&viewer_id={viewer_id}")
}

#[tokio::test]
async fn windows_builder_takes_keys_from_view_staff_but_no_paste() {
    let show = Show::new().await;
    let mut a = Watcher::join(
        &show.base,
        &opened(&show.f.state, "windows-builder", "viewer", "a").await,
    )
    .await;
    let info = show.f.state.hub.info("angelscript/windows-builder");
    assert_eq!(info.controller_viewer_id.as_deref(), Some("a"));
    a.say([rfb::CUT_TEXT, 0, 0, 0, 0, 0, 0, 1, b'x']).await;
    a.drained().await;
    a.say(key(1, 0x61)).await;
    show.f.mock.sees("input:", &[&hex(&key(1, 0x61))]).await;
}

#[tokio::test]
async fn a_machine_without_control_shows_its_screen_but_takes_no_input() {
    let show = Show::new().await;
    let mut a = Watcher::join(
        &show.base,
        &opened(&show.f.state, "watch-only", "viewer", "a").await,
    )
    .await;
    a.reads_to(&picture(16, 16, 0xee)).await;
    a.say(key(1, 0x62)).await;
    a.say([rfb::POINTER, 1, 0, 1, 0, 1]).await;
    a.say([rfb::CUT_TEXT, 0, 0, 0, 0, 0, 0, 1, b'x']).await;
    a.drained().await;
    assert_eq!(show.f.mock.count("input:"), 0);

    let info = show.f.state.hub.info("angelscript/watch-only");
    assert_eq!(info.viewers, 1);
    assert_eq!(info.controller_viewer_id, None);
    let auth = bearer(&show.token);
    let r = send(
        &show.f.state,
        "POST",
        "/dashboard/vm/vnc-control/watch-only",
        &[("authorization", &auth)],
        Some(json!({"action": "take", "viewer_id": "a"})),
    )
    .await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);
}

#[test]
fn kasm_sessions_are_listed_under_kasm_vpn() {
    assert_eq!(
        crate::machines::session_ref("kasm::wss://h/websockify"),
        "kasm/kasm-vpn"
    );
    assert_eq!(
        crate::machines::session_ref("angelscript/windows-builder"),
        "angelscript/windows-builder"
    );
}

#[tokio::test]
async fn kasm_launch_hands_out_no_password_without_view() {
    let f = fixture().await;
    let mock = f.mock.clone();
    let Ok(mut state) = Arc::try_unwrap(f.state) else {
        panic!("the fixture's state is shared");
    };
    let auth = bearer(&mint("viewer", 3600, SIGNING_PEM));
    let h = [("authorization", auth.as_str())];
    let uri = "/dashboard/kasm/launch";

    state.machines = Arc::new(SharedInventory::default());
    let state = Arc::new(state);
    let r = send(&state, "GET", uri, &h, None).await;
    assert_eq!(r.status, StatusCode::SERVICE_UNAVAILABLE);

    let Ok(mut state) = Arc::try_unwrap(state) else {
        panic!("the state is shared");
    };
    let inv = SharedInventory::default();
    inv.store(
        Inventory::new([row(
            "kasm-vpn",
            "kasm_workspace",
            "kasm/kasm-vpn",
            "maintenance",
            95,
        )]),
        Instant::now(),
    );
    state.machines = Arc::new(inv);
    let state = Arc::new(state);
    let r = send(&state, "GET", uri, &h, None).await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);
    assert!(header_of(&r.headers, header::SET_COOKIE).is_empty());
    assert_eq!(mock.count("secret"), 0, "no password was read");
}

#[tokio::test]
async fn sessions_and_workspaces_list_only_what_the_caller_may_see() {
    let f = fixture().await;
    let base = serve(router(f.state.clone())).await;
    let m = Watcher::join(&base, &opened(&f.state, VM, "manager", "m").await).await;

    for who in ["viewer", "manager"] {
        let auth = bearer(&mint(who, 3600, SIGNING_PEM));
        let r = send(
            &f.state,
            "GET",
            "/dashboard/vm/vnc-sessions",
            &[("authorization", &auth)],
            None,
        )
        .await;
        assert_eq!(
            r.body["sessions"][0]["vm_key"],
            format!("angelscript/{VM}"),
            "{who}"
        );
        let r = send(
            &f.state,
            "GET",
            "/dashboard/kasm/workspaces",
            &[("authorization", &auth)],
            None,
        )
        .await;
        assert_eq!(r.body["items"][0]["metadata"]["name"], "kasm-vpn", "{who}");
    }
    drop(m);
}

#[tokio::test]
async fn control_of_one_workspace_never_navigates_kasm_vpn() {
    let f = fixture().await;
    let mock = f.mock.clone();
    let Ok(mut state) = Arc::try_unwrap(f.state) else {
        panic!("the fixture's state is shared");
    };
    let inv = SharedInventory::default();
    inv.store(
        Inventory::new([
            row("other", "kasm_workspace", "kasm/other", "active", 255),
            row("kasm-vpn", "kasm_workspace", "kasm/kasm-vpn", "active", 3),
        ]),
        Instant::now(),
    );
    state.machines = Arc::new(inv);
    let state = Arc::new(state);
    let body = || Some(json!({"url": "https://example.com/"}));
    for (uri, want) in [
        ("/dashboard/kasm/launch-url/other", 404),
        ("/dashboard/kasm/launch-url/kasm-vpn", 403),
    ] {
        assert_eq!(
            status(&state, "manager", "POST", uri, body()).await,
            want,
            "{uri}"
        );
    }
    assert_eq!(mock.count("nav:"), 0);
}

/// The fixture with a hub that rechecks its viewers every 100ms.
async fn rechecking() -> (Arc<AppState>, String) {
    let f = fixture().await;
    let Ok(mut state) = Arc::try_unwrap(f.state) else {
        panic!("the fixture's state is shared");
    };
    state.hub = Arc::new(crate::hub::Hub::beating(crate::hub::Beat {
        every: Duration::from_millis(100),
        dead: Duration::from_secs(5),
    }));
    let state = Arc::new(state);
    let base = serve(router(state.clone())).await;
    (state, base)
}

fn regrant(state: &AppState, staff: i32) {
    let vm = row(
        VM,
        "kubevirt_vm",
        &format!("angelscript/{VM}"),
        "active",
        staff,
    );
    state.machines.store(Inventory::new([vm]), Instant::now());
}

#[tokio::test]
async fn an_open_screen_closes_once_its_viewer_may_no_longer_see_it() {
    let (state, base) = rechecking().await;
    let mut w = Watcher::join(&base, &opened(&state, VM, "viewer", "a").await).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(state.hub.list().len(), 1, "kept while allowed");

    regrant(&state, 1);
    let (code, reason) = closing(&mut w.ws).await;
    assert_eq!(code, 1008);
    assert_eq!(reason, "Access to this screen was withdrawn");
    let hub = state.hub.clone();
    until("the withdrawn viewer to leave", || hub.list().is_empty()).await;
}

#[tokio::test]
async fn a_driver_who_loses_control_hands_it_back_but_keeps_watching() {
    let (state, base) = rechecking().await;
    let w = Watcher::join(&base, &opened(&state, VM, "manager", "m").await).await;
    let key = format!("angelscript/{VM}");
    let driver = || state.hub.info(&key).controller_viewer_id;
    assert_eq!(driver().as_deref(), Some("m"));

    regrant(&state, 67);
    until("control to be taken back", || driver().is_none()).await;
    assert_eq!(state.hub.list().len(), 1, "still watching");
    let take = json!({"action": "take", "viewer_id": "m"});
    let uri = format!("/dashboard/vm/vnc-control/{VM}");
    let r = send(
        &state,
        "POST",
        &uri,
        &[(
            "authorization",
            &bearer(&mint("manager", 3600, SIGNING_PEM)),
        )],
        Some(take),
    )
    .await;
    assert_eq!(r.status, StatusCode::FORBIDDEN, "no control bit, no take");
    drop(w);
}
