"""Run GitHub's backup job using private host configuration and logs."""

import json
import os
import re
import signal
import subprocess
import sys
import tempfile
from pathlib import Path


def github_run_url(env):
    if env.get("GITHUB_ACTIONS") != "true":
        return None
    server = env.get("GITHUB_SERVER_URL", "").rstrip("/")
    repo = env.get("GITHUB_REPOSITORY", "")
    run_id = env.get("GITHUB_RUN_ID", "")
    attempt = env.get("GITHUB_RUN_ATTEMPT", "")
    if not server or not repo or not run_id.isdecimal():
        return None
    url = f"{server}/{repo}/actions/runs/{run_id}"
    return f"{url}/attempts/{attempt}" if attempt.isdecimal() else url


def main():
    os.umask(0o077)
    home = Path.home()
    state = home / ".local/state/kbve-backup"
    state.mkdir(mode=0o700, parents=True, exist_ok=True)
    state.chmod(0o700)
    log_path = state / "github-host.log"
    with log_path.open("a", encoding="utf-8") as log:
        os.chmod(log_path, 0o600)
        try:
            run(home, state, log)
        except Exception as error:
            print(f"backup host: {error}", file=log, flush=True)
            print("Backup failed; see the private host log.", file=sys.stderr)
            return 1
    print("Backup finished; details remain on the host.")
    return 0


def run(home, state, log):
    root = Path.cwd().resolve()
    config_path = home / ".config/kbve/backup-github.json"
    if config_path.stat().st_mode & 0o077:
        raise ValueError("the host configuration must not be accessible to group or others")
    config = json.loads(config_path.read_text(encoding="utf-8"))
    host = config["host"]
    target = config.get("target", "")
    for name in (host, target):
        if name and not re.fullmatch(r"[a-z0-9][a-z0-9-]*", name):
            raise ValueError("invalid host or target")
    if not host:
        raise ValueError("host is empty")
    data = Path(config["data_dir"])
    kubectl = Path(config["kubectl"])
    if not data.is_absolute() or not kubectl.is_absolute():
        raise ValueError("data_dir and kubectl must be absolute")
    data = data.resolve(strict=True)
    if data == root or root in data.parents:
        raise ValueError("deployment inventory must be outside the checkout")
    for name in ("targets.json", "drives.json", "inventory.toml"):
        if not (data / name).is_file():
            raise ValueError("deployment inventory is incomplete")
    if not kubectl.is_file() or not os.access(kubectl, os.X_OK):
        raise ValueError("kubectl is not executable")
    secret = os.environ.pop("BACKUP_HOST_GITHUB_KUBECONFIG", "")
    if not secret:
        raise ValueError("the environment kubeconfig secret is missing")

    binary = root / "target/release/backup"
    report = state / "backup-host-report.json"
    with tempfile.TemporaryDirectory(prefix="kbve-backup-") as temp:
        kubeconfig = Path(temp) / "config"
        kubeconfig.write_text(secret, encoding="utf-8")
        kubeconfig.chmod(0o600)
        del secret
        env = {
            **os.environ,
            "BACKUP_DATA_DIR": str(data),
            "KUBECTL": str(kubectl),
            "KUBECONFIG": str(kubeconfig),
        }
        if not env.get("CI_JOB_URL") and (run_url := github_run_url(env)):
            env["CI_JOB_URL"] = run_url
        command = [str(binary), "run", "--host", host, "--report", str(report)]
        if target:
            command += ["--target", target]
        child = subprocess.Popen(command, env=env, stdout=log, stderr=subprocess.STDOUT, start_new_session=True)
        class Interrupted(Exception):
            pass

        def stop(signum, frame):
            raise Interrupted

        old = {sig: signal.signal(sig, stop) for sig in (signal.SIGINT, signal.SIGTERM)}
        try:
            try:
                code = child.wait(timeout=110 * 60)
            except (subprocess.TimeoutExpired, Interrupted):
                for sig in old:
                    signal.signal(sig, signal.SIG_IGN)
                try:
                    os.killpg(child.pid, signal.SIGTERM)
                except ProcessLookupError:
                    pass
                try:
                    child.wait(timeout=30)
                except subprocess.TimeoutExpired:
                    pass
                try:
                    os.killpg(child.pid, signal.SIGKILL)
                except ProcessLookupError:
                    pass
                child.wait()
                code = 1
            if code:
                for sig in old:
                    signal.signal(sig, signal.SIG_IGN)
                subprocess.run(
                    [str(binary), "post", "--host", host], env=env,
                    stdout=log, stderr=subprocess.STDOUT, timeout=120, check=True,
                )
                raise RuntimeError("backup failed or was interrupted; post hooks were retried")
        finally:
            for sig, handler in old.items():
                signal.signal(sig, handler)


if __name__ == "__main__":
    try:
        sys.exit(main())
    except Exception:
        print("Backup setup failed; check the private runner.", file=sys.stderr)
        sys.exit(1)
