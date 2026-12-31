//! The Job one task runs as: `clone` and `agent` init containers that never
//! mount the GitLab token, then `publish`, which runs the image's harness.

use std::collections::BTreeMap;

use k8s_openapi::api::batch::v1::{Job, JobSpec};
use k8s_openapi::api::core::v1::{
    Capabilities, Container, EmptyDirVolumeSource, EnvVar, EnvVarSource, KeyToPath,
    PersistentVolumeClaimVolumeSource, PodSecurityContext, PodSpec, PodTemplateSpec,
    ResourceRequirements, SeccompProfile, SecretKeySelector, SecretVolumeSource, SecurityContext,
    Volume, VolumeMount,
};
use k8s_openapi::apimachinery::pkg::api::resource::Quantity;
use k8s_openapi::apimachinery::pkg::apis::meta::v1::ObjectMeta;
use serde::Deserialize;

const HARNESS: &str = "/opt/agentic/tools";
const WORK: &str = "/work";
const REPO: &str = "/work/repo";
const STATE: &str = "/work/state";
const CACHE: &str = "/cache";
const TOKEN_DIR: &str = "/var/run/secrets/gitlab";
const UID: i64 = 1000;
const PROMPT_MAX: usize = 64 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Engine {
    Claude,
    OpenRouter,
}

impl Engine {
    fn name(self) -> &'static str {
        match self {
            Engine::Claude => "claude",
            Engine::OpenRouter => "openrouter",
        }
    }

    fn key_var(self) -> &'static str {
        match self {
            Engine::Claude => "ANTHROPIC_API_KEY",
            Engine::OpenRouter => "OPENROUTER_API_KEY",
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct Task {
    pub slug: String,
    pub prompt: String,
    pub check: Option<String>,
    pub engine: Engine,
    pub model: Option<String>,
    pub budget_usd: f64,
    #[serde(default = "origin_main")]
    pub base: String,
    #[serde(default)]
    pub allow: Vec<String>,
    #[serde(default)]
    pub open_mr: bool,
    #[serde(default = "turn_secs")]
    pub timeout_secs: u32,
}

fn origin_main() -> String {
    "origin/main".into()
}

fn turn_secs() -> u32 {
    1800
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SecretRef {
    pub name: String,
    pub key: String,
}

/// How every task's Job is shaped; set once from the service's config.
#[derive(Debug, Clone)]
pub struct Runner {
    pub namespace: String,
    pub image: String,
    pub repo_url: String,
    pub cache_claim: String,
    pub gitlab_token: SecretRef,
    /// The engine proxy; `None` sends the CLI to the vendor with the key it is given.
    pub engine_url: Option<String>,
    /// Commands a task may add to the harness's list; anything else is dropped.
    pub allow: Vec<String>,
    pub cpu: String,
    pub memory: String,
    pub scratch: String,
    pub max_timeout_secs: u32,
    pub deadline_margin_secs: u32,
    pub ttl_secs: i32,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Invalid {
    Id,
    Slug,
    Prompt,
    Base,
    Model,
    Budget,
    Timeout,
}

impl Task {
    pub fn validate(&self, runner: &Runner) -> Result<(), Invalid> {
        if !is_slug(&self.slug, 48) {
            return Err(Invalid::Slug);
        }
        if self.prompt.trim().is_empty() || self.prompt.len() > PROMPT_MAX {
            return Err(Invalid::Prompt);
        }
        if !is_ref(&self.base) {
            return Err(Invalid::Base);
        }
        if self.model.as_deref().is_some_and(|m| !is_ref(m)) {
            return Err(Invalid::Model);
        }
        if !(self.budget_usd.is_finite() && self.budget_usd > 0.0) {
            return Err(Invalid::Budget);
        }
        if self.timeout_secs == 0 || self.timeout_secs > runner.max_timeout_secs {
            return Err(Invalid::Timeout);
        }
        Ok(())
    }
}

fn is_slug(s: &str, max: usize) -> bool {
    !s.is_empty()
        && s.len() <= max
        && !s.starts_with('-')
        && !s.ends_with('-')
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

fn is_ref(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 128
        && !s.starts_with('-')
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"/._:-".contains(&b))
}

/// The Job for task `id`. `engine_token` is the key the agent authenticates with.
pub fn job(
    id: &str,
    task: &Task,
    engine_token: &SecretRef,
    runner: &Runner,
) -> Result<Job, Invalid> {
    if !is_slug(id, 40) {
        return Err(Invalid::Id);
    }
    task.validate(runner)?;
    let script = format!("{HARNESS}/{0}/{0}.py", task.engine.name());

    let labels = BTreeMap::from([
        (
            "app.kubernetes.io/name".to_owned(),
            "kbve-agent-task".to_owned(),
        ),
        ("kbve.com/agent-task".to_owned(), id.to_owned()),
    ]);
    let pod = PodSpec {
        automount_service_account_token: Some(false),
        enable_service_links: Some(false),
        restart_policy: Some("Never".into()),
        security_context: Some(PodSecurityContext {
            run_as_non_root: Some(true),
            run_as_user: Some(UID),
            run_as_group: Some(UID),
            fs_group: Some(UID),
            seccomp_profile: Some(SeccompProfile {
                type_: "RuntimeDefault".into(),
                ..Default::default()
            }),
            ..Default::default()
        }),
        init_containers: Some(vec![
            clone_container(runner),
            agent_container(task, &script, engine_token, runner),
        ]),
        containers: vec![publish_container(task, &script, runner)],
        volumes: Some(volumes(task, runner)),
        ..Default::default()
    };

    Ok(Job {
        metadata: ObjectMeta {
            name: Some(format!("agent-task-{id}")),
            namespace: Some(runner.namespace.clone()),
            labels: Some(labels.clone()),
            ..Default::default()
        },
        spec: Some(JobSpec {
            backoff_limit: Some(0),
            active_deadline_seconds: Some(
                i64::from(task.timeout_secs) + i64::from(runner.deadline_margin_secs),
            ),
            ttl_seconds_after_finished: Some(runner.ttl_secs),
            template: PodTemplateSpec {
                metadata: Some(ObjectMeta {
                    labels: Some(labels),
                    ..Default::default()
                }),
                spec: Some(pod),
            },
            ..Default::default()
        }),
        status: None,
    })
}

fn clone_container(runner: &Runner) -> Container {
    Container {
        name: "clone".into(),
        command: Some(strings(&[
            "sh",
            "-c",
            r#"mkdir -p "$HOME" "$TMPDIR" && exec git clone --filter=blob:none -- "$1" "$2""#,
            "clone",
            &runner.repo_url,
            REPO,
        ])),
        env: Some(base_env()),
        volume_mounts: Some(vec![mount("work", WORK)]),
        ..hardened(runner)
    }
}

fn agent_container(task: &Task, script: &str, token: &SecretRef, runner: &Runner) -> Container {
    let mut args = strings(&["python3", script, "run", "--base", &task.base]);
    if let Some(model) = &task.model {
        args.extend(strings(&["--model", model]));
    }
    if let Some(check) = &task.check {
        args.extend(strings(&["--check", check]));
    }
    args.extend(strings(&[
        "--budget",
        &task.budget_usd.to_string(),
        "--timeout",
        &task.timeout_secs.to_string(),
    ]));
    for extra in task.allow.iter().filter(|a| runner.allow.contains(a)) {
        args.extend(strings(&["--allow", extra]));
    }
    if task.engine == Engine::OpenRouter {
        args.push("--paid".into());
    }
    args.extend(strings(&["--", &task.slug, &task.prompt]));

    let mut env = harness_env();
    env.extend([
        var("AGENTIC_SPEND", "server"),
        var("AGENTIC_MIN_FREE_GB", "0"),
        var("CARGO_HOME", &format!("{CACHE}/cargo")),
        var("SCCACHE_DIR", &format!("{CACHE}/sccache")),
        EnvVar {
            name: task.engine.key_var().into(),
            value_from: Some(EnvVarSource {
                secret_key_ref: Some(SecretKeySelector {
                    name: token.name.clone(),
                    key: token.key.clone(),
                    optional: Some(false),
                }),
                ..Default::default()
            }),
            ..Default::default()
        },
    ]);
    if let Some(url) = &runner.engine_url {
        env.push(var("ANTHROPIC_BASE_URL", url));
    }

    Container {
        name: "agent".into(),
        command: Some(args),
        working_dir: Some(REPO.into()),
        env: Some(env),
        volume_mounts: Some(vec![mount("work", WORK), mount("cache", CACHE)]),
        ..hardened(runner)
    }
}

fn publish_container(task: &Task, script: &str, runner: &Runner) -> Container {
    let mut env = harness_env();
    let mut mounts = vec![mount("work", WORK)];
    let command = if task.open_mr {
        env.push(var(
            "AGENTIC_WORKER_TOKEN_FILE",
            &format!("{TOKEN_DIR}/token"),
        ));
        mounts.push(VolumeMount {
            read_only: Some(true),
            ..mount("gitlab-token", TOKEN_DIR)
        });
        strings(&["python3", script, "mr", &task.slug])
    } else {
        strings(&["python3", script, "show", &task.slug])
    };
    Container {
        name: "publish".into(),
        command: Some(command),
        working_dir: Some(REPO.into()),
        env: Some(env),
        volume_mounts: Some(mounts),
        ..hardened(runner)
    }
}

fn volumes(task: &Task, runner: &Runner) -> Vec<Volume> {
    let mut out = vec![
        Volume {
            name: "work".into(),
            empty_dir: Some(EmptyDirVolumeSource {
                medium: Some("Memory".into()),
                size_limit: Some(Quantity(runner.scratch.clone())),
            }),
            ..Default::default()
        },
        Volume {
            name: "cache".into(),
            persistent_volume_claim: Some(PersistentVolumeClaimVolumeSource {
                claim_name: runner.cache_claim.clone(),
                read_only: Some(false),
            }),
            ..Default::default()
        },
    ];
    if task.open_mr {
        out.push(Volume {
            name: "gitlab-token".into(),
            secret: Some(SecretVolumeSource {
                secret_name: Some(runner.gitlab_token.name.clone()),
                items: Some(vec![KeyToPath {
                    key: runner.gitlab_token.key.clone(),
                    path: "token".into(),
                    mode: None,
                }]),
                default_mode: Some(0o440),
                optional: Some(false),
            }),
            ..Default::default()
        });
    }
    out
}

fn hardened(runner: &Runner) -> Container {
    let size = BTreeMap::from([
        ("cpu".to_owned(), Quantity(runner.cpu.clone())),
        ("memory".to_owned(), Quantity(runner.memory.clone())),
    ]);
    Container {
        image: Some(runner.image.clone()),
        image_pull_policy: Some("IfNotPresent".into()),
        resources: Some(ResourceRequirements {
            requests: Some(size.clone()),
            limits: Some(size),
            ..Default::default()
        }),
        security_context: Some(SecurityContext {
            allow_privilege_escalation: Some(false),
            read_only_root_filesystem: Some(true),
            capabilities: Some(Capabilities {
                drop: Some(vec!["ALL".into()]),
                ..Default::default()
            }),
            ..Default::default()
        }),
        ..Default::default()
    }
}

fn base_env() -> Vec<EnvVar> {
    vec![
        var("HOME", &format!("{WORK}/home")),
        var("TMPDIR", &format!("{WORK}/tmp")),
        var("KBVE_AGENT_ROLE", "worker"),
    ]
}

fn harness_env() -> Vec<EnvVar> {
    let mut env = base_env();
    env.extend([var("AGENTIC_REPO", REPO), var("AGENTIC_STATE_DIR", STATE)]);
    env
}

fn var(name: &str, value: &str) -> EnvVar {
    EnvVar {
        name: name.into(),
        value: Some(value.into()),
        ..Default::default()
    }
}

fn mount(name: &str, path: &str) -> VolumeMount {
    VolumeMount {
        name: name.into(),
        mount_path: path.into(),
        ..Default::default()
    }
}

fn strings(parts: &[&str]) -> Vec<String> {
    parts.iter().map(|s| (*s).to_owned()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn runner() -> Runner {
        Runner {
            namespace: "agent".into(),
            image: "ghcr.io/kbve/agent-runner:0.1.0".into(),
            repo_url: "https://git.example/kbve/workspace.git".into(),
            cache_claim: "agent-rust-cache".into(),
            gitlab_token: SecretRef {
                name: "kbve-agent-gitlab-token".into(),
                key: "token".into(),
            },
            engine_url: Some("http://agent.agent.svc/v1/engine".into()),
            allow: vec!["pnpm vitest".into()],
            cpu: "12".into(),
            memory: "64Gi".into(),
            scratch: "48Gi".into(),
            max_timeout_secs: 7200,
            deadline_margin_secs: 900,
            ttl_secs: 3600,
        }
    }

    fn task() -> Task {
        Task {
            slug: "fix-thing".into(),
            prompt: "--fix the thing".into(),
            check: Some("cargo test -p kbve-agent".into()),
            engine: Engine::Claude,
            model: Some("claude-opus-5-5".into()),
            budget_usd: 2.5,
            base: "origin/main".into(),
            allow: vec!["pnpm vitest".into(), "curl".into()],
            open_mr: true,
            timeout_secs: 1800,
        }
    }

    fn token() -> SecretRef {
        SecretRef {
            name: "agent-task-t1".into(),
            key: "token".into(),
        }
    }

    fn pod(task: &Task) -> PodSpec {
        job("t1", task, &token(), &runner())
            .unwrap()
            .spec
            .unwrap()
            .template
            .spec
            .unwrap()
    }

    fn all(pod: &PodSpec) -> Vec<&Container> {
        pod.init_containers
            .iter()
            .flatten()
            .chain(&pod.containers)
            .collect()
    }

    fn by_name<'a>(pod: &'a PodSpec, name: &str) -> &'a Container {
        all(pod).into_iter().find(|c| c.name == name).unwrap()
    }

    fn env<'a>(c: &'a Container, name: &str) -> Option<&'a EnvVar> {
        c.env.iter().flatten().find(|e| e.name == name)
    }

    fn mounts(c: &Container) -> Vec<&str> {
        c.volume_mounts
            .iter()
            .flatten()
            .map(|m| m.name.as_str())
            .collect()
    }

    #[test]
    fn only_publish_mounts_the_gitlab_token() {
        let pod = pod(&task());
        assert_eq!(pod.containers.len(), 1);
        assert_eq!(pod.containers[0].name, "publish");
        assert!(mounts(&pod.containers[0]).contains(&"gitlab-token"));
        assert_eq!(
            env(&pod.containers[0], "AGENTIC_WORKER_TOKEN_FILE").and_then(|e| e.value.as_deref()),
            Some("/var/run/secrets/gitlab/token")
        );
        for c in pod.init_containers.iter().flatten() {
            assert!(!mounts(c).contains(&"gitlab-token"), "{}", c.name);
            assert!(env(c, "AGENTIC_WORKER_TOKEN_FILE").is_none());
        }
    }

    #[test]
    fn the_engine_key_reaches_only_the_agent() {
        let pod = pod(&task());
        let key = env(by_name(&pod, "agent"), "ANTHROPIC_API_KEY").unwrap();
        let from = key.value_from.as_ref().unwrap().secret_key_ref.as_ref();
        assert_eq!(from.map(|s| s.name.as_str()), Some("agent-task-t1"));
        assert!(key.value.is_none());
        for name in ["clone", "publish"] {
            let c = by_name(&pod, name);
            assert!(env(c, "ANTHROPIC_API_KEY").is_none());
            assert!(env(c, "ANTHROPIC_BASE_URL").is_none());
        }
    }

    #[test]
    fn no_container_takes_a_whole_secret_as_env() {
        let pod = pod(&task());
        for c in all(&pod) {
            assert!(c.env_from.is_none(), "{}", c.name);
        }
    }

    #[test]
    fn without_an_mr_nothing_holds_the_token() {
        let task = Task {
            open_mr: false,
            ..task()
        };
        let pod = pod(&task);
        assert!(
            pod.volumes
                .iter()
                .flatten()
                .all(|v| v.name != "gitlab-token")
        );
        let publish = by_name(&pod, "publish");
        assert!(publish.command.as_ref().unwrap().contains(&"show".into()));
    }

    #[test]
    fn the_pod_is_non_root_with_no_service_account_token() {
        let pod = pod(&task());
        assert_eq!(pod.automount_service_account_token, Some(false));
        assert_eq!(pod.restart_policy.as_deref(), Some("Never"));
        let sc = pod.security_context.as_ref().unwrap();
        assert_eq!(sc.run_as_non_root, Some(true));
        for c in all(&pod) {
            let sc = c.security_context.as_ref().unwrap();
            assert_eq!(sc.read_only_root_filesystem, Some(true), "{}", c.name);
            assert_eq!(sc.allow_privilege_escalation, Some(false), "{}", c.name);
            assert_eq!(
                sc.capabilities.as_ref().unwrap().drop,
                Some(vec!["ALL".into()])
            );
        }
    }

    #[test]
    fn the_checkout_is_tmpfs_and_the_cache_a_claim() {
        let pod = pod(&task());
        let vols = pod.volumes.unwrap();
        let work = vols.iter().find(|v| v.name == "work").unwrap();
        let tmpfs = work.empty_dir.as_ref().unwrap();
        assert_eq!(tmpfs.medium.as_deref(), Some("Memory"));
        assert_eq!(tmpfs.size_limit, Some(Quantity("48Gi".into())));
        let cache = vols.iter().find(|v| v.name == "cache").unwrap();
        assert_eq!(
            cache.persistent_volume_claim.as_ref().unwrap().claim_name,
            "agent-rust-cache"
        );
    }

    #[test]
    fn the_job_never_retries_and_dies_past_its_deadline() {
        let job = job("t1", &task(), &token(), &runner()).unwrap();
        assert_eq!(job.metadata.name.as_deref(), Some("agent-task-t1"));
        assert_eq!(job.metadata.namespace.as_deref(), Some("agent"));
        let spec = job.spec.unwrap();
        assert_eq!(spec.backoff_limit, Some(0));
        assert_eq!(spec.active_deadline_seconds, Some(1800 + 900));
        assert_eq!(spec.ttl_seconds_after_finished, Some(3600));
    }

    #[test]
    fn the_agent_runs_the_image_harness_with_server_spend() {
        let pod = pod(&task());
        let agent = by_name(&pod, "agent");
        let cmd = agent.command.as_ref().unwrap();
        assert_eq!(cmd[1], "/opt/agentic/tools/claude/claude.py");
        assert_eq!(cmd[2], "run");
        let tail = &cmd[cmd.len() - 3..];
        assert_eq!(tail, ["--", "fix-thing", "--fix the thing"]);
        assert_eq!(
            env(agent, "AGENTIC_SPEND").and_then(|e| e.value.as_deref()),
            Some("server")
        );
        assert_eq!(agent.working_dir.as_deref(), Some("/work/repo"));
    }

    #[test]
    fn a_task_cannot_allow_what_the_server_does_not() {
        let pod = pod(&task());
        let cmd = by_name(&pod, "agent").command.clone().unwrap();
        let allowed: Vec<_> = cmd
            .windows(2)
            .filter(|w| w[0] == "--allow")
            .map(|w| w[1].as_str())
            .collect();
        assert_eq!(allowed, ["pnpm vitest"]);
    }

    #[test]
    fn openrouter_reads_its_own_key_var() {
        let task = Task {
            engine: Engine::OpenRouter,
            ..task()
        };
        let pod = pod(&task);
        let agent = by_name(&pod, "agent");
        assert!(env(agent, "OPENROUTER_API_KEY").is_some());
        assert!(env(agent, "ANTHROPIC_API_KEY").is_none());
        assert!(agent.command.as_ref().unwrap().contains(&"--paid".into()));
    }

    #[test]
    fn bad_input_builds_no_job() {
        let r = runner();
        let bad = |t: Task| job("t1", &t, &token(), &r).unwrap_err();
        assert_eq!(
            bad(Task {
                slug: "Up/../x".into(),
                ..task()
            }),
            Invalid::Slug
        );
        assert_eq!(
            bad(Task {
                base: "--upload-pack=x".into(),
                ..task()
            }),
            Invalid::Base
        );
        assert_eq!(
            bad(Task {
                prompt: " ".into(),
                ..task()
            }),
            Invalid::Prompt
        );
        assert_eq!(
            bad(Task {
                budget_usd: f64::NAN,
                ..task()
            }),
            Invalid::Budget
        );
        assert_eq!(
            bad(Task {
                timeout_secs: 7201,
                ..task()
            }),
            Invalid::Timeout
        );
        assert_eq!(job("T_1", &task(), &token(), &r).unwrap_err(), Invalid::Id);
    }
}
