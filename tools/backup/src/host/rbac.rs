//! The ServiceAccount, Roles and RoleBindings the rows' `access` blocks ask for,
//! as YAML, so access is never wider than the rows.

use kbve_proto::kbve::platform::v1::{AccessRule, BackupRunner, BackupTarget};
use std::collections::BTreeMap;
use std::fmt::Write;

fn list(items: &[String]) -> String {
    let quoted: Vec<String> = items.iter().map(|i| format!("'{i}'")).collect();
    format!("[{}]", quoted.join(", "))
}

/// The account an older install-host made a kubeconfig for. It keeps that
/// setup copying until install-host runs again and deletes it; then drop this. Argo CD
/// neither applies nor prunes a `hook: Skip` object, so self-heal cannot bring it back.
const RETIRING: (&str, &str) = ("backup-host", "backup-host-token");

pub fn yaml(targets: &[BackupTarget]) -> String {
    // service account -> namespace -> rules
    let mut accounts: BTreeMap<(String, String), BTreeMap<String, Vec<AccessRule>>> =
        BTreeMap::new();
    for t in targets.iter().filter(|t| t.runner() == BackupRunner::Host) {
        let Some(a) = &t.access else { continue };
        let roles = accounts
            .entry((
                a.service_account_namespace.clone(),
                a.service_account.clone(),
            ))
            .or_default();
        for r in &a.rules {
            let rules = roles.entry(r.namespace.clone()).or_default();
            if !rules.contains(r) {
                rules.push(r.clone());
            }
        }
    }

    let mut out = String::from(
        "# Generated from the backup rows by `cargo run -p backup -- rbac`; do not edit.\n",
    );
    let (old, old_token) = RETIRING;
    for ((sa_ns, sa), roles) in &accounts {
        let labels = "    labels:\n        app.kubernetes.io/part-of: backup\n";
        let _ = write!(
            out,
            "---\napiVersion: v1\nkind: ServiceAccount\nmetadata:\n    name: {sa}\n    namespace: {sa_ns}\n{labels}\
             ---\n# Retiring: install-host deletes these two once {sa} has replaced them, and Skip\n\
             # keeps Argo CD from making or pruning them.\n\
             apiVersion: v1\nkind: ServiceAccount\nmetadata:\n    name: {old}\n    namespace: {sa_ns}\n{labels}    annotations:\n        argocd.argoproj.io/hook: Skip\n\
             ---\napiVersion: v1\nkind: Secret\ntype: kubernetes.io/service-account-token\nmetadata:\n    name: {old_token}\n    namespace: {sa_ns}\n{labels}    annotations:\n        argocd.argoproj.io/hook: Skip\n        kubernetes.io/service-account.name: {old}\n"
        );
        for (ns, rules) in roles {
            let _ = write!(
                out,
                "---\napiVersion: rbac.authorization.k8s.io/v1\nkind: Role\nmetadata:\n    name: {sa}\n    namespace: {ns}\n{labels}rules:\n"
            );
            for r in rules {
                let _ = writeln!(out, "    - apiGroups: {}", list(&r.api_groups));
                let _ = writeln!(out, "      resources: {}", list(&r.resources));
                let _ = writeln!(out, "      verbs: {}", list(&r.verbs));
                if !r.resource_names.is_empty() {
                    let _ = writeln!(out, "      resourceNames: {}", list(&r.resource_names));
                }
            }
            let _ = write!(
                out,
                "---\napiVersion: rbac.authorization.k8s.io/v1\nkind: RoleBinding\nmetadata:\n    name: {sa}\n    namespace: {ns}\n{labels}\
                 roleRef:\n    apiGroup: rbac.authorization.k8s.io\n    kind: Role\n    name: {sa}\nsubjects:\n    - kind: ServiceAccount\n      name: {sa}\n      namespace: {sa_ns}\n    - kind: ServiceAccount\n      name: {old}\n      namespace: {sa_ns}\n"
            );
        }
    }
    out
}
