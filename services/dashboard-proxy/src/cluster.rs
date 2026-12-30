//! Cluster reads as kbve.platform.v1, answered from Prometheus with fixed queries and Argo CD's applications.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use axum::{
    Json,
    body::Bytes,
    extract::State,
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use kbve_proto::kbve::platform::v1 as wire;
use serde::de::DeserializeOwned;
use serde_json::Value;
use tokio::task::JoinSet;
use tracing::warn;

use crate::app::AppState;
use crate::deployments::applications;
use crate::overlay;
use crate::reads::{Refused, refuse};

#[derive(Clone)]
pub struct Prometheus {
    base: String,
    client: reqwest::Client,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Sample {
    pub labels: HashMap<String, String>,
    pub value: f64,
}

impl Sample {
    fn label(&self, k: &str) -> &str {
        self.labels.get(k).map(String::as_str).unwrap_or("")
    }
}

type Series = (HashMap<String, String>, Vec<wire::ClusterPoint>);

impl Prometheus {
    pub fn new(base: String, client: reqwest::Client) -> Self {
        Self {
            base: base.trim_end_matches('/').to_string(),
            client,
        }
    }

    async fn get(&self, path: &str, params: &[(&str, String)]) -> Result<Value, Refused> {
        let fail = |e: &dyn std::fmt::Display| {
            warn!(error = %e, "prometheus query failed");
            refuse(StatusCode::BAD_GATEWAY, "prometheus query failed")
        };
        let resp = self
            .client
            .get(format!("{}/api/v1/{path}", self.base))
            .query(params)
            .send()
            .await
            .map_err(|e| fail(&e))?;
        if !resp.status().is_success() {
            return Err(fail(&resp.status()));
        }
        let body: Value = resp.json().await.map_err(|e| fail(&e))?;
        body.get("data")
            .and_then(|d| d.get("result"))
            .cloned()
            .ok_or_else(|| fail(&"no data.result"))
    }

    pub async fn instant(&self, query: &str) -> Result<Vec<Sample>, Refused> {
        let result = self.get("query", &[("query", query.to_string())]).await?;
        Ok(parse_vector(&result))
    }

    async fn range(
        &self,
        query: &str,
        start: i64,
        end: i64,
        step: i64,
    ) -> Result<Vec<Series>, Refused> {
        let result = self
            .get(
                "query_range",
                &[
                    ("query", query.to_string()),
                    ("start", start.to_string()),
                    ("end", end.to_string()),
                    ("step", step.to_string()),
                ],
            )
            .await?;
        Ok(parse_matrix(&result))
    }

    /// Every query at once, answers in the order asked.
    async fn many(&self, queries: Vec<String>) -> Result<Vec<Vec<Sample>>, Refused> {
        let mut set = JoinSet::new();
        for (i, q) in queries.into_iter().enumerate() {
            let p = self.clone();
            set.spawn(async move { (i, p.instant(&q).await) });
        }
        let mut out = vec![Vec::new(); set.len()];
        while let Some(joined) = set.join_next().await {
            let (i, r) =
                joined.map_err(|_| refuse(StatusCode::BAD_GATEWAY, "prometheus query failed"))?;
            out[i] = r?;
        }
        Ok(out)
    }
}

fn labels_of(v: &Value) -> HashMap<String, String> {
    v.get("metric")
        .and_then(Value::as_object)
        .map(|m| {
            m.iter()
                .filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_string())))
                .collect()
        })
        .unwrap_or_default()
}

fn number(v: &Value) -> Option<f64> {
    v.get(1)?
        .as_str()?
        .parse::<f64>()
        .ok()
        .filter(|f| f.is_finite())
}

pub fn parse_vector(result: &Value) -> Vec<Sample> {
    result
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|r| {
            Some(Sample {
                labels: labels_of(r),
                value: number(r.get("value")?)?,
            })
        })
        .collect()
}

fn parse_matrix(result: &Value) -> Vec<Series> {
    result
        .as_array()
        .into_iter()
        .flatten()
        .map(|r| {
            let points = r
                .get("values")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|p| {
                    Some(wire::ClusterPoint {
                        t: p.get(0)?.as_f64()? as i64,
                        v: number(p)?,
                    })
                })
                .collect();
            (labels_of(r), points)
        })
        .collect()
}

fn by(samples: &[Sample], label: &str) -> HashMap<String, f64> {
    let mut m = HashMap::new();
    for s in samples {
        *m.entry(s.label(label).to_string()).or_insert(0.0) += s.value;
    }
    m
}

fn at(m: &HashMap<String, f64>, k: &str) -> f64 {
    m.get(k).copied().unwrap_or(0.0)
}

fn bytes(v: f64) -> u64 {
    v.max(0.0).round() as u64
}

fn count(v: f64) -> u32 {
    v.max(0.0).round() as u32
}

/// A Kubernetes name as PromQL may quote it: no dots, so it is also safe inside a pod regex.
pub fn valid_name(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 253
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        && !s.starts_with('-')
        && !s.ends_with('-')
}

/// A pod name as Kubernetes allows it (a DNS-1123 subdomain), dots included.
pub fn valid_pod_name(s: &str) -> bool {
    s.len() <= 253
        && s.split('.').all(|l| {
            !l.is_empty()
                && l.bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
                && !l.starts_with('-')
                && !l.ends_with('-')
        })
}

/// An owner kind as kube-state-metrics labels it: any kind a CRD may declare, whose lowercase is a DNS-1035 label.
pub fn valid_kind(s: &str) -> bool {
    (1..=63).contains(&s.len())
        && s.starts_with(|c: char| c.is_ascii_alphabetic())
        && !s.ends_with('-')
        && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

/// Every pod name a workload's controller can make, for series that outlive any one pod.
/// `None` where a pod can carry any name: an operator's, or one a `ReplicaSet` adopted.
pub fn pod_pattern(kind: &str, name: &str) -> Option<String> {
    let full = literal(name);
    let pattern = match kind {
        "Deployment" => format!("{full}-[a-z0-9]+-[a-z0-9]+"),
        "StatefulSet" => return Some(format!("{full}-[0-9]+")),
        "CronJob" => format!("{full}-[0-9]+-[a-z0-9]+"),
        "DaemonSet" | "Job" => format!("{full}-[a-z0-9]+"),
        "Pod" => return Some(full),
        _ => return None,
    };
    Some(match truncated(name) {
        Some(t) => format!("{pattern}|{t}"),
        None => pattern,
    })
}

/// Kubernetes cuts a generated name's prefix to 58 bytes and adds 5, so a long workload's pods are 63 bytes.
const GENERATED_PREFIX: usize = 58;
const GENERATED_NAME: usize = 63;
/// What a Deployment adds to its name before the cut: a pod-template hash of up to 10 and two hyphens.
const GENERATED_SPAN: usize = 12;

fn truncated(name: &str) -> Option<String> {
    if name.len() + GENERATED_SPAN < GENERATED_PREFIX {
        return None;
    }
    let base = &name[..name.len().min(GENERATED_PREFIX)];
    Some(format!(
        "{}[a-z0-9.-]{{{}}}",
        literal(base),
        GENERATED_NAME - base.len()
    ))
}

/// A name as a PromQL regex literal: `\\.` so the string hands the regex a literal dot.
fn literal(name: &str) -> String {
    name.replace('.', r"\\.")
}

/// The regex a workload's series select its pods by: its pattern, and always the pods it owns now.
pub fn pod_selector(kind: &str, name: &str, pods: &[PodRow]) -> Option<String> {
    let mut alts: Vec<String> = pod_pattern(kind, name).into_iter().collect();
    for pod in pods
        .iter()
        .map(|r| r.pod.name.as_str())
        .filter(|n| valid_pod_name(n))
    {
        let pod = literal(pod);
        if !alts.contains(&pod) {
            alts.push(pod);
        }
    }
    (!alts.is_empty()).then(|| alts.join("|"))
}

const CONTAINERS: &str = r#"container!="",image!="""#;
const RUNNING: &str = r#"(kube_pod_status_phase{phase="Running"} == 1)"#;

async fn read<T: DeserializeOwned>(
    state: &AppState,
    headers: &HeaderMap,
    body: &Bytes,
) -> Result<T, Refused> {
    state
        .gate
        .check_read(headers, "cluster")
        .await
        .map_err(Refused::Denied)?;
    let body: &[u8] = if body.is_empty() { b"{}" } else { body };
    serde_json::from_slice(body)
        .map_err(|e| refuse(StatusCode::BAD_REQUEST, &format!("invalid JSON body: {e}")))
}

fn prometheus(state: &AppState) -> Result<&Prometheus, Refused> {
    state.prometheus.as_ref().ok_or_else(|| {
        refuse(
            StatusCode::SERVICE_UNAVAILABLE,
            "Prometheus proxy not configured",
        )
    })
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

pub async fn overview(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let run = async {
        let _: wire::ClusterOverviewRequest = read(&state, &headers, &body).await?;
        let p = prometheus(&state)?;
        let nic = r#"device=~"(en|eth|eno|ens|enp).*""#;
        let wg = r#"device=~"wg.*""#;
        let q = |s: &str| s.to_string();
        let r = p
            .many(vec![
                q("kube_node_info"),
                q(r#"kube_node_status_capacity{resource="cpu"}"#),
                q(r#"kube_node_status_capacity{resource="memory"}"#),
                q(r#"sum by (instance) (rate(node_cpu_seconds_total{mode!~"idle|iowait|steal"}[5m]))"#),
                q("node_memory_MemTotal_bytes - node_memory_MemAvailable_bytes"),
                q(r#"sum by (instance) (node_filesystem_size_bytes{mountpoint="/var"})"#),
                q(r#"sum by (instance) (node_filesystem_avail_bytes{mountpoint="/var"})"#),
                format!("sum by (instance) (rate(node_network_receive_bytes_total{{{nic}}}[5m]))"),
                format!("sum by (instance) (rate(node_network_transmit_bytes_total{{{nic}}}[5m]))"),
                format!("sum by (instance) (rate(node_network_receive_bytes_total{{{wg}}}[5m]))"),
                format!("sum by (instance) (rate(node_network_transmit_bytes_total{{{wg}}}[5m]))"),
                format!("sum by (node) (kube_pod_info * on (namespace, pod) group_left () {RUNNING})"),
                q("wireguard_latest_handshake_seconds"),
                q("sum by (public_key) (rate(wireguard_received_bytes_total[5m]))"),
                q("sum by (public_key) (rate(wireguard_sent_bytes_total[5m]))"),
                format!("sum by (namespace) (container_memory_working_set_bytes{{{CONTAINERS}}})"),
                format!("sum by (namespace) (rate(container_cpu_usage_seconds_total{{{CONTAINERS}}}[5m]))"),
                format!("sum by (namespace) ({RUNNING})"),
                q(r#"sum by (namespace) (kube_pod_status_ready{condition="true"})"#),
                q("sum by (namespace) (increase(kube_pod_container_status_restarts_total[1h]))"),
                format!(
                    r#"sum by (namespace) (kube_pod_container_resource_requests{{resource="memory"}} * on (namespace, pod) group_left () {RUNNING})"#
                ),
                format!(
                    r#"sum by (namespace) (kube_pod_container_resource_limits{{resource="memory"}} * on (namespace, pod) group_left () {RUNNING})"#
                ),
            ]);
        let (r, firing, apps) = tokio::join!(
            r,
            p.instant(overlay::FIRING),
            applications(&state, overlay::APP_FIELDS),
        );
        let mut o = assemble_overview(&r?, now());
        overlay::join(
            &mut o,
            apps.map_err(overlay::why),
            firing.map_err(overlay::why),
        );
        Ok::<_, Refused>(o)
    };
    match run.await {
        Ok(o) => Json(o).into_response(),
        Err(r) => r.into_response(),
    }
}

/// The overview from the answers to `overview`'s queries, in that order.
pub fn assemble_overview(r: &[Vec<Sample>], generated_at: i64) -> wire::ClusterOverview {
    let host = |instance: &str| {
        instance
            .rsplit_once(':')
            .map_or(instance, |(h, _)| h)
            .to_string()
    };
    let by_host = |s: &[Sample]| -> HashMap<String, f64> {
        let mut m = HashMap::new();
        for x in s {
            *m.entry(host(x.label("instance"))).or_insert(0.0) += x.value;
        }
        m
    };
    let (cpu_cap, mem_cap) = (by(&r[1], "node"), by(&r[2], "node"));
    let (cpu_used, mem_used) = (by_host(&r[3]), by_host(&r[4]));
    let (disk, avail) = (by_host(&r[5]), by_host(&r[6]));
    let (rx, tx, wrx, wtx) = (
        by_host(&r[7]),
        by_host(&r[8]),
        by_host(&r[9]),
        by_host(&r[10]),
    );
    let pods = by(&r[11], "node");

    let mut nodes: Vec<wire::ClusterNode> = r[0]
        .iter()
        .map(|s| {
            let (name, ip) = (s.label("node"), s.label("internal_ip"));
            wire::ClusterNode {
                name: name.into(),
                os_image: s.label("os_image").into(),
                kernel_version: s.label("kernel_version").into(),
                kubelet_version: s.label("kubelet_version").into(),
                internal_ip: ip.into(),
                cpu_cores: at(&cpu_cap, name),
                cpu_used_cores: at(&cpu_used, ip),
                memory_bytes: bytes(at(&mem_cap, name)),
                memory_used_bytes: bytes(at(&mem_used, ip)),
                disk_bytes: bytes(at(&disk, ip)),
                disk_used_bytes: bytes(at(&disk, ip) - at(&avail, ip)),
                pods: count(at(&pods, name)),
                wg_rx_rate: at(&wrx, ip),
                wg_tx_rate: at(&wtx, ip),
                net_rx_rate: at(&rx, ip),
                net_tx_rate: at(&tx, ip),
            }
        })
        .collect();
    nodes.sort_by(|a, b| a.name.cmp(&b.name));

    let (prx, ptx) = (by(&r[13], "public_key"), by(&r[14], "public_key"));
    let mut peers: Vec<wire::ClusterPeer> = r[12]
        .iter()
        .map(|s| {
            let key = s.label("public_key");
            let name = match s.label("friendly_name") {
                "" => key,
                n => n,
            };
            wire::ClusterPeer {
                name: name.into(),
                allowed_ips: s.label("allowed_ips").into(),
                latest_handshake: (s.value > 0.0).then_some(s.value as i64),
                rx_rate: at(&prx, key),
                tx_rate: at(&ptx, key),
            }
        })
        .collect();
    peers.sort_by(|a, b| a.name.cmp(&b.name));

    let cols: Vec<HashMap<String, f64>> = r[15..22].iter().map(|s| by(s, "namespace")).collect();
    let names: std::collections::BTreeSet<&String> = cols.iter().flat_map(|c| c.keys()).collect();
    let namespaces = names
        .into_iter()
        .filter(|n| !n.is_empty())
        .map(|n| wire::ClusterNamespaceUsage {
            name: n.clone(),
            memory_bytes: bytes(at(&cols[0], n)),
            cpu_cores: at(&cols[1], n),
            pods: count(at(&cols[2], n)),
            ready_pods: count(at(&cols[3], n)),
            restarts: count(at(&cols[4], n)),
            memory_request_bytes: bytes(at(&cols[5], n)),
            memory_limit_bytes: bytes(at(&cols[6], n)),
            ..Default::default()
        })
        .collect();
    // A pod too new for a rate has no count either, so one namespace without is no failure.
    let restarts_unread = cols[4].is_empty() && cols[2].values().any(|pods| *pods > 0.0);

    wire::ClusterOverview {
        nodes,
        peers,
        namespaces,
        generated_at,
        restarts_error: restarts_unread.then(|| "no restart counts".into()),
        ..Default::default()
    }
}

/// One pod as the namespace and workload reads see it.
#[derive(Debug, Default, Clone)]
pub struct PodRow {
    pub kind: String,
    pub workload: String,
    pub pod: wire::ClusterPod,
    pub restarts_hour: u32,
    pub memory_request: u64,
    pub memory_limit: u64,
    pub cpu_request: f64,
    pub cpu_limit: f64,
}

fn namespace_queries(ns: &str) -> Vec<String> {
    let sel = format!(r#"namespace="{ns}""#);
    vec![
        format!("kube_pod_info{{{sel}}}"),
        format!("kube_pod_owner{{{sel}}}"),
        format!("kube_replicaset_owner{{{sel}}}"),
        format!("kube_job_owner{{{sel}}}"),
        format!("kube_pod_status_phase{{{sel}}} == 1"),
        format!(r#"kube_pod_status_ready{{{sel},condition="true"}}"#),
        format!("sum by (pod) (kube_pod_container_status_restarts_total{{{sel}}})"),
        format!("sum by (pod) (increase(kube_pod_container_status_restarts_total{{{sel}}}[1h]))"),
        format!("sum by (pod) (container_memory_working_set_bytes{{{sel},{CONTAINERS}}})"),
        format!("sum by (pod) (rate(container_cpu_usage_seconds_total{{{sel},{CONTAINERS}}}[5m]))"),
        format!(
            r#"sum by (pod, resource) (kube_pod_container_resource_requests{{{sel},resource=~"cpu|memory"}})"#
        ),
        format!(
            r#"sum by (pod, resource) (kube_pod_container_resource_limits{{{sel},resource=~"cpu|memory"}})"#
        ),
    ]
}

/// Pods from `namespace_queries`' answers, each tied to the workload that owns it. Finished pods are left out.
pub fn assemble_pods(r: &[Vec<Sample>]) -> Vec<PodRow> {
    let label_map = |s: &[Sample], key: &str, val: &str| -> HashMap<String, (String, String)> {
        s.iter()
            .map(|x| {
                (
                    x.label(key).to_string(),
                    (x.label("owner_kind").to_string(), x.label(val).to_string()),
                )
            })
            .collect()
    };
    let owners = label_map(&r[1], "pod", "owner_name");
    let replicasets = label_map(&r[2], "replicaset", "owner_name");
    let jobs = label_map(&r[3], "job_name", "owner_name");
    let phases: HashMap<&str, &str> = r[4]
        .iter()
        .map(|s| (s.label("pod"), s.label("phase")))
        .collect();
    let ready = by(&r[5], "pod");
    let (restarts, restarts_hour) = (by(&r[6], "pod"), by(&r[7], "pod"));
    let (mem, cpu) = (by(&r[8], "pod"), by(&r[9], "pod"));
    let resource = |s: &[Sample], want: &str| -> HashMap<String, f64> {
        let mut m = HashMap::new();
        for x in s.iter().filter(|x| x.label("resource") == want) {
            *m.entry(x.label("pod").to_string()).or_insert(0.0) += x.value;
        }
        m
    };
    let (req_mem, req_cpu) = (resource(&r[10], "memory"), resource(&r[10], "cpu"));
    let (lim_mem, lim_cpu) = (resource(&r[11], "memory"), resource(&r[11], "cpu"));

    let mut rows: Vec<PodRow> = r[0]
        .iter()
        .filter_map(|s| {
            let name = s.label("pod");
            let phase = phases.get(name).copied().unwrap_or("Unknown");
            if phase == "Succeeded" {
                return None;
            }
            let (kind, workload) = match owners.get(name) {
                Some((k, n)) if k == "ReplicaSet" => match replicasets.get(n) {
                    Some((dk, dn)) if dk == "Deployment" => ("Deployment".into(), dn.clone()),
                    _ => ("ReplicaSet".into(), n.clone()),
                },
                Some((k, n)) if k == "Job" => match jobs.get(n) {
                    Some((ck, cn)) if ck == "CronJob" => ("CronJob".into(), cn.clone()),
                    _ => ("Job".into(), n.clone()),
                },
                Some((k, n)) if !k.is_empty() && k != "<none>" && k != "Node" => {
                    (k.clone(), n.clone())
                }
                _ => ("Pod".into(), name.to_string()),
            };
            Some(PodRow {
                kind,
                workload,
                pod: wire::ClusterPod {
                    name: name.into(),
                    phase: phase.into(),
                    ready: at(&ready, name) > 0.0,
                    restarts: count(at(&restarts, name)),
                    memory_bytes: bytes(at(&mem, name)),
                    cpu_cores: at(&cpu, name),
                    node: s.label("node").into(),
                },
                restarts_hour: count(at(&restarts_hour, name)),
                memory_request: bytes(at(&req_mem, name)),
                memory_limit: bytes(at(&lim_mem, name)),
                cpu_request: at(&req_cpu, name),
                cpu_limit: at(&lim_cpu, name),
            })
        })
        .collect();
    rows.sort_by(|a, b| a.pod.name.cmp(&b.pod.name));
    rows
}

pub fn workloads(rows: &[PodRow]) -> Vec<wire::ClusterWorkloadUsage> {
    let mut m: BTreeMap<(String, String), wire::ClusterWorkloadUsage> = BTreeMap::new();
    for r in rows {
        let w = m
            .entry((r.kind.clone(), r.workload.clone()))
            .or_insert_with(|| wire::ClusterWorkloadUsage {
                kind: r.kind.clone(),
                name: r.workload.clone(),
                ..Default::default()
            });
        w.memory_bytes += r.pod.memory_bytes;
        w.cpu_cores += r.pod.cpu_cores;
        w.pods += 1;
        w.ready_pods += r.pod.ready as u32;
        w.restarts += r.restarts_hour;
        w.memory_request_bytes += r.memory_request;
        w.memory_limit_bytes += r.memory_limit;
        w.cpu_request_cores += r.cpu_request;
        w.cpu_limit_cores += r.cpu_limit;
    }
    let mut out: Vec<_> = m.into_values().collect();
    out.sort_by(|a, b| {
        b.memory_bytes
            .cmp(&a.memory_bytes)
            .then(a.name.cmp(&b.name))
    });
    out
}

fn check_namespace(ns: &str) -> Result<(), Refused> {
    if valid_name(ns) {
        Ok(())
    } else {
        Err(refuse(StatusCode::BAD_REQUEST, "invalid namespace"))
    }
}

pub async fn namespace(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let run = async {
        let req: wire::ClusterNamespaceRequest = read(&state, &headers, &body).await?;
        check_namespace(&req.namespace)?;
        let r = prometheus(&state)?
            .many(namespace_queries(&req.namespace))
            .await?;
        Ok::<_, Refused>(wire::ClusterNamespace {
            workloads: workloads(&assemble_pods(&r)),
            name: req.namespace,
        })
    };
    match run.await {
        Ok(o) => Json(o).into_response(),
        Err(r) => r.into_response(),
    }
}

pub async fn workload(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let run = async {
        let req: wire::ClusterWorkloadRequest = read(&state, &headers, &body).await?;
        check_namespace(&req.namespace)?;
        if !valid_pod_name(&req.name) || !valid_kind(&req.kind) {
            return Err(refuse(StatusCode::BAD_REQUEST, "invalid workload"));
        }
        let p = prometheus(&state)?;
        let minutes = i64::from(req.minutes.unwrap_or(60).clamp(5, 1440));
        let end = now();
        let start = end - minutes * 60;
        let step = (minutes * 60 / 120).max(15);
        let rows: Vec<PodRow> = assemble_pods(&p.many(namespace_queries(&req.namespace)).await?)
            .into_iter()
            .filter(|r| r.kind == req.kind && r.workload == req.name)
            .collect();
        let (memory, cpu, restarts) = match pod_selector(&req.kind, &req.name, &rows) {
            Some(pods) => {
                let sel = format!(
                    r#"namespace="{}",pod=~"{pods}",{CONTAINERS}"#,
                    req.namespace
                );
                let mem_q = format!("sum(container_memory_working_set_bytes{{{sel}}})");
                let cpu_q = format!("sum(rate(container_cpu_usage_seconds_total{{{sel}}}[5m]))");
                let restart_q = format!(
                    r#"sum(increase(kube_pod_container_status_restarts_total{{namespace="{}",pod=~"{pods}"}}[{step}s]))"#,
                    req.namespace
                );
                let (m, c, r) = tokio::join!(
                    p.range(&mem_q, start, end, step),
                    p.range(&cpu_q, start, end, step),
                    p.range(&restart_q, start, end, step),
                );
                (m?, c?, r?)
            }
            None => (Vec::new(), Vec::new(), Vec::new()),
        };
        let series = |s: Vec<Series>| s.into_iter().next().map(|(_, p)| p).unwrap_or_default();
        Ok(wire::ClusterWorkload {
            usage: workloads(&rows).into_iter().next().or_else(|| {
                Some(wire::ClusterWorkloadUsage {
                    kind: req.kind.clone(),
                    name: req.name.clone(),
                    ..Default::default()
                })
            }),
            namespace: req.namespace.clone(),
            pods: rows.into_iter().map(|r| r.pod).collect(),
            memory: series(memory),
            cpu: series(cpu),
            restarts: series(restarts),
        })
    };
    match run.await {
        Ok(o) => Json(o).into_response(),
        Err(r) => r.into_response(),
    }
}
