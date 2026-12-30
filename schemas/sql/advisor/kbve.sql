-- Our own lint, in splinter's columns: a SECURITY DEFINER function owned by a
-- superuser runs with every right, so PUBLIC may not hold EXECUTE on one, in
-- any schema, unless it is named here with a reason. Mirror-check fails on a
-- row; the supabase-advisor job reports it from production.
with allowed (fn, reason) as (
    values
        ('staff.audit_log_immutable()', 'trigger body that only raises; cannot be called directly'),
        ('staff.protect_created_at()', 'trigger body that only edits NEW; cannot be called directly'),
        ('staff.update_updated_at()', 'trigger body that only edits NEW; cannot be called directly')
),
found as (
    select
        n.nspname as schema_name,
        p.proname as function_name,
        pg_catalog.pg_get_function_identity_arguments(p.oid) as function_args,
        r.rolname as owner_name,
        e.extname as extension_name
    from
        pg_catalog.pg_proc p
        join pg_catalog.pg_namespace n
            on n.oid = p.pronamespace
        join pg_catalog.pg_roles r
            on r.oid = p.proowner
        left join pg_catalog.pg_depend d
            on d.classid = 'pg_catalog.pg_proc'::pg_catalog.regclass
            and d.objid = p.oid
            and d.deptype = 'e'
        left join pg_catalog.pg_extension e
            on e.oid = d.refobjid
    where
        p.prosecdef
        and r.rolsuper
        and exists (
            select 1
            from pg_catalog.aclexplode(coalesce(p.proacl, pg_catalog.acldefault('f', p.proowner))) a
            where a.grantee = 0 and a.privilege_type = 'EXECUTE'
        )
)
select
    'superuser_definer_function_public' as name,
    'Superuser Function Executable by PUBLIC' as title,
    'ERROR' as level,
    'INTERNAL' as facing,
    array['SECURITY'] as categories,
    'Detects SECURITY DEFINER functions owned by a superuser that every role may execute.' as description,
    pg_catalog.format(
        'Function `%s.%s(%s)` is `SECURITY DEFINER`, owned by superuser `%s`, and executable by PUBLIC.%s',
        schema_name,
        function_name,
        function_args,
        owner_name,
        case when extension_name is null then '' else pg_catalog.format(' It belongs to extension `%s`.', extension_name) end
    ) as detail,
    'Revoke EXECUTE from PUBLIC in a migration and grant it by name, or list it in schemas/sql/advisor/kbve.sql with the reason.' as remediation,
    pg_catalog.jsonb_build_object(
        'schema', schema_name,
        'name', function_name,
        'type', 'function',
        'arguments', function_args,
        'owner', owner_name,
        'extension', extension_name
    ) as metadata,
    pg_catalog.format('superuser_definer_function_public_%s_%s_%s', schema_name, function_name, function_args) as cache_key
from
    found
where
    pg_catalog.format('%s.%s(%s)', schema_name, function_name, function_args) not in (select fn from allowed)
order by
    schema_name,
    function_name,
    function_args
