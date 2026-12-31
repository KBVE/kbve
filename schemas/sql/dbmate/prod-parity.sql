-- One line per object: functions, columns, relations, views, indexes,
-- constraints, policies, triggers, types, schemas, comments, default
-- privileges, cron jobs. Run as postgres: cron.job's RLS shows other roles
-- only their own jobs. An ACL equal to the owner's built-in default prints as
-- 'default'; grantors are dropped.
SET search_path = '';
WITH ns AS (SELECT oid, nspname FROM pg_namespace WHERE nspname IN
 ('apikeys','authz','discordsh','events','forum','gh','inventory','jobboard','mail','mail_discord','mc','meme','memory','osrs','ows','private','profile','profile_rls','public','referral','staff','store','tracker','wallet','workflows','vault','dbmate','rentearth','df'))
SELECT 'fn '||n.nspname||'.'||p.proname||'('||pg_get_function_identity_arguments(p.oid)||') '||md5(regexp_replace(regexp_replace(pg_get_functiondef(p.oid),'--[^\n]*','','g'),'\s+',' ','g'))||' owner='||pg_get_userbyid(p.proowner)||' secdef='||p.prosecdef||' acl='||CASE WHEN p.proacl IS NULL OR (SELECT array_agg(x::text ORDER BY 1) FROM unnest(p.proacl) x) = (SELECT array_agg(x::text ORDER BY 1) FROM unnest(acldefault('f', p.proowner)) x) THEN 'default' ELSE array_to_string(array(select regexp_replace(x::text, '/.*$', '') from unnest(p.proacl) x order by 1),',') END
 FROM pg_catalog.pg_proc p JOIN ns n ON n.oid=p.pronamespace WHERE p.prokind IN ('f','p') AND NOT EXISTS (SELECT 1 FROM pg_depend d WHERE d.objid=p.oid AND d.deptype='e')
UNION ALL
SELECT 'col '||n.nspname||'.'||c.relname||'.'||a.attname||' '||format_type(a.atttypid,a.atttypmod)||CASE WHEN a.attcollation <> t.typcollation THEN ' collate='||(SELECT collname FROM pg_collation WHERE oid = a.attcollation) ELSE '' END||' nn='||a.attnotnull||' def='||coalesce(pg_get_expr(ad.adbin,ad.adrelid),'')
 FROM pg_attribute a JOIN pg_class c ON c.oid=a.attrelid JOIN ns n ON n.oid=c.relnamespace JOIN pg_type t ON t.oid=a.atttypid LEFT JOIN pg_attrdef ad ON ad.adrelid=a.attrelid AND ad.adnum=a.attnum
 WHERE a.attnum>0 AND NOT a.attisdropped AND c.relkind IN ('r','p','v','m')
UNION ALL
SELECT 'rel '||n.nspname||'.'||c.relname||' owner='||pg_get_userbyid(c.relowner)||' kind='||c.relkind::text||' rls='||c.relrowsecurity||' force='||c.relforcerowsecurity||' opts='||coalesce(array_to_string(c.reloptions,','),'')||' acl='||CASE WHEN c.relacl IS NULL OR (SELECT array_agg(x::text ORDER BY 1) FROM unnest(c.relacl) x) = (SELECT array_agg(x::text ORDER BY 1) FROM unnest(acldefault(CASE WHEN c.relkind = 'S' THEN 's'::"char" ELSE 'r'::"char" END, c.relowner)) x) THEN 'default' ELSE array_to_string(array(select regexp_replace(x::text, '/.*$', '') from unnest(c.relacl) x order by 1),',') END
 FROM pg_class c JOIN ns n ON n.oid=c.relnamespace WHERE c.relkind IN ('r','p','v','m','S')
UNION ALL
SELECT 'view '||n.nspname||'.'||c.relname||' '||md5(pg_get_viewdef(c.oid)) FROM pg_class c JOIN ns n ON n.oid=c.relnamespace WHERE c.relkind IN ('v','m')
UNION ALL
SELECT 'idx '||n.nspname||'.'||regexp_replace(pg_get_indexdef(i.indexrelid),'^CREATE (UNIQUE )?INDEX (\S+) ON ','\1\2 ON ')
 FROM pg_index i JOIN pg_class c ON c.oid=i.indexrelid JOIN ns n ON n.oid=c.relnamespace
UNION ALL
SELECT 'con '||n.nspname||'.'||c.relname||'.'||co.conname||' '||pg_get_constraintdef(co.oid)
 FROM pg_constraint co JOIN pg_class c ON c.oid=co.conrelid JOIN ns n ON n.oid=c.relnamespace
UNION ALL
SELECT 'pol '||n.nspname||'.'||c.relname||'.'||po.polname||' cmd='||po.polcmd::text||' roles='||array_to_string(array(select rolname from pg_roles where oid=any(po.polroles) order by 1),',')||' permissive='||po.polpermissive||' using='||regexp_replace(coalesce(pg_get_expr(po.polqual,po.polrelid),''),'\s+',' ','g')||' check='||regexp_replace(coalesce(pg_get_expr(po.polwithcheck,po.polrelid),''),'\s+',' ','g')
 FROM pg_policy po JOIN pg_class c ON c.oid=po.polrelid JOIN ns n ON n.oid=c.relnamespace
UNION ALL
SELECT 'trg '||n.nspname||'.'||c.relname||'.'||t.tgname||' '||md5(regexp_replace(pg_get_triggerdef(t.oid),'^.* (BEFORE|AFTER|INSTEAD OF)','\1'))||' enabled='||t.tgenabled::text::text
 FROM pg_trigger t JOIN pg_class c ON c.oid=t.tgrelid JOIN ns n ON n.oid=c.relnamespace WHERE NOT t.tgisinternal
UNION ALL
SELECT 'type '||n.nspname||'.'||t.typname||' '||coalesce((SELECT string_agg(enumlabel,',' ORDER BY enumsortorder) FROM pg_enum WHERE enumtypid=t.oid),'')
 FROM pg_type t JOIN ns n ON n.oid=t.typnamespace WHERE t.typtype IN ('e','d','c') AND NOT EXISTS (SELECT 1 FROM pg_class WHERE oid=t.typrelid AND relkind<>'c')
UNION ALL
SELECT 'schema '||n.nspname||' owner='||pg_get_userbyid(s.nspowner)||' acl='||CASE WHEN s.nspacl IS NULL OR (SELECT array_agg(x::text ORDER BY 1) FROM unnest(s.nspacl) x) = (SELECT array_agg(x::text ORDER BY 1) FROM unnest(acldefault('n', s.nspowner)) x) THEN 'default' ELSE array_to_string(array(select regexp_replace(x::text, '/.*$', '') from unnest(s.nspacl) x order by 1),',') END
 FROM pg_namespace s JOIN ns n ON n.oid=s.oid
UNION ALL
SELECT 'comment '||n.nspname||'.'||c.relname||coalesce('.'||a.attname,'')||' '||md5(d.description)
 FROM pg_description d JOIN pg_class c ON d.classoid='pg_class'::regclass AND c.oid=d.objoid JOIN ns n ON n.oid=c.relnamespace
 LEFT JOIN pg_attribute a ON a.attrelid=c.oid AND a.attnum=d.objsubid AND d.objsubid>0
UNION ALL
SELECT 'comment '||n.nspname||'.'||p.proname||'('||pg_get_function_identity_arguments(p.oid)||') '||md5(d.description)
 FROM pg_description d JOIN pg_proc p ON d.classoid='pg_proc'::regclass AND p.oid=d.objoid JOIN ns n ON n.oid=p.pronamespace
UNION ALL
SELECT 'dacl '||pg_get_userbyid(a.defaclrole)||' '||coalesce(a.defaclnamespace::regnamespace::text,'<global>')||' '||a.defaclobjtype::text||' '||array_to_string(array(select regexp_replace(x::text,'/.*$','') from unnest(a.defaclacl) x order by 1),',')
 FROM pg_default_acl a
UNION ALL
SELECT 'cron '||jobname||' '||schedule||' '||md5(command) FROM cron.job
ORDER BY 1;
