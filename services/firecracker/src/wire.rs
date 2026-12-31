//! The HTTP edge as kbve.vm.v1. Handlers read and answer these messages; the
//! structs in main.rs stay the internal model, and `openapi_matches_the_proto`
//! keeps the ones the OpenAPI document shows in step with the messages.

use kbve_proto::kbve::vm::v1 as wire;

use crate::{
    CreateVmRequest, DeployFcRequest, EndpointHttpConfig, EndpointMetricsSnapshot, EndpointStatus,
    EndpointVisibility, PersistentEndpointInfo, RateLimitConfig, VmInfo, VmResult, VmStatus,
    billing,
};

pub use wire::{
    DeployEndpointRequest, EndpointList, EndpointResponse, VmList, VmQuoteRequest, VmSpec,
};

const VCPU: std::ops::RangeInclusive<u32> = 1..=8;
const MEM_MIB: std::ops::RangeInclusive<u32> = 64..=8192;
const TIMEOUT_MS: std::ops::RangeInclusive<u64> = 1_000..=600_000;

fn within<T: PartialOrd + std::fmt::Display + Copy>(
    what: &str,
    v: T,
    range: &std::ops::RangeInclusive<T>,
) -> Result<T, String> {
    if range.contains(&v) {
        Ok(v)
    } else {
        Err(format!(
            "{what} must be {} to {}",
            range.start(),
            range.end()
        ))
    }
}

fn vcpu(v: Option<u32>) -> Result<u8, String> {
    Ok(within(
        "vcpu_count",
        v.unwrap_or(crate::default_vcpu() as u32),
        &VCPU,
    )? as u8)
}

fn mem(v: Option<u32>) -> Result<u16, String> {
    Ok(within(
        "mem_size_mib",
        v.unwrap_or(crate::default_mem() as u32),
        &MEM_MIB,
    )? as u16)
}

fn env(
    map: std::collections::HashMap<String, String>,
) -> serde_json::Map<String, serde_json::Value> {
    map.into_iter()
        .map(|(k, v)| (k, serde_json::Value::String(v)))
        .collect()
}

impl TryFrom<VmSpec> for CreateVmRequest {
    type Error = String;

    fn try_from(s: VmSpec) -> Result<Self, String> {
        if s.boot_args.is_some() {
            return Err("boot_args is set by the server, not the request".into());
        }
        Ok(Self {
            rootfs: s.rootfs,
            vcpu_count: vcpu(s.vcpu_count)?,
            mem_size_mib: mem(s.mem_size_mib)?,
            timeout_ms: within(
                "timeout_ms",
                s.timeout_ms.unwrap_or(crate::default_timeout()),
                &TIMEOUT_MS,
            )?,
            entrypoint: s.entrypoint,
            env: env(s.env),
            packages: s.packages,
            network: s.network,
        })
    }
}

impl TryFrom<DeployEndpointRequest> for DeployFcRequest {
    type Error = String;

    fn try_from(r: DeployEndpointRequest) -> Result<Self, String> {
        let visibility = match r.visibility.map(wire::EndpointVisibility::try_from) {
            None => EndpointVisibility::default(),
            Some(Ok(wire::EndpointVisibility::Public)) => EndpointVisibility::Public,
            Some(Ok(wire::EndpointVisibility::Staff)) => EndpointVisibility::Staff,
            Some(_) => return Err("visibility must be staff or public".into()),
        };
        Ok(Self {
            name: r.name,
            rootfs: r.rootfs,
            http_port: u16::try_from(r.http_port)
                .ok()
                .filter(|p| *p > 0)
                .ok_or("http_port must be 1 to 65535")?,
            entrypoint: r.entrypoint,
            vcpu_count: vcpu(r.vcpu_count)?,
            mem_size_mib: mem(r.mem_size_mib)?,
            health_path: r.health_path.unwrap_or_else(crate::default_health_path),
            env: env(r.env),
            code: r.code,
            visibility,
            idle_ttl_secs: r.idle_ttl_secs.unwrap_or(0),
            http_config: r
                .http_config
                .map(EndpointHttpConfig::from)
                .unwrap_or_default(),
        })
    }
}

impl From<wire::EndpointHttpConfig> for EndpointHttpConfig {
    fn from(c: wire::EndpointHttpConfig) -> Self {
        let rate = c.rate_limit.unwrap_or_default();
        Self {
            cors_allow_origins: c.cors_allow_origins,
            cors_allow_methods: c.cors_allow_methods,
            cors_allow_headers: c.cors_allow_headers,
            cors_max_age_secs: c.cors_max_age_secs,
            cors_allow_credentials: c.cors_allow_credentials,
            inject_request_headers: c.inject_request_headers,
            rate_limit: RateLimitConfig {
                requests_per_sec: rate.requests_per_sec,
                burst: rate.burst,
            },
        }
    }
}

impl From<&EndpointHttpConfig> for wire::EndpointHttpConfig {
    fn from(c: &EndpointHttpConfig) -> Self {
        Self {
            cors_allow_origins: c.cors_allow_origins.clone(),
            cors_allow_methods: c.cors_allow_methods.clone(),
            cors_allow_headers: c.cors_allow_headers.clone(),
            cors_max_age_secs: c.cors_max_age_secs,
            cors_allow_credentials: c.cors_allow_credentials,
            inject_request_headers: c.inject_request_headers.clone(),
            rate_limit: Some(wire::EndpointRateLimit {
                requests_per_sec: c.rate_limit.requests_per_sec,
                burst: c.rate_limit.burst,
            }),
        }
    }
}

fn vm_status(s: &VmStatus) -> i32 {
    (match s {
        VmStatus::Creating => wire::VmStatus::Creating,
        VmStatus::Running => wire::VmStatus::Running,
        VmStatus::Completed => wire::VmStatus::Completed,
        VmStatus::Failed => wire::VmStatus::Failed,
        VmStatus::Timeout => wire::VmStatus::Timeout,
        VmStatus::Destroyed => wire::VmStatus::Destroyed,
    }) as i32
}

impl From<&VmInfo> for wire::VmInfo {
    fn from(i: &VmInfo) -> Self {
        Self {
            vm_id: i.vm_id.clone(),
            status: vm_status(&i.status),
            rootfs: i.rootfs.clone(),
            vcpu_count: i.vcpu_count.into(),
            mem_size_mib: i.mem_size_mib.into(),
            created_at: i.created_at.clone(),
        }
    }
}

impl From<&VmResult> for wire::VmResult {
    fn from(r: &VmResult) -> Self {
        Self {
            vm_id: r.vm_id.clone(),
            status: vm_status(&r.status),
            exit_code: r.exit_code,
            stdout: r.stdout.clone(),
            stderr: r.stderr.clone(),
            duration_ms: r.duration_ms,
        }
    }
}

pub fn sku(s: billing::Sku) -> String {
    serde_json::to_value(s)
        .ok()
        .and_then(|v| v.as_str().map(String::from))
        .unwrap_or_default()
}

impl From<billing::VmCostBreakdown> for wire::VmCostBreakdown {
    fn from(b: billing::VmCostBreakdown) -> Self {
        Self {
            sku: sku(b.sku),
            upfront: b.upfront,
            credits_per_sec: b.credits_per_sec,
            credits_per_1k_requests: b.credits_per_1k_requests,
            estimated_duration_secs: b.estimated_duration_secs,
            estimated_requests: b.estimated_requests,
            estimated_total: b.estimated_total,
        }
    }
}

impl From<EndpointMetricsSnapshot> for wire::EndpointMetrics {
    fn from(m: EndpointMetricsSnapshot) -> Self {
        Self {
            requests_total: m.requests_total,
            requests_throttled: m.requests_throttled,
            requests_forbidden: m.requests_forbidden,
            upstream_errors: m.upstream_errors,
            bytes_in: m.bytes_in,
            bytes_out: m.bytes_out,
            last_request_age_secs: m.last_request_age_secs,
            accumulated_credits: m.accumulated_credits,
        }
    }
}

impl From<&PersistentEndpointInfo> for wire::PersistentEndpoint {
    fn from(e: &PersistentEndpointInfo) -> Self {
        let status = match e.status {
            EndpointStatus::Pending => wire::EndpointStatus::Pending,
            EndpointStatus::Starting => wire::EndpointStatus::Starting,
            EndpointStatus::Healthy => wire::EndpointStatus::Healthy,
            EndpointStatus::Degraded => wire::EndpointStatus::Degraded,
            EndpointStatus::Stopping => wire::EndpointStatus::Stopping,
        };
        let visibility = match e.visibility {
            EndpointVisibility::Staff => wire::EndpointVisibility::Staff,
            EndpointVisibility::Public => wire::EndpointVisibility::Public,
        };
        Self {
            name: e.name.clone(),
            http_port: e.http_port.into(),
            status: status as i32,
            health_path: e.health_path.clone(),
            rootfs: e.rootfs.clone(),
            entrypoint: e.entrypoint.clone(),
            vcpu_count: e.vcpu_count.into(),
            mem_size_mib: e.mem_size_mib.into(),
            host_ip: e.host_ip.clone(),
            guest_ip: e.guest_ip.clone(),
            tap: e.tap.clone(),
            pid: e.pid,
            uptime_secs: e.uptime_secs,
            visibility: visibility as i32,
            http_config: Some((&e.http_config).into()),
            idle_ttl_secs: e.idle_ttl_secs,
            metrics: Some(e.metrics.into()),
            sku: sku(e.sku),
            credits_per_sec: e.credits_per_sec,
            credits_per_1k_requests: e.credits_per_1k_requests,
        }
    }
}

pub fn endpoint(e: &PersistentEndpointInfo) -> EndpointResponse {
    EndpointResponse {
        endpoint: Some(e.into()),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use serde::Serialize;
    use serde_json::{Value, json};
    use utoipa::OpenApi;
    use utoipa::openapi::{RefOr, schema::Schema};

    use super::*;

    fn keys<T: Default + Serialize>() -> BTreeSet<String> {
        match serde_json::to_value(T::default()).unwrap() {
            Value::Object(m) => m.keys().cloned().collect(),
            _ => unreachable!(),
        }
    }

    #[test]
    fn openapi_matches_the_proto() {
        let spec = crate::openapi::ApiDoc::openapi();
        let schemas = spec.components.unwrap().schemas;
        let props = |name: &str| -> BTreeSet<String> {
            match schemas.get(name) {
                Some(RefOr::T(Schema::Object(o))) => o.properties.keys().cloned().collect(),
                _ => panic!("{name} is not an object schema in the OpenAPI document"),
            }
        };
        let mut vm_spec = keys::<VmSpec>();
        vm_spec.remove("boot_args");
        assert_eq!(props("CreateVmRequest"), vm_spec);
        assert_eq!(props("VmInfo"), keys::<wire::VmInfo>());
        assert_eq!(props("VmResult"), keys::<wire::VmResult>());
        assert_eq!(props("DeployFcRequest"), keys::<DeployEndpointRequest>());
        assert_eq!(
            props("PersistentEndpointInfo"),
            keys::<wire::PersistentEndpoint>()
        );
        assert_eq!(props("QuoteVmRequest"), keys::<VmQuoteRequest>());
        assert_eq!(props("VmCostBreakdown"), keys::<wire::VmCostBreakdown>());
        assert_eq!(
            props("EndpointHttpConfig"),
            keys::<wire::EndpointHttpConfig>()
        );
        assert_eq!(
            props("EndpointMetricsSnapshot"),
            keys::<wire::EndpointMetrics>()
        );
    }

    #[test]
    fn requests_take_the_defaults_and_refuse_out_of_range() {
        let spec: VmSpec =
            serde_json::from_value(json!({"rootfs": "alpine-python", "entrypoint": "/init"}))
                .unwrap();
        let req = CreateVmRequest::try_from(spec.clone()).unwrap();
        assert_eq!(
            (req.vcpu_count, req.mem_size_mib, req.timeout_ms),
            (1, 128, 30_000)
        );
        let big = VmSpec {
            vcpu_count: Some(64),
            ..spec.clone()
        };
        assert!(
            CreateVmRequest::try_from(big)
                .unwrap_err()
                .contains("vcpu_count")
        );
        let short = VmSpec {
            timeout_ms: Some(10),
            ..spec.clone()
        };
        assert!(CreateVmRequest::try_from(short).is_err());
        let kernel_args = VmSpec {
            boot_args: Some("console=ttyS0 init=/bin/sh".into()),
            ..spec
        };
        assert!(
            CreateVmRequest::try_from(kernel_args)
                .unwrap_err()
                .contains("boot_args")
        );

        let deploy: DeployEndpointRequest = serde_json::from_value(json!({
            "name": "hello", "rootfs": "alpine-python-web", "http_port": 8080,
            "entrypoint": "/app.py", "visibility": "public",
            "env": {"A": "1"}, "http_config": {"rate_limit": {"requests_per_sec": 5}}
        }))
        .unwrap();
        let fc = DeployFcRequest::try_from(deploy.clone()).unwrap();
        assert_eq!(fc.visibility, EndpointVisibility::Public);
        assert_eq!(fc.health_path, "/health");
        assert_eq!(fc.http_config.rate_limit.requests_per_sec, 5);
        assert_eq!(fc.env["A"], json!("1"));
        let port = DeployEndpointRequest {
            http_port: 70_000,
            ..deploy
        };
        assert!(DeployFcRequest::try_from(port).is_err());
    }

    #[test]
    fn answers_spell_enums_and_sku_as_before() {
        let info = VmInfo {
            vm_id: "fc-1".into(),
            status: VmStatus::Running,
            rootfs: "alpine-node".into(),
            vcpu_count: 1,
            mem_size_mib: 128,
            created_at: "2026-12-03T00:00:00Z".into(),
        };
        assert_eq!(
            serde_json::to_value(wire::VmInfo::from(&info)).unwrap(),
            serde_json::to_value(&info).unwrap()
        );
        let quote = billing::quote(2, 512, 60, 0);
        assert_eq!(
            serde_json::to_value(wire::VmCostBreakdown::from(quote)).unwrap(),
            serde_json::to_value(quote).unwrap()
        );
    }
}
