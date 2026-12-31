#!/usr/bin/env bash
#
# cluster-parity.sh — diff the local replica against the live primary.
#
# Read-only on both sides, and nothing it reads is a secret: catalog views and
# pg_settings. Compares the `supabase` database's extensions (version and
# schema), the config-file settings, pg_hba and pg_ident as postgres parsed
# them, cron job names, and the attributes of the roles migrations run as.
#
# Expected differences are listed in IGNORE below with the reason; anything
# else in the output is drift. Run after smoke.sh --keep.
set -euo pipefail

NS=${NS:-kilobase}
CLUSTER=${CLUSTER:-supabase-cluster}
LOCAL=${LOCAL:-dbmate-postgres-1}

# ssl and the cert-only hostssl rules for streaming_replica and the pooler
# need TLS the replica does not have. btree_gist sits in `dbmate` on the
# cluster and wherever the search_path put it locally, by the order history
# applied things in. pg_stat_statements is made by supabase's init and not
# yet on the cluster.
IGNORE='setting ssl=|hba hostssl |extension btree_gist |extension pg_stat_statements '

queries=(
"SELECT 'extension '||extname||' '||extversion||' schema='||extnamespace::regnamespace FROM pg_extension"
"SELECT 'setting '||name||'='||setting FROM pg_settings WHERE source = 'configuration file' AND name !~ '^(archive_command|data_directory|hba_file|ident_file|port|listen_addresses|unix_socket_|log_|logging_|restore_command|primary_|cluster_name|recovery_|wal_level|wal_keep_size|wal_log_hints|wal_receiver_|wal_sender_|max_wal_senders|max_replication_slots|hot_standby|full_page_writes|shared_memory_type|dynamic_shared_memory_type|synchronous_|archive_mode|ssl_|lc_|DateStyle|TimeZone|default_text_search_config|max_prepared_transactions|max_locks_per_transaction|idle_replication_slot_timeout|summarize_wal|wal_summary_keep_time)'"
"SELECT 'hba '||type||' '||array_to_string(database,',')||' '||array_to_string(user_name,',')||' '||coalesce(address,'')||' '||auth_method||' '||coalesce(array_to_string(options,','),'') FROM pg_hba_file_rules"
"SELECT 'ident '||map_name||' '||sys_name||' '||pg_username FROM pg_ident_file_mappings"
"SELECT 'cron '||jobname||' '||schedule FROM cron.job"
"SELECT 'auth migration '||max(version)||' count='||count(*) FROM auth.schema_migrations"
"SELECT 'auth column '||table_name||'.'||column_name||' '||data_type||' null='||is_nullable FROM information_schema.columns WHERE table_schema = 'auth' AND table_name IN ('users', 'identities')"
"SELECT 'auth owner '||c.relname||' '||pg_get_userbyid(c.relowner) FROM pg_class c WHERE c.relnamespace = 'auth'::regnamespace AND c.relkind = 'r'"
"SELECT 'role '||rolname||' super='||rolsuper||' createrole='||rolcreaterole||' bypassrls='||rolbypassrls||' login='||rolcanlogin FROM pg_roles WHERE rolname IN ('postgres','supabase_admin','service_role','authenticated','anon','authenticator')"
)

collect() {
    for q in "${queries[@]}"; do "$@" -XAtc "$q" 2>&1 || true; done | sed 's/  */ /g' | sort -u
}

[ "$(docker inspect -f '{{.State.Running}}' "$LOCAL" 2>/dev/null)" = true ] || { echo "$LOCAL is not running; run smoke.sh --keep first" >&2; exit 2; }
primary=$(kubectl -n "$NS" get pods -l "cnpg.io/cluster=$CLUSTER,cnpg.io/instanceRole=primary" -o jsonpath='{.items[0].metadata.name}')
remote=$(mktemp); local_=$(mktemp)
trap 'rm -f "$remote" "$local_"' EXIT
collect kubectl -n "$NS" exec "$primary" -c postgres -- psql -U postgres -d supabase > "$remote"
collect docker exec "$LOCAL" psql -U supabase_admin -d supabase > "$local_"

drift=$(diff "$remote" "$local_" | grep -E '^[<>]' | grep -vE "^[<>] ($IGNORE)" | sed -E 's/^</  cluster only:/; s/^>/  local only:  /' || true)
echo "cluster $primary vs local $LOCAL: $(wc -l < "$remote" | tr -d ' ') facts"
if [ -z "$drift" ]; then echo "PARITY OK"; else echo "$drift"; echo "PARITY DRIFT"; exit 1; fi
