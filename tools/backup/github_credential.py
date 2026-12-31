"""Provision a scoped backup-host kubeconfig as a GitHub environment secret."""

import base64
import json
import os
import re
import subprocess
import sys
import tempfile
import time
import uuid
from pathlib import Path
from urllib.parse import urlsplit

SECRET = "BACKUP_HOST_GITHUB_KUBECONFIG"
ENVIRONMENT = "backup-host"


class ProvisionError(Exception):
    pass


def command(args, *, data=None, env=None, codes=(0,)):
    try:
        result = subprocess.run(
            args, input=data, stdin=subprocess.DEVNULL if data is None else None,
            stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, env=env, check=False, timeout=120,
        )
    except subprocess.TimeoutExpired as error:
        raise ProvisionError(f"{args[0]} timed out; no credential value was printed") from error
    if result.returncode not in codes:
        raise ProvisionError(f"{args[0]} failed while provisioning; no credential value was printed")
    return result


def obj(args):
    try:
        return json.loads(command(args).stdout)
    except ValueError as error:
        raise ProvisionError(f"{args[0]} did not return valid JSON") from error


def require(condition, message):
    if not condition:
        raise ProvisionError(message)


def github_checks(repo):
    project = obj(["gh", "api", f"repos/{repo}"])
    require(project.get("default_branch") == "main", "the GitHub default branch must be main")
    branch = obj(["gh", "api", f"repos/{repo}/branches/main"])
    require(branch.get("protected") is True, "main must be protected")
    environment = obj(["gh", "api", f"repos/{repo}/environments/{ENVIRONMENT}"])
    policy = environment.get("deployment_branch_policy") or {}
    require(
        policy.get("protected_branches") is True and not policy.get("custom_branch_policies"),
        "backup-host must allow protected branches only",
    )
    for rule in environment.get("protection_rules", []):
        require(
            rule.get("type") not in ("required_reviewers", "wait_timer"),
            "backup-host must not require approval or a wait timer for hourly jobs",
        )
    repository_secrets = obj(["gh", "secret", "list", "--repo", repo, "--json", "name"])
    org_pages = obj([
        "gh", "api", f"repos/{repo}/actions/organization-secrets?per_page=100",
        "--paginate", "--slurp",
    ])
    require(
        all(item.get("name") != SECRET for item in repository_secrets)
        and all(item.get("name") != SECRET for page in org_pages for item in page["secrets"]),
        "the dedicated secret must not exist at repository or organization scope",
    )


def checkout_checks(root, repo):
    origin = command(["git", "remote", "get-url", "origin"]).stdout.strip()
    match = re.fullmatch(r"(?:https://github\.com/|git@github\.com:)([^/]+/[^/]+?)(?:\.git)?", origin)
    require(match is not None and match.group(1).lower() == repo.lower(), "origin must be the requested GitHub repository")
    command(["git", "fetch", "--quiet", "--no-tags", "origin", "refs/heads/main:refs/remotes/origin/main"])
    command(["git", "cat-file", "-e", "origin/main:tools/backup/github_credential.py"])
    changed = command(["git", "diff", "--name-only", "origin/main", "--", "tools/backup"]).stdout.strip()
    require(not changed, "tools/backup must match origin/main before credentials are provisioned")
    require(root.is_dir(), "the checkout root is missing")


def host_access(data):
    rows = json.loads((data / "targets.json").read_text(encoding="utf-8"))["targets"]
    access = [row["access"] for row in rows if row.get("runner") == "BACKUP_RUNNER_HOST"]
    identities = {(a["service_account_namespace"], a["service_account"]) for a in access}
    require(len(identities) == 1, "host rows must use one service account")
    namespace, account = identities.pop()
    require(
        all(isinstance(s, str) and re.fullmatch(r"[a-z0-9][a-z0-9.-]*", s) for s in (namespace, account)),
        "invalid service account identity",
    )
    pods = set()
    for item in access:
        for rule in item["rules"]:
            if "pods/exec" in rule["resources"]:
                for pod in rule["resource_names"]:
                    require(
                        all(isinstance(s, str) and re.fullmatch(r"[a-z0-9][a-z0-9.-]*", s) for s in (rule["namespace"], pod)),
                        "invalid backup reader identity",
                    )
                    pods.add((rule["namespace"], pod))
    require(bool(pods), "host rows must name at least one exec pod")
    return namespace, account, sorted(pods)


def expiration(token, days):
    try:
        part = token.split(".")[1]
        payload = json.loads(base64.urlsafe_b64decode(part + "=" * (-len(part) % 4)))
        expires = int(payload["exp"])
    except (IndexError, ValueError, KeyError, TypeError) as error:
        raise ProvisionError("the cluster returned a token without a valid expiration") from error
    require(expires >= int(time.time()) + (days - 1) * 86400, "the cluster shortened the requested credential lifetime")
    return expires


def can_i(config, *args):
    result = command(["kubectl", "--kubeconfig", str(config), "auth", "can-i", *args], codes=(0, 1))
    answer = result.stdout.strip().lower()
    require(answer in ("yes", "no"), "kubectl did not return a definitive authorization result")
    return result.returncode == 0 and answer == "yes"


def provision():
    repo = os.environ.get("BACKUP_GITHUB_REPO", "")
    require(re.fullmatch(r"[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+", repo) is not None, "set BACKUP_GITHUB_REPO to owner/name")
    url = urlsplit(os.environ.get("BACKUP_HOST_SERVER", ""))
    require(
        url.scheme == "https" and url.hostname and not url.username and not url.password
        and not url.path and not url.query and not url.fragment,
        "BACKUP_HOST_SERVER must be an HTTPS cluster origin",
    )
    try:
        days = int(os.environ.get("BACKUP_CREDENTIAL_DAYS", "90"))
    except ValueError as error:
        raise ProvisionError("BACKUP_CREDENTIAL_DAYS must be 15 to 365") from error
    require(15 <= days <= 365, "BACKUP_CREDENTIAL_DAYS must be 15 to 365")
    root = Path(command(["git", "rev-parse", "--show-toplevel"]).stdout.strip()).resolve()
    raw_data = os.environ.get("BACKUP_DATA_DIR", "")
    require(raw_data and Path(raw_data).is_absolute(), "BACKUP_DATA_DIR must be an absolute private deployment directory")
    data = Path(raw_data).resolve(strict=True)
    require(data != root and root not in data.parents, "deployment data must be outside the checkout")
    targets = (data / "targets.json").resolve(strict=True)
    require(root not in targets.parents, "targets.json must be outside the checkout")
    namespace, account, pods = host_access(data)
    github_checks(repo)
    checkout_checks(root, repo)

    command(["kubectl", "-n", namespace, "get", "serviceaccount", account, "-o", "name"])
    attempt_id = uuid.uuid4().hex
    anchor_doc = {
        "apiVersion": "v1", "kind": "Secret", "type": "Opaque",
        "metadata": {
            "generateName": "backup-github-", "namespace": namespace,
            "labels": {
                "kbve.com/backup-credential": "host-github", "app.kubernetes.io/part-of": "backup",
                "kbve.com/backup-github-attempt": attempt_id,
            },
        },
    }
    print(
        f"Local attempt receipt (candidate anchor only): {attempt_id}\n"
        "This does not prove which credential GitHub holds and cannot authorize revocation.\n"
        "Concurrent or uncertain operations require owner coordination.",
        flush=True,
    )
    anchor = obj_with_input(["kubectl", "create", "-f", "-", "-o", "json"], json.dumps(anchor_doc))
    name = anchor["metadata"]["name"]
    uid = anchor["metadata"]["uid"]
    token = command([
        "kubectl", "-n", namespace, "create", "token", account,
        "--duration", f"{days * 24}h", "--bound-object-kind", "Secret",
        "--bound-object-name", name, "--bound-object-uid", uid,
    ]).stdout.strip()
    expires = expiration(token, days)
    ca = command([
        "kubectl", "-n", namespace, "get", "configmap", "kube-root-ca.crt",
        "-o", r"jsonpath={.data.ca\.crt}",
    ]).stdout
    require(bool(ca), "the cluster returned no CA")
    kubeconfig = {
        "apiVersion": "v1", "kind": "Config", "current-context": account,
        "clusters": [{"name": "kbve", "cluster": {
            "server": url.geturl(), "certificate-authority-data": base64.b64encode(ca.encode()).decode(),
        }}],
        "users": [{"name": account, "user": {"token": token}}],
        "contexts": [{"name": account, "context": {"cluster": "kbve", "user": account, "namespace": namespace}}],
    }
    with tempfile.TemporaryDirectory(prefix="backup-github-credential-") as temp:
        config = Path(temp) / "config"
        config.write_text(json.dumps(kubeconfig), encoding="utf-8")
        config.chmod(0o600)
        for pod_ns, pod in pods:
            phase = command([
                "kubectl", "--kubeconfig", str(config), "-n", pod_ns, "get", "pod", pod,
                "-o", "jsonpath={.status.phase}",
            ]).stdout.strip()
            require(phase == "Running", "a backup reader pod is not running")
            require(can_i(config, "create", f"pods/{pod}", "--subresource=exec", "-n", pod_ns), "the credential cannot exec into a named reader")
            require(not can_i(config, "create", "pods", "--subresource=exec", "-n", pod_ns), "the credential can exec into all pods")
        require(can_i(config, "update", "services/pushgateway:9091", "--subresource=proxy", "-n", "monitoring"), "the credential cannot report backup status")
        command([
            "kubectl", "-n", namespace, "annotate", "secret", name,
            f"kbve.com/backup-github-expires={expires}",
        ])
        command(
            ["gh", "secret", "set", SECRET, "--repo", repo, "--env", ENVIRONMENT],
            data=json.dumps(kubeconfig),
        )
        secrets = obj(["gh", "secret", "list", "--repo", repo, "--env", ENVIRONMENT, "--json", "name"])
        require(any(item.get("name") == SECRET for item in secrets), "GitHub did not confirm the environment secret")
    print("GitHub environment credential stored. Earlier credentials were not revoked.")
    print("Verify a GitHub backup before separately retiring old credentials.")


def obj_with_input(args, data):
    try:
        return json.loads(command(args, data=data).stdout)
    except ValueError as error:
        raise ProvisionError(f"{args[0]} did not return valid JSON") from error


def main():
    os.umask(0o077)
    try:
        provision()
    except (ProvisionError, OSError, KeyError, TypeError, ValueError) as error:
        print(f"Credential setup stopped: {error}", file=sys.stderr)
        print("A newly created cluster anchor may remain; no earlier credentials were revoked.", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
