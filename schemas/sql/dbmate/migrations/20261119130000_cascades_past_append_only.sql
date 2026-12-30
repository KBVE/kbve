-- migrate:up

-- Round 4 of docs/plans/sql-migration-audit: two append-only tables whose
-- guards also refused the deletes their own foreign keys cascade.

-- Permadeath: service_delete_profile deletes the profile, the FK cascades to
-- discordsh.dungeon_runs, and the append-only trigger raised, so no player
-- who had ever finished a run could be wiped. A delete that arrives by that
-- cascade (pg_trigger_depth() > 1: the RI action is itself a trigger) goes
-- through; any direct DELETE or UPDATE of a run is still refused.
CREATE OR REPLACE FUNCTION discordsh.trg_dungeon_runs_append_only()
RETURNS trigger
LANGUAGE plpgsql
SET search_path = ''
AS $$
BEGIN
    IF TG_OP = 'DELETE' AND pg_catalog.pg_trigger_depth() > 1 THEN
        RETURN OLD;
    END IF;
    RAISE EXCEPTION 'discordsh.dungeon_runs is append-only'
        USING ERRCODE = '23514';
END;
$$;

-- staff.audit_log: target_id cascaded and actor_id was set null on a user's
-- deletion, both of which the append-only trigger refused, so any account
-- that had ever been a staff target or actor could not be deleted. An audit
-- log should outlive the accounts it names, so it keeps the ids as plain
-- values instead of following them.
ALTER TABLE staff.audit_log DROP CONSTRAINT IF EXISTS audit_log_target_id_fkey;
ALTER TABLE staff.audit_log DROP CONSTRAINT IF EXISTS audit_log_actor_id_fkey;

-- migrate:down

-- NOT VALID: rows naming since-deleted users would fail a validated FK.
ALTER TABLE staff.audit_log
    ADD CONSTRAINT audit_log_actor_id_fkey FOREIGN KEY (actor_id)
    REFERENCES auth.users (id) ON DELETE SET NULL NOT VALID;
ALTER TABLE staff.audit_log
    ADD CONSTRAINT audit_log_target_id_fkey FOREIGN KEY (target_id)
    REFERENCES auth.users (id) ON DELETE CASCADE NOT VALID;

CREATE OR REPLACE FUNCTION discordsh.trg_dungeon_runs_append_only()
RETURNS trigger
LANGUAGE plpgsql
SET search_path = ''
AS $$
BEGIN
    RAISE EXCEPTION 'discordsh.dungeon_runs is append-only'
        USING ERRCODE = '23514';
END;
$$;
