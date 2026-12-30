#!/usr/bin/env python3
"""Writes the test replica's Postgres config to .cluster/, from replica.yaml and what
CNPG adds on its own. kilobase-docker-compose.yml mounts it."""

import pathlib
import secrets

import yaml

HERE = pathlib.Path(__file__).resolve().parent
SETTINGS = HERE / "replica.yaml"
OUT = HERE / ".cluster"

# CNPG's postgresql.conf is initdb's plus `include 'custom.conf'`, and
# custom.conf is these and the cluster's parameters; the image's own
# /etc/postgresql config is never read. Read off the live primary. ssl,
# archiving, logging and replication peers stay out: the replica has no
# certificates, object store, log collector or standbys.
INITDB_SETTINGS = {
    "shared_buffers": "128MB",
    "dynamic_shared_memory_type": "posix",
    "max_wal_size": "1GB",
    "min_wal_size": "80MB",
    "log_timezone": "Etc/UTC",
    "datestyle": "iso, mdy",
    "timezone": "Etc/UTC",
    "lc_messages": "en_US.UTF-8",
    "lc_monetary": "en_US.UTF-8",
    "lc_numeric": "en_US.UTF-8",
    "lc_time": "en_US.UTF-8",
    "default_text_search_config": "pg_catalog.english",
}
CNPG_SETTINGS = {
    "allow_alter_system": "off",
    "full_page_writes": "on",
    "hot_standby": "true",
    "listen_addresses": "*",
    "max_parallel_workers": "32",
    "max_replication_slots": "32",
    "max_worker_processes": "32",
    "port": "5432",
    "restart_after_crash": "false",
    "shared_memory_type": "mmap",
    "wal_keep_size": "512MB",
    "wal_level": "logical",
    "wal_log_hints": "on",
}

# CNPG writes these around the cluster's rules; read off the live primary
# under CNPG 1.30.1. Its hostssl lines for streaming_replica and the pooler
# are cert-only and cannot match without TLS, so they stay out; their ident
# maps are harmless and kept so the files compare equal.
HBA_HEAD = [
    "local all cnpg_metrics_exporter peer map=cnpg_metrics_exporter",
    "local all all peer map=local",
]
HBA_TAIL = ["host all all all scram-sha-256"]
IDENT_HEAD = [
    "local postgres postgres",
    "cnpg_streaming_replica streaming_replica streaming_replica",
    "cnpg_pooler_pgbouncer cnpg_pooler_pgbouncer cnpg_pooler_pgbouncer",
    "cnpg_metrics_exporter postgres cnpg_metrics_exporter",
]


def quote(value):
    return "'" + str(value).replace("'", "''") + "'"


def main():
    pg = yaml.safe_load(SETTINGS.read_text())

    settings = {**INITDB_SETTINGS, **CNPG_SETTINGS}
    settings.update({k: " ".join(str(v).split()) for k, v in pg["parameters"].items()})
    settings["shared_preload_libraries"] = ",".join(pg["shared_preload_libraries"])
    settings["hba_file"] = "/etc/postgresql-cluster/pg_hba.conf"
    settings["ident_file"] = "/etc/postgresql-cluster/pg_ident.conf"

    (OUT / "projected/postgresql-custom").mkdir(parents=True, exist_ok=True)
    header = f"# Rendered from {SETTINGS.name} by cluster-config.py; do not edit.\n"
    (OUT / "postgresql.conf").write_text(header + "".join(f"{k} = {quote(v)}\n" for k, v in settings.items()))
    (OUT / "pg_hba.conf").write_text(header + "\n".join(HBA_HEAD + pg["pg_hba"] + HBA_TAIL) + "\n")
    (OUT / "pg_ident.conf").write_text(header + "\n".join(IDENT_HEAD + pg["pg_ident"]) + "\n")

    script = OUT / "projected/postgresql-custom/pgsodium_getkey.sh"
    script.write_text(pg["pgsodium_getkey"])
    script.chmod(0o755)
    # No trailing newline: the script cats the file and pgsodium rejects one.
    key = OUT / "projected/postgresql-custom/pgsodium_root.key"
    if not key.exists():
        key.write_text(secrets.token_hex(32))
    key.chmod(0o644)

    print(f"rendered {len(settings)} settings, {len(pg['pg_hba'])} hba and {len(pg['pg_ident'])} ident rules -> {OUT}")


if __name__ == "__main__":
    main()
