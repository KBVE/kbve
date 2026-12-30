//! firecracker-ctl's JSON, as it answers today, read and written through kbve.vm.v1.

use kbve_proto::kbve::vm::v1::{
    DeployEndpointRequest, EndpointList, EndpointStatus, EndpointVisibility, Machine, MachineCard,
    MachineKind, MachineList, MachineStatus, VmInfo, VmResult, VmSpec, VmStatus,
};
use serde_json::{Value, json};

fn round_trip<T: serde::Serialize + serde::de::DeserializeOwned>(v: Value) -> T {
    let t: T = serde_json::from_value(v.clone()).unwrap();
    assert_eq!(serde_json::to_value(&t).unwrap(), v);
    t
}

#[test]
fn enums_are_their_lowercase_names() {
    let info: VmInfo = round_trip(json!({
        "vm_id": "vm-1", "status": "running", "rootfs": "alpine-python",
        "vcpu_count": 1, "mem_size_mib": 128, "created_at": "2026-12-03T00:00:00Z"
    }));
    assert_eq!(info.status, VmStatus::Running as i32);
    let r: VmResult = round_trip(json!({
        "vm_id": "vm-1", "status": "timeout", "exit_code": -1,
        "stdout": "", "stderr": "killed", "duration_ms": 30000
    }));
    assert_eq!(r.status, VmStatus::Timeout as i32);
    assert!(serde_json::from_value::<VmInfo>(json!({"status": 2})).is_err());
    assert!(serde_json::from_value::<VmResult>(json!({"vm_id": "x", "status": "gone", "exit_code": 0, "stdout": "", "stderr": "", "duration_ms": 0})).is_err());
}

#[test]
fn requests_take_firecrackers_defaults_as_unset() {
    let spec: VmSpec =
        serde_json::from_value(json!({"rootfs": "alpine-node", "entrypoint": "/init"})).unwrap();
    assert_eq!((spec.vcpu_count, spec.network), (None, None));
    assert!(spec.env.is_empty() && spec.packages.is_empty());
    let deploy: DeployEndpointRequest = serde_json::from_value(json!({
        "name": "hello", "rootfs": "alpine-python-web", "http_port": 8080,
        "entrypoint": "/app.py", "visibility": "public",
        "http_config": {"rate_limit": {"requests_per_sec": 5}}
    }))
    .unwrap();
    assert_eq!(deploy.visibility, Some(EndpointVisibility::Public as i32));
    assert_eq!(deploy.http_config.unwrap().rate_limit.unwrap().burst, 0);
    let plain: DeployEndpointRequest = serde_json::from_value(json!({
        "name": "hello", "rootfs": "r", "http_port": 1, "entrypoint": "/e"
    }))
    .unwrap();
    assert_eq!(plain.visibility, None);
}

#[test]
fn an_endpoint_list_reads_back_as_sent() {
    let list: EndpointList = round_trip(json!({
        "endpoints": [{
            "name": "hello", "http_port": 8080, "status": "starting", "health_path": "/health",
            "rootfs": "alpine-python-web", "entrypoint": "/app.py", "vcpu_count": 1,
            "mem_size_mib": 256, "host_ip": "172.18.0.1", "guest_ip": "172.18.0.2",
            "tap": "fc-tap0", "pid": null, "uptime_secs": 12, "visibility": "staff",
            "http_config": {
                "cors_allow_origins": [], "cors_allow_methods": [], "cors_allow_headers": [],
                "cors_max_age_secs": 0, "cors_allow_credentials": false,
                "inject_request_headers": {"x-a": "1"},
                "rate_limit": {"requests_per_sec": 0, "burst": 0}
            },
            "idle_ttl_secs": 0,
            "metrics": {
                "requests_total": 3, "requests_throttled": 0, "requests_forbidden": 0,
                "upstream_errors": 0, "bytes_in": 10, "bytes_out": 20,
                "last_request_age_secs": null, "accumulated_credits": 0
            },
            "sku": "sandbox1", "credits_per_sec": 1, "credits_per_1k_requests": 5
        }],
        "count": 1
    }));
    assert_eq!(list.endpoints[0].status, EndpointStatus::Starting as i32);
}

#[test]
fn a_machine_reads_back_as_the_table_spells_it() {
    let m: Machine = round_trip(json!({
        "id": "019b1a2b3c4d5e6f708192a3b4c5d6e7", "slug": "win-example", "name": "win-example",
        "kind": "vibeshine_host", "status": "active",
        "upstream_ref": "vibeshine-config", "seats": 4, "holds_secrets": true,
        "region": null, "detail": "Windows · Example PC · Vibeshine", "notes": null,
        "created_at": "2026-12-13T00:00:00Z", "updated_at": "2026-12-13T00:00:00Z",
        "staff_caps": 223, "rental_caps": 0
    }));
    assert_eq!(
        (m.kind, m.status, m.staff_caps, m.rental_caps),
        (
            MachineKind::VibeshineHost as i32,
            MachineStatus::Active as i32,
            223,
            0
        )
    );
    let list: MachineList = round_trip(json!({"machines": [{
        "slug": "rent-1", "name": "rent-1", "kind": "kubevirt_vm", "status": "maintenance",
        "seats": 1, "region": "fsn1", "detail": null, "caps": 3
    }]}));
    assert_eq!(list.machines[0].kind, MachineKind::KubevirtVm as i32);
    let old: MachineCard = serde_json::from_value(json!({
        "slug": "x", "name": "x", "kind": "kasm_workspace", "status": "active",
        "seats": 1, "region": null, "detail": null
    }))
    .unwrap();
    assert_eq!(old.caps, 0);
    assert!(
        serde_json::from_value::<MachineCard>(json!({
            "slug": "x", "name": "x", "kind": "unspecified_thing", "status": "active",
            "seats": 1, "region": null, "detail": null, "caps": 0
        }))
        .is_err()
    );
}
