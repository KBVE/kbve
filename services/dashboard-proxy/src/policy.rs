use axum::http::Method;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Svc {
    Workflows,
    Edge,
    Firecracker,
    FirecrackerNet,
    Argo,
    Grafana,
    Forgejo,
    Cube,
    Vm,
    ChuckRpg,
    Vibeshine,
    Agent,
}

impl Svc {
    pub const ALL: [Svc; 12] = [
        Svc::Workflows,
        Svc::Edge,
        Svc::Firecracker,
        Svc::FirecrackerNet,
        Svc::Argo,
        Svc::Grafana,
        Svc::Forgejo,
        Svc::Cube,
        Svc::Vm,
        Svc::ChuckRpg,
        Svc::Vibeshine,
        Svc::Agent,
    ];

    pub fn slug(self) -> &'static str {
        match self {
            Svc::Workflows => "workflows",
            Svc::Edge => "edge",
            Svc::Firecracker => "firecracker",
            Svc::FirecrackerNet => "firecracker-net",
            Svc::Argo => "argo",
            Svc::Grafana => "grafana",
            Svc::Forgejo => "forgejo",
            Svc::Cube => "cube",
            Svc::Vm => "vm",
            Svc::ChuckRpg => "chuckrpg",
            Svc::Vibeshine => "vibeshine",
            Svc::Agent => "agent",
        }
    }

    pub fn from_slug(slug: &str) -> Option<Self> {
        Svc::ALL.into_iter().find(|s| s.slug() == slug)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Need {
    View,
    Manage,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    BadPath,
    NotFound,
    Method,
}

pub fn is_read(method: &Method) -> bool {
    matches!(*method, Method::GET | Method::HEAD | Method::OPTIONS)
}

/// `rest` is the raw, still percent-encoded path after `/proxy/`. Every rule
/// below reads it by prefix, so anything an upstream could normalise into a
/// different path is refused before a rule sees it.
pub fn clean(rest: &str) -> bool {
    if rest.contains("//") || rest.contains('\\') {
        return false;
    }
    if rest.split('/').any(|seg| seg == "." || seg == "..") {
        return false;
    }
    let lower = rest.to_ascii_lowercase();
    !["%2e", "%2f", "%5c"].iter().any(|enc| lower.contains(enc))
}

pub fn need(svc: Svc, method: &Method, rest: &str) -> Result<Need, Refusal> {
    if !clean(rest) {
        return Err(Refusal::BadPath);
    }
    let by_method = if is_read(method) {
        Need::View
    } else {
        Need::Manage
    };
    Ok(match svc {
        Svc::Workflows => windmill(method, rest),
        Svc::FirecrackerNet => Need::Manage,
        Svc::Grafana if *method == Method::POST && grafana_query(rest) => Need::View,
        Svc::Cube if *method == Method::POST && rest == "load" => Need::View,
        // kbve-web only searches repos here; the admin UI writes through
        // /dashboard/forgejo/api, and the token is read:repository.
        Svc::Forgejo if !is_read(method) => return Err(Refusal::Method),
        Svc::Vm => {
            if !vm_allowed(rest) {
                return Err(Refusal::NotFound);
            }
            by_method
        }
        Svc::Agent if !agent_allowed(rest) => return Err(Refusal::NotFound),
        _ => by_method,
    })
}

/// `/fc/<rest>` as the ctl-net path it forwards to: `public/<name>[/<tail>]`
/// is anonymous and goes to `public-proxy/`, any other `<name>[/<tail>]` is
/// staff and goes to `proxy/`. The flag says which.
pub fn fc(rest: &str) -> Result<(bool, String), &'static str> {
    if !clean(rest) {
        return Err("Invalid path");
    }
    let (public, rest) = match rest.strip_prefix("public/") {
        Some(r) => (true, r),
        None => (false, rest),
    };
    let (name, tail) = rest.split_once('/').unwrap_or((rest, ""));
    if name.is_empty()
        || !name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err("Invalid endpoint name");
    }
    let base = if public { "public-proxy" } else { "proxy" };
    Ok(match tail {
        "" => (public, format!("{base}/{name}")),
        t => (public, format!("{base}/{name}/{t}")),
    })
}

const WINDMILL_READS: [&str; 12] = [
    "scripts/list",
    "scripts/get/",
    "flows/list",
    "flows/get/",
    "jobs/list",
    "jobs/completed/list",
    "jobs/queue/list",
    "jobs_u/completed/get_result_maybe/",
    "jobs_u/completed/get/",
    "jobs_u/get/",
    "jobs_u/getupdate/",
    "jobs_u/get_logs/",
];

const WINDMILL_RUNS: [&str; 4] = [
    "jobs/run/p/",
    "jobs/run/f/",
    "jobs/run_wait_result/p/",
    "jobs/run_wait_result/f/",
];

/// An allowlist rather than a method split: Windmill has GET routes that run
/// or resume jobs, so "read" cannot be told from the verb.
pub fn windmill(method: &Method, rest: &str) -> Need {
    let Some(api) = rest.strip_prefix("api/w/kbve/") else {
        return Need::Manage;
    };
    if is_read(method) && WINDMILL_READS.iter().any(|r| matches_entry(api, r)) {
        return Need::View;
    }
    if *method == Method::POST
        && let Some(runnable) = WINDMILL_RUNS.iter().find_map(|p| api.strip_prefix(p))
        && let Some(name) = runnable.strip_prefix("f/web/")
        && !name.is_empty()
        && !runnable.starts_with("f/web/staff/")
    {
        return Need::View;
    }
    Need::Manage
}

fn matches_entry(api: &str, entry: &str) -> bool {
    if entry.ends_with('/') {
        api.len() > entry.len() && api.starts_with(entry)
    } else {
        api == entry
    }
}

fn grafana_query(rest: &str) -> bool {
    if rest == "api/ds/query" {
        return true;
    }
    let parts: Vec<&str> = rest.split('/').collect();
    matches!(
        parts.as_slice(),
        ["api", "datasources", "proxy", "uid", uid, "api", "v1", "query" | "query_range"]
            if !uid.is_empty()
    )
}

const VM_PREFIXES: [&str; 2] = ["apis/kubevirt.io/v1/", "apis/subresources.kubevirt.io/v1/"];
const KASM_DEPLOYMENTS: &str = "apis/apps/v1/namespaces/kasm/deployments";

fn vm_allowed(rest: &str) -> bool {
    VM_PREFIXES.iter().any(|p| rest.starts_with(p))
        || rest == KASM_DEPLOYMENTS
        || rest
            .strip_prefix(KASM_DEPLOYMENTS)
            .is_some_and(|tail| tail.starts_with('/'))
}

/// The owner's side of kbve-agent's queue; `v1/machine/...` is the machines'
/// own, on their keys, and the shared notes stay off the dashboard.
fn agent_allowed(rest: &str) -> bool {
    let rest = rest.split_once('?').map_or(rest, |(path, _)| path);
    rest == "v1/tasks"
        || rest == "v1/machines"
        || rest == "v1/spend"
        || rest.starts_with("v1/tasks/")
        || rest.starts_with("v1/machines/")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_dashboard_reaches_only_the_owners_side_of_the_queue() {
        let (get, post) = (Method::GET, Method::POST);
        assert_eq!(need(Svc::Agent, &get, "v1/tasks"), Ok(Need::View));
        assert_eq!(need(Svc::Agent, &get, "v1/tasks?limit=20"), Ok(Need::View));
        assert_eq!(need(Svc::Agent, &get, "v1/spend"), Ok(Need::View));
        assert_eq!(need(Svc::Agent, &get, "v1/machines"), Ok(Need::View));
        for p in [
            "v1/tasks/add",
            "v1/tasks/say",
            "v1/machines/add",
            "v1/machines/revoke",
        ] {
            assert_eq!(need(Svc::Agent, &post, p), Ok(Need::Manage), "{p}");
        }
        for p in [
            "v1/machine/take",
            "v1/machine/finish",
            "v1/memory/recall",
            "health",
            "v1/tasksx",
            "v1/machinesx/add",
        ] {
            assert_eq!(need(Svc::Agent, &post, p), Err(Refusal::NotFound), "{p}");
        }
    }

    #[test]
    fn windmill_runs_f_web_with_view_and_the_rest_with_manage() {
        let post = Method::POST;
        let get = Method::GET;
        let w = |m: &Method, p: &str| windmill(m, p);
        assert_eq!(w(&post, "api/w/kbve/jobs/run/p/f/web/poem"), Need::View);
        assert_eq!(w(&post, "api/w/kbve/jobs/run/f/f/web/flow"), Need::View);
        assert_eq!(
            w(&post, "api/w/kbve/jobs/run_wait_result/p/f/web/poem"),
            Need::View
        );
        assert_eq!(w(&post, "api/w/kbve/jobs/run/p/f/web/"), Need::Manage);
        assert_eq!(
            w(&post, "api/w/kbve/jobs/run/p/f/web/staff/deploy"),
            Need::Manage
        );
        assert_eq!(
            w(&post, "api/w/kbve/jobs/run/p/f/discordsh/x"),
            Need::Manage
        );
        assert_eq!(w(&post, "api/w/kbve/jobs/run/p/u/admin/x"), Need::Manage);
        assert_eq!(w(&post, "api/w/kbve/jobs/run/preview"), Need::Manage);
        assert_eq!(w(&post, "api/w/kbve/scripts/create"), Need::Manage);
        assert_eq!(w(&post, "api/w/other/jobs/run/p/f/web/poem"), Need::Manage);
        assert_eq!(
            w(&get, "api/w/kbve/jobs/run_wait_result/p/f/web/poem"),
            Need::Manage,
            "a GET that runs is still a run"
        );
        assert_eq!(
            w(&get, "api/w/kbve/jobs_u/resume/abc/1/sig"),
            Need::Manage,
            "a GET that resumes is still a write"
        );
    }

    #[test]
    fn windmill_reads_kbve_web_makes_need_view() {
        let get = Method::GET;
        for p in [
            "api/w/kbve/scripts/list",
            "api/w/kbve/scripts/get/p/f/web/poem",
            "api/w/kbve/jobs/list",
            "api/w/kbve/jobs_u/completed/get_result_maybe/0192",
        ] {
            assert_eq!(windmill(&get, p), Need::View, "{p}");
        }
        assert_eq!(windmill(&get, "api/w/kbve/scripts/list_more"), Need::Manage);
        assert_eq!(windmill(&get, "api/w/kbve/variables/list"), Need::Manage);
        assert_eq!(windmill(&get, "api/users/whoami"), Need::Manage);
    }

    #[test]
    fn paths_that_normalise_elsewhere_are_refused() {
        for p in [
            "api/w/kbve/jobs/run/p/f/web/../../u/admin/x",
            "api/w/kbve/./scripts/list",
            "a//b",
            "a\\b",
            "api/w/kbve/jobs/run/p/f/web/%2e%2e/x",
            "apis%2Fkubevirt.io",
            "x/%5c",
        ] {
            assert!(!clean(p), "{p}");
            assert_eq!(need(Svc::Edge, &Method::GET, p), Err(Refusal::BadPath));
        }
        assert!(clean("api/w/kbve/scripts/list"));
        assert!(clean(""));
    }

    #[test]
    fn vm_reaches_only_the_kubevirt_and_kasm_reads() {
        let get = Method::GET;
        assert_eq!(
            need(
                Svc::Vm,
                &get,
                "apis/kubevirt.io/v1/namespaces/angelscript/virtualmachines"
            ),
            Ok(Need::View)
        );
        assert_eq!(
            need(
                Svc::Vm,
                &Method::PUT,
                "apis/subresources.kubevirt.io/v1/namespaces/angelscript/virtualmachines/a/start"
            ),
            Ok(Need::Manage)
        );
        assert_eq!(
            need(Svc::Vm, &get, "apis/apps/v1/namespaces/kasm/deployments"),
            Ok(Need::View)
        );
        for p in [
            "api/v1/namespaces/kbve/secrets",
            "apis/apps/v1/namespaces/kasm/deploymentsx",
            "apis/apps/v1/namespaces/kbve/deployments",
            "",
        ] {
            assert_eq!(need(Svc::Vm, &get, p), Err(Refusal::NotFound), "{p}");
        }
    }

    #[test]
    fn reads_by_post_are_named_one_by_one() {
        let post = Method::POST;
        assert_eq!(
            need(
                Svc::Grafana,
                &post,
                "api/datasources/proxy/uid/prom/api/v1/query_range"
            ),
            Ok(Need::View)
        );
        assert_eq!(need(Svc::Grafana, &post, "api/ds/query"), Ok(Need::View));
        assert_eq!(
            need(Svc::Grafana, &post, "api/dashboards/db"),
            Ok(Need::Manage)
        );
        assert_eq!(need(Svc::Cube, &post, "load"), Ok(Need::View));
        assert_eq!(
            need(Svc::Cube, &post, "pre-aggregations/jobs"),
            Ok(Need::Manage)
        );
        assert_eq!(
            need(Svc::FirecrackerNet, &Method::GET, "vm"),
            Ok(Need::Manage)
        );
    }

    #[test]
    fn forgejo_is_read_only() {
        assert_eq!(
            need(Svc::Forgejo, &Method::GET, "api/v1/repos/search"),
            Ok(Need::View)
        );
        for m in [Method::POST, Method::PUT, Method::PATCH, Method::DELETE] {
            assert_eq!(
                need(Svc::Forgejo, &m, "api/v1/repos/kbve/x"),
                Err(Refusal::Method),
                "{m}"
            );
        }
    }

    #[test]
    fn fc_splits_public_from_staff_and_names_one_endpoint() {
        let ok = |p: &str| fc(p).unwrap();
        assert_eq!(ok("app"), (false, "proxy/app".into()));
        assert_eq!(ok("app/api/x"), (false, "proxy/app/api/x".into()));
        assert_eq!(ok("public"), (false, "proxy/public".into()));
        assert_eq!(ok("public/app/"), (true, "public-proxy/app".into()));
        assert_eq!(ok("public/app/a/b"), (true, "public-proxy/app/a/b".into()));
        for bad in ["", "public/", "a.b", "public/a%20b", "public/../app"] {
            assert!(fc(bad).is_err(), "{bad}");
        }
        assert_eq!(fc("app/../x"), Err("Invalid path"));
        assert_eq!(fc("public/"), Err("Invalid endpoint name"));
    }

    #[test]
    fn slugs_round_trip() {
        for s in Svc::ALL {
            assert_eq!(Svc::from_slug(s.slug()), Some(s));
        }
        assert_eq!(Svc::from_slug("kasm"), None);
    }
}
